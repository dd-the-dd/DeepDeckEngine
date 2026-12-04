use crate::oracle::syntax::recognize_entities;

use super::*;

fn grant(text: &str) -> MachineResult<RuleObjectGrantNode> {
    let tokens = recognize_entities(text);
    let mut cursor = OracleTokenCursor::new("rule-object-test", &tokens);
    recognize_rule_object_grant_fragment(&mut cursor, VerbAgreement::Base)
}

#[test]
fn counted_boon_words_read_their_use_count() {
    for (raw, expected) in [
        ("one-time", Some(1)),
        ("three-time", Some(3)),
        ("twelve-time", Some(12)),
        ("time", None),
        ("zero-time", None),
    ] {
        assert_eq!(written_use_count(raw), expected, "{raw}");
    }
}

#[test]
fn an_emblem_static_moves_to_the_command_zone() {
    let node = grant("get an emblem with \"Creatures you control get +1/+1.\"")
        .expect("an emblem with one static ability");
    assert_eq!(node.object, RuleObjectKind::Emblem);
    assert_eq!(node.abilities.len(), 1);
    assert_eq!(node.abilities[0]["activeWhile"]["zone"]["kind"], "command");
}

#[test]
fn two_quotes_joined_by_and_are_both_abilities() {
    let node = grant(
        "get an emblem with \"You have no maximum hand size\" and \"Whenever you gain life, you draw a card.\"",
    )
    .expect("two quoted abilities");
    assert_eq!(node.abilities.len(), 2);
    assert_eq!(node.abilities[1]["triggerZone"], "command");
}

#[test]
fn a_self_naming_ability_is_refused_not_dropped() {
    let rule = json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "costs": [{ "kind": "tapSource", "object": { "kind": "self" } }],
        "effects": [],
    });
    assert!(rehome_in_command_zone(rule).is_err());
    let you = json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": { "kind": "inZone", "object": { "kind": "self" }, "zone": { "kind": "battlefield" } },
        "modifiers": [{ "kind": "noMaximumHandSize", "player": { "kind": "controllerOf", "object": { "kind": "self" } } }],
    });
    assert!(rehome_in_command_zone(you).is_ok());
}

#[test]
fn a_counted_boon_without_a_trigger_is_refused() {
    let failure = grant("get a one-time boon with \"Creatures you control get +1/+1.\"")
        .expect_err("a counted boon is used up by triggers");
    assert_eq!(failure.state, "rule-object.boon.uses");
}
