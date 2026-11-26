//! Causative `have PLAYER VERB`: the shared performer slot reads the player
//! subject and every verb the clause readers know, in the bare infinitive.
//! Real cards, an unused subject/verb combination and near misses.
use crate::oracle::{OracleCardParseRequest, OracleCardParseResult, parse_oracle_card};
use serde_json::{Value, json};

fn parse(name: &str, type_line: &str, text: &str) -> OracleCardParseResult {
    parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}{U}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    })
}

fn canonical_rule(name: &str, type_line: &str, text: &str) -> Value {
    let parsed = parse(name, type_line, text);
    assert_eq!(
        parsed.status, "canonical",
        "{text}: {:#?}",
        parsed.abilities
    );
    // Every ability's rule: the assertions search the whole card.
    Value::Array(
        parsed
            .abilities
            .iter()
            .map(|ability| ability.rule.clone().expect("canonical rule"))
            .collect(),
    )
}

/// Every object of `value` (at any depth) whose `key` equals `expected`.
fn contains(value: &Value, key: &str, expected: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.get(key) == Some(expected)
                || map.values().any(|child| contains(child, key, expected))
        }
        Value::Array(items) => items.iter().any(|child| contains(child, key, expected)),
        _ => false,
    }
}

fn has_kind(value: &Value, kind: &str) -> bool {
    contains(value, "kind", &json!(kind))
}

#[test]
fn causative_declared_player_performs_an_unread_lemma() {
    // Unused combination: a declared target performer of `shuffle`, which no
    // causative reader of its own reads (CR 608.2c, 701.24).
    let rule = canonical_rule(
        "Shuffle Probe",
        "Sorcery",
        "You may have target opponent shuffle their library.",
    );
    assert!(has_kind(&rule, "optionalEffects"), "{rule:#}");
    assert!(
        contains(
            &rule,
            "performer",
            &json!({"kind": "chosenTarget", "id": "targetPlayer"})
        ),
        "{rule:#}"
    );
}

#[test]
fn causative_bound_player_reads_the_sequence_antecedent() {
    // Portent: `that player` is the holder of the library the first
    // sentence declared; the `you may` sentence inherits it.
    let rule = canonical_rule(
        "Portent",
        "Sorcery",
        "Look at the top three cards of target player's library, then put them back in any order. You may have that player shuffle.\nDraw a card at the beginning of the next turn's upkeep.",
    );
    assert!(has_kind(&rule, "optionalEffects"), "{rule:#}");
    assert!(
        contains(
            &rule,
            "performer",
            &json!({"kind": "chosenTarget", "id": "targetZonePlayer"})
        ) || contains(
            &rule,
            "performer",
            &json!({"kind": "chosenTarget", "id": "targetPlayer"})
        ),
        "{rule:#}"
    );
}

#[test]
fn causative_event_player_gains_control() {
    // Assault Suit: the upkeep's player gains control (CR 108.4, 608.2c).
    let rule = canonical_rule(
        "Assault Suit",
        "Artifact — Equipment",
        "At the beginning of each opponent's upkeep, you may have that player gain control of equipped creature until end of turn. If you do, untap it.",
    );
    assert!(
        contains(&rule, "performer", &json!({"kind": "triggeringPlayer"})),
        "{rule:#}"
    );
}

#[test]
fn causative_life_total_reads_the_bare_verb() {
    // Loxodon Lifechanter (CR 119.5): `have your life total become N`.
    let rule = canonical_rule(
        "Loxodon Lifechanter",
        "Creature — Elephant Cleric",
        "When this creature enters, you may have your life total become the total toughness of creatures you control.",
    );
    assert!(has_kind(&rule, "optionalEffects"), "{rule:#}");
}

#[test]
fn causative_finite_life_total_after_have_is_refused() {
    // Near miss: `have your life total becomes` keeps the finite verb.
    let parsed = parse(
        "Finite Probe",
        "Sorcery",
        "You may have your life total becomes 10.",
    );
    assert_ne!(parsed.status, "canonical", "{:#?}", parsed.abilities);
}

#[test]
fn causative_performer_with_an_unknown_verb_is_refused() {
    // Near miss: the performer slot reads the subject, never an unknown verb.
    let parsed = parse(
        "Unknown Verb Probe",
        "Sorcery",
        "You may have target opponent frobnicate their library.",
    );
    assert_ne!(parsed.status, "canonical", "{:#?}", parsed.abilities);
}
