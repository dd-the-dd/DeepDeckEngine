use super::*;
use crate::oracle::model::AbilitySource;
use crate::oracle::syntax::recognize_entities;

fn with_input<T>(type_line: &str, text: &str, read: impl FnOnce(&AbilityInput<'_>) -> T) -> T {
    let source = AbilitySource {
        face_id: None,
        text: text.to_string(),
        line_start: 0,
        line_end: text.len(),
    };
    let tokens = recognize_entities(text);
    read(&AbilityInput {
        face_name: "Status Rule Source",
        face_type_line: type_line,
        source: &source,
        tokens: &tokens,
        name_links: &[],
        name_resolution_failure: None,
    })
}

fn opponents_creatures() -> Value {
    json!({
        "kind": "permanents",
        "controller": {
            "kind": "opponentsOf",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
        },
        "where": { "kind": "cardTypeContains", "value": "Creature" },
    })
}

#[test]
fn the_targeting_permission_and_the_silent_ward_are_two_modifiers() {
    let rule = with_input(
        "Enchantment",
        "Creatures your opponents control can be the targets of spells and abilities as though they didn't have hexproof. Ward abilities of those creatures don't trigger.",
        |input| {
            assert!(claims_hexproof_target_permission(input));
            parse_hexproof_target_permission(input)
                .expect("canonical")
                .rule
        },
    );
    assert_eq!(
        rule["modifiers"],
        json!([
            { "kind": "ignoreHexproof", "objects": opponents_creatures(), "anyPlayer": true },
            { "kind": "suppressWard", "objects": opponents_creatures(), "anyPlayer": true },
        ])
    );
}

#[test]
fn a_controller_scope_and_a_redundant_hexproof_qualifier_read_alike() {
    let rule = with_input(
        "Artifact",
        "Creatures your opponents control with hexproof can be the targets of spells and abilities you control as though they didn't have hexproof.",
        |input| {
            parse_hexproof_target_permission(input)
                .expect("canonical")
                .rule
        },
    );
    assert_eq!(
        rule["modifiers"],
        json!([{ "kind": "ignoreHexproof", "objects": opponents_creatures() }])
    );
}

#[test]
fn an_activated_permission_and_an_unrelated_ward_noun_are_not_read() {
    with_input(
        "Land",
        "{1}, {T}: Creatures your opponents control can be the targets of spells and abilities you control as though they didn't have hexproof.",
        |input| assert!(!claims_hexproof_target_permission(input)),
    );
    let failure = with_input(
        "Enchantment",
        "Creatures your opponents control can be the targets of spells and abilities as though they didn't have hexproof. Ward abilities of those artifacts don't trigger.",
        |input| parse_hexproof_target_permission(input).err(),
    )
    .expect("the noun restates nothing");
    assert_eq!(failure.state, "target-permission.ward.noun");
}

#[test]
fn a_face_up_prohibition_reads_an_attachment_or_a_collection() {
    let attached = with_input(
        "Enchantment — Aura",
        "As long as enchanted creature is face down, it can't be turned face up.",
        |input| parse_face_up_prohibition(input).expect("canonical").rule,
    );
    assert_eq!(
        attached["modifiers"],
        json!([{
            "kind": "prohibitTurnFaceUp",
            "objects": { "kind": "attachedPermanent", "attachment": { "kind": "self" } },
        }])
    );
    let window = with_input(
        "Creature — Dog Detective",
        "Permanents your opponents control can't be turned face up during your turn.",
        |input| parse_face_up_prohibition(input).expect("canonical").rule,
    );
    assert_eq!(
        window["modifiers"][0]["condition"]["kind"],
        "duringControllerTurn"
    );
    // `enchanted` needs an Aura source.
    let refused = with_input(
        "Enchantment",
        "As long as enchanted creature is face down, it can't be turned face up.",
        |input| parse_face_up_prohibition(input).is_err(),
    );
    assert!(refused);
}
