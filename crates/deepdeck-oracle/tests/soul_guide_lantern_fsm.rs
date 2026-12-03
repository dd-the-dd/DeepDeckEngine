use deepdeck_oracle::oracle::{
    OracleCardParseRequest, OracleCardParseResult, RecognizerProvenance, parse_oracle_card,
};
use serde_json::{Value, json};

fn parse(name: &str, type_line: &str, mana_cost: &str, oracle_text: &str) -> OracleCardParseResult {
    parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(mana_cost.to_string()),
        oracle_text: Some(oracle_text.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    })
}

fn self_ref() -> Value {
    json!({ "kind": "self" })
}

fn target_graveyard_card() -> Value {
    json!({ "kind": "chosenTarget", "id": "targetGraveyardCard" })
}

fn target_graveyard_cards() -> Value {
    json!({ "kind": "chosenTargets", "id": "targetGraveyardCard" })
}

fn graveyard_target_decision() -> Value {
    json!({
        "kind": "chooseTargets",
        "id": "targetGraveyardCard",
        "minimum": 1,
        "maximum": 1,
        "candidates": {
            "kind": "cards",
            "zone": { "kind": "anyGraveyard" },
            "where": null,
        },
    })
}

fn entry_exile_rule() -> Value {
    let target = target_graveyard_card();
    json!({
        "kind": "triggeredAbility",
        "source": self_ref(),
        "event": { "kind": "enterBattlefield", "object": self_ref() },
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [graveyard_target_decision()],
        },
        "effects": [{
            "kind": "moveCards",
            "cards": target_graveyard_cards(),
            "to": {
                "kind": "exile",
                "player": { "kind": "ownerOf", "object": target },
                "faceDown": false,
            },
        }],
    })
}

#[test]
fn source_entry_targeted_graveyard_exile_generalizes_across_source_kinds_and_articles() {
    for text in [
        "When this creature enters, exile target card from a graveyard.",
        "When this enchantment enters, exile target card from any graveyard.",
    ] {
        let parsed = parse("Test Relic", "Artifact Creature", "{2}", text);
        assert_eq!(parsed.status, "canonical", "{text}");
        assert_eq!(parsed.abilities[0].recognizer, RecognizerProvenance::Native);
        assert_eq!(parsed.abilities[0].rule.as_ref(), Some(&entry_exile_rule()));
    }
}

#[test]
fn activated_targetless_draw_reuses_arbitrary_supported_cost_sequences() {
    let parsed = parse(
        "Test Bauble",
        "Artifact",
        "{0}",
        "{2}, {T}, Sacrifice this artifact: Draw a card.",
    );
    let rule = parsed.abilities[0].rule.as_ref().expect("native draw rule");

    assert_eq!(parsed.status, "canonical");
    assert_eq!(parsed.abilities[0].recognizer, RecognizerProvenance::Native);
    assert_eq!(rule["costs"].as_array().unwrap().len(), 3);
    assert_eq!(rule["effects"][0]["kind"], "drawCards");
}

#[test]
fn entry_card_zone_change_rejects_an_unsupported_source_zone_at_a_precise_state() {
    let parsed = parse(
        "Test Relic",
        "Artifact",
        "{1}",
        "When this artifact enters, exile target card from the graveyard.",
    );
    let ability = &parsed.abilities[0];

    assert_eq!(ability.recognizer, RecognizerProvenance::Native);
    assert_eq!(ability.status, "unsupported");
    // Both the shared trigger program and the entry family reject the
    // unowned `the graveyard` in the same shared card-target child.
    for automaton in ["generic-trigger-program", "source-entry-card-zone-change"] {
        assert!(
            ability.diagnostics.iter().any(|diagnostic| {
                diagnostic.automaton.as_deref() == Some(automaton)
                    && diagnostic.state.as_deref() == Some("card-target.source-owner")
                    && diagnostic.found.as_deref() == Some("the")
            }),
            "{automaton}: {:#?}",
            ability.diagnostics
        );
    }
}

#[test]
fn opponent_graveyard_collection_rejects_a_different_zone_without_fallback() {
    let parsed = parse(
        "Test Relic",
        "Artifact",
        "{1}",
        "{T}, Sacrifice this artifact: Exile each opponent's hand.",
    );
    let ability = &parsed.abilities[0];

    assert_eq!(ability.recognizer, RecognizerProvenance::Native);
    assert_eq!(ability.status, "unsupported");
    assert_eq!(
        ability.diagnostics[0].automaton.as_deref(),
        Some("contextual-effect-program")
    );
    assert_eq!(
        ability.diagnostics[0].state.as_deref(),
        Some("effect.zone-batch.collection")
    );
    assert_eq!(ability.diagnostics[0].found.as_deref(), Some("hand"));
}

#[test]
fn activated_targetless_family_rejects_trailing_tokens_with_full_consumption() {
    let parsed = parse(
        "Test Bauble",
        "Artifact",
        "{0}",
        "{T}, Sacrifice this artifact: Draw a card flying.",
    );
    let ability = &parsed.abilities[0];

    assert_eq!(ability.recognizer, RecognizerProvenance::Native);
    assert_eq!(ability.status, "unsupported");
    assert_eq!(
        ability.diagnostics[0].automaton.as_deref(),
        Some("contextual-effect-program")
    );
    assert!(ability.rule.is_none());
}
