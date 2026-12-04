//! Batch 16 designations run through the engine: a saddled Mount stays
//! saddled until end of turn (CR 702.171b, 514.2), and the bargain and
//! foretell cast records a resolving spell reads as `castChoiceMade`
//! (CR 702.166b, 702.143).
use super::*;

const TROUBLEMAKER_OUPHE: &str = "Bargain (You may sacrifice an artifact, enchantment, or token as you cast this spell.)\nWhen this creature enters, if it was bargained, exile target artifact an opponent controls.";

fn compiled(name: &str, type_line: &str, mana_cost: &str, oracle: &str) -> CardDefinition {
    let compilation = compile_playable_card(PlayableCardInput {
        id: name.to_ascii_lowercase().replace([' ', ',', '\''], "-"),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: Some("2".to_string()),
        toughness: Some("1".to_string()),
        oracle: OracleCardParseRequest {
            card_name: name.to_string(),
            type_line: type_line.to_string(),
            mana_cost: Some(mana_cost.to_string()),
            oracle_text: Some(oracle.to_string()),
            layout: Some("normal".to_string()),
            faces: Vec::new(),
        },
    })
    .expect("the card compiles");
    assert_eq!(
        compilation.engine_status, "executable",
        "{name}: {:#?}",
        compilation.parser_result.diagnostics
    );
    compilation.card
}

fn mount_on_battlefield(engine: &mut GameEngine) -> StackObject {
    let mount = test_instance(
        "mount-1",
        test_definition("mount", "Creature - Horse Mount"),
        "player-0",
    );
    engine.state.players[0].battlefield.push(mount.clone());
    StackObject {
        id: "saddle-ability".to_string(),
        controller: "player-0".to_string(),
        card: mount,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn saddled(engine: &GameEngine) -> bool {
    let (player_index, card_index) = engine.permanent_position("mount-1").unwrap();
    engine.state.players[player_index].battlefield[card_index]
        .flags
        .get("saddled")
        .copied()
        == Some(true)
}

/// CR 702.171b: the saddle effect makes the Mount saddled; the cleanup step
/// of that turn ends the designation, and a later turn's record does not.
#[test]
fn saddled_designation_ends_at_cleanup_of_its_turn() {
    let mut engine = test_engine(2);
    let stack = mount_on_battlefield(&mut engine);
    let effects = json!([{
        "kind": "setPermanentFlag",
        "object": { "kind": "self" },
        "flag": "saddled",
        "value": true,
        "duration": { "kind": "untilEndOfCurrentTurn" }
    }]);
    assert!(effects.as_array().unwrap().iter().all(effect_supported));
    engine
        .execute_effects(
            &effects,
            &stack,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the saddle effect resolves");
    assert!(saddled(&engine));

    engine.clear_permanent_flags_until_end_of_turn();
    assert!(!saddled(&engine), "cleanup ends the saddled designation");
}

/// A turn-scoped flag never accepts a `false` value with a duration, and a
/// permanent designation without duration is not cleared at cleanup.
#[test]
fn only_turn_scoped_flags_are_cleared() {
    assert!(!effect_supported(&json!({
        "kind": "setPermanentFlag",
        "object": { "kind": "self" },
        "flag": "saddled",
        "value": false,
        "duration": { "kind": "untilEndOfCurrentTurn" }
    })));
    let mut engine = test_engine(2);
    let stack = mount_on_battlefield(&mut engine);
    engine
        .execute_effects(
            &json!([{
                "kind": "setPermanentFlag",
                "object": { "kind": "self" },
                "flag": "saddled",
                "value": true
            }]),
            &stack,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut EmeritusDecisionProvider,
        )
        .expect("the flag effect resolves");
    engine.clear_permanent_flags_until_end_of_turn();
    assert!(saddled(&engine), "no end-of-turn record, no cleanup");
}

/// CR 702.166b: a spell is bargained only when its bargain cost was paid;
/// the cast record is the flag `castChoiceMade { choice: bargain }` reads.
#[test]
fn bargain_record_follows_the_paid_additional_cost() {
    let engine = test_engine(2);
    let ouphe = compiled(
        "Troublemaker Ouphe",
        "Creature - Ouphe",
        "{1}{G}",
        TROUBLEMAKER_OUPHE,
    );
    let paid = BTreeMap::from([("additionalCostMode".to_string(), json!(["pay"]))]);
    let declined = BTreeMap::from([("additionalCostMode".to_string(), json!(["decline"]))]);
    assert!(
        engine
            .cast_choice_flags(&ouphe, &paid)
            .contains(&"castChoice:bargain".to_string())
    );
    assert!(
        !engine
            .cast_choice_flags(&ouphe, &declined)
            .contains(&"castChoice:bargain".to_string())
    );
    // A spell without the bargain keyword never records a bargain, even
    // when another optional additional cost is paid.
    let plain = test_definition("plain", "Creature - Ouphe");
    assert!(
        !engine
            .cast_choice_flags(&plain, &paid)
            .contains(&"castChoice:bargain".to_string())
    );
}

/// CR 702.166b: the bargain record reads the bargain rule's own cost
/// announcement. A paid optional cost announced by another decision is not
/// the bargain cost, and the bargain decision's other option is no bargain.
#[test]
fn bargain_record_reads_the_bargain_rules_own_announcement() {
    let engine = test_engine(2);
    let ouphe = compiled(
        "Troublemaker Ouphe",
        "Creature - Ouphe",
        "{1}{G}",
        TROUBLEMAKER_OUPHE,
    );
    let mut renamed = ouphe.clone();
    let mut retargeted = false;
    for rule in renamed.printed_rules_mut().iter_mut() {
        if rule["keywordProvenance"]["keyword"] != "bargain" {
            continue;
        }
        for cost in rule["declaration"]["additionalCosts"]
            .as_array_mut()
            .into_iter()
            .flatten()
        {
            cost["condition"]["selection"]["decisionId"] = json!("bargainMode");
            retargeted = true;
        }
    }
    assert!(retargeted, "the compiled bargain rule declares its cost");
    let bargained = |definition: &CardDefinition, decisions: &BTreeMap<String, Value>| {
        engine
            .cast_choice_flags(definition, decisions)
            .contains(&"castChoice:bargain".to_string())
    };
    let other_cost_paid = BTreeMap::from([("additionalCostMode".to_string(), json!(["pay"]))]);
    let bargain_paid = BTreeMap::from([("bargainMode".to_string(), json!("pay"))]);
    let bargain_declined = BTreeMap::from([("bargainMode".to_string(), json!(["decline"]))]);
    assert!(!bargained(&renamed, &other_cost_paid));
    assert!(bargained(&renamed, &bargain_paid));
    assert!(!bargained(&renamed, &bargain_declined));
    assert!(bargained(&ouphe, &other_cost_paid), "its own announcement");
}

/// CR 702.143: a spell cast from exile for its foretell cost was foretold.
#[test]
fn foretell_record_follows_the_foretell_cast() {
    let engine = test_engine(2);
    let plain = test_definition("plain", "Instant");
    let foretold = BTreeMap::from([("useForetell".to_string(), json!(true))]);
    assert!(
        engine
            .cast_choice_flags(&plain, &foretold)
            .contains(&"castChoice:foretell".to_string())
    );
    assert!(
        !engine
            .cast_choice_flags(&plain, &BTreeMap::new())
            .contains(&"castChoice:foretell".to_string())
    );
}
