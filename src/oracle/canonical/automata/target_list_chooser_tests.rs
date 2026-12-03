//! A target slot's chooser (CR 115.1, 601.2c): read after the slot's query
//! by the parents that keep their slots, and proved from the shared
//! target-list child up to the declaration of the complete card IR.
use super::*;
use crate::oracle::syntax::recognize_entities;
use crate::oracle::{OracleCardParseRequest, parse_oracle_card_native};
use serde_json::{Value, json};

fn slots(text: &str, choosers: TargetChooserSupport) -> MachineResult<(TargetListNode, usize)> {
    let tokens = recognize_entities(text);
    let mut cursor = OracleTokenCursor::new("target-list-chooser", &tokens);
    let list =
        recognize_target_list_with_choosers(&mut cursor, TargetCountSupport::Literal, choosers)?;
    Ok((list, cursor.position()))
}

/// `of your choice` restates the controller's own choice: it is consumed
/// and creates no chooser.
#[test]
fn the_controllers_own_choice_is_redundant() {
    let (list, position) = slots(
        "target creature of your choice.",
        TargetChooserSupport::Delegated,
    )
    .expect("the redundant chooser is read");
    assert_eq!(list.slots[0].chooser, TargetChooser::Controller);
    assert_eq!(position, 5);
}

/// A parent that does not keep its slots reads no chooser: the phrase stays
/// unread for that parent's own diagnostic.
#[test]
fn a_parent_without_chooser_support_leaves_the_phrase_unread() {
    let (list, position) = slots(
        "target creature of an opponent's choice.",
        TargetChooserSupport::ControllerOnly,
    )
    .expect("the slot itself is read");
    assert_eq!(list.slots[0].chooser, TargetChooser::Controller);
    assert_eq!(position, 2);
}

/// Outside an effect program no lowering proves the chooser reaches a
/// declaration: a delegated or random chooser fails in its own state.
#[test]
fn a_delegated_chooser_outside_an_effect_program_fails_explicitly() {
    for text in [
        "target creature of an opponent's choice.",
        "target creature chosen at random.",
    ] {
        let failure = slots(text, TargetChooserSupport::Delegated).expect_err(text);
        assert_eq!(failure.state, "target-list.slot.chooser", "{text}");
    }
}

fn card_rule(name: &str, type_line: &str, text: &str) -> (String, Option<Value>) {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{3}{B}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card_native(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    let rule = parsed
        .abilities
        .first()
        .and_then(|ability| ability.rule.clone());
    (parsed.status, rule)
}

fn chooser_of(rule: &Value) -> Option<Value> {
    rule["declaration"]["decisions"]
        .as_array()?
        .iter()
        .find(|decision| decision["kind"] == "chooseTargets")?
        .get("chooser")
        .cloned()
}

/// The Abyss: the upkeep player the event records chooses the target.
#[test]
fn the_abyss_declares_its_target_for_the_event_player() {
    let (status, rule) = card_rule(
        "The Abyss",
        "World Enchantment",
        "At the beginning of each player's upkeep, destroy target nonartifact creature that player controls of their choice. It can't be regenerated.",
    );
    assert_eq!(status, "canonical");
    let rule = rule.expect("the trigger rule");
    assert_eq!(
        chooser_of(&rule),
        Some(json!({ "kind": "triggeringPlayer" }))
    );
}

/// Unused combination: a random chooser on a destroyed artifact slot of an
/// opponent, and the redundant `of your choice` on a damage slot.
#[test]
fn choosers_compose_with_other_slot_queries_and_actions() {
    let (status, rule) = card_rule(
        "Test Saboteur",
        "Creature — Goblin",
        "When this creature enters, destroy target artifact an opponent controls chosen at random.",
    );
    assert_eq!(status, "canonical");
    assert_eq!(
        chooser_of(&rule.expect("the trigger rule")),
        Some(json!({ "kind": "random" }))
    );
    let (status, rule) = card_rule(
        "Test Duelist",
        "Creature — Human",
        "When this creature enters, it deals 2 damage to target creature of your choice.",
    );
    assert_eq!(status, "canonical");
    assert_eq!(chooser_of(&rule.expect("the trigger rule")), None);
}
