//! Player antecedents inherited by an enclosed scope (CR 608.2c): an `If
//! you do` body and its complement read the player their producer declared,
//! never a new declaration. Real cards, a sibling, and near misses.
use super::{INHERITED_PLAYER_BINDING_BASE, inherited_player_binding, is_inherited_player_binding};
use crate::oracle::{OracleCardParseRequest, OracleCardParseResult, parse_oracle_card};
use serde_json::{Value, json};

fn parse(name: &str, type_line: &str, text: &str) -> OracleCardParseResult {
    parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{1}{B}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    })
}

fn canonical_rules(name: &str, type_line: &str, text: &str) -> Value {
    let parsed = parse(name, type_line, text);
    assert_eq!(
        parsed.status, "canonical",
        "{text}: {:#?}",
        parsed.abilities
    );
    Value::Array(
        parsed
            .abilities
            .iter()
            .map(|ability| ability.rule.clone().expect("canonical rule"))
            .collect(),
    )
}

/// The number of objects of `value` (at any depth) whose `key` is `expected`.
fn count(value: &Value, key: &str, expected: &Value) -> usize {
    match value {
        Value::Object(map) => {
            usize::from(map.get(key) == Some(expected))
                + map
                    .values()
                    .map(|child| count(child, key, expected))
                    .sum::<usize>()
        }
        Value::Array(items) => items.iter().map(|child| count(child, key, expected)).sum(),
        _ => 0,
    }
}

#[test]
fn inherited_bindings_never_collide_with_declarations() {
    assert!(!is_inherited_player_binding(0));
    assert!(!is_inherited_player_binding(
        INHERITED_PLAYER_BINDING_BASE - 1
    ));
    assert!(is_inherited_player_binding(inherited_player_binding(0).0));
    assert!(is_inherited_player_binding(inherited_player_binding(7).0));
    // The placeholder of a reader without a declaration slot.
    assert!(!is_inherited_player_binding(usize::MAX));
}

#[test]
fn outcome_body_and_complement_read_the_producers_declared_player() {
    // Nightsnare: both outcome sentences name the target opponent the
    // producer declared; the target is declared once.
    let rules = canonical_rules(
        "Nightsnare",
        "Sorcery",
        "Target opponent reveals their hand. You may choose a nonland card from it. If you do, that player discards that card. If you don't, that player discards two cards.",
    );
    assert!(
        count(&rules, "kind", &json!("optionalAction")) >= 1,
        "{rules:#}"
    );
    assert!(
        count(&rules, "kind", &json!("discardCards")) >= 2,
        "{rules:#}"
    );
}

#[test]
fn outcome_body_performer_reads_the_producers_player() {
    // Sibling: another verb of the same performer in the outcome body.
    canonical_rules(
        "Exile Probe",
        "Sorcery",
        "Target opponent reveals their hand. You may choose a creature card from it. If you do, that player exiles that card.",
    );
}

#[test]
fn outcome_body_without_a_declared_player_is_refused() {
    // Near miss: the producer declared no player; `that player` has no
    // antecedent and is never guessed.
    let parsed = parse(
        "No Antecedent Probe",
        "Sorcery",
        "You may draw a card. If you do, that player discards a card.",
    );
    assert_ne!(parsed.status, "canonical", "{:#?}", parsed.abilities);
}

#[test]
fn reflexive_body_does_not_inherit_the_player() {
    // Near miss: a reflexive ability resolves on its own (CR 603.12); its
    // body does not read the producer's declared player.
    let parsed = parse(
        "Reflexive Probe",
        "Sorcery",
        "Target opponent reveals their hand. You may discard a card. When you do, that player discards a card.",
    );
    assert_ne!(parsed.status, "canonical", "{:#?}", parsed.abilities);
}
