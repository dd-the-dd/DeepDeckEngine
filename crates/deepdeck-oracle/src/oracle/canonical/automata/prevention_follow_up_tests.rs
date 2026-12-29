//! `prevent that damage` and the instructions it adds (CR 615.5, 615.12),
//! compiled from real Oracle sentences.
use serde_json::{Value, json};

use crate::oracle::{OracleCardParseRequest, OracleCardParseResult, parse_oracle_card};

fn parse(oracle: &str) -> OracleCardParseResult {
    parse_oracle_card(OracleCardParseRequest {
        card_name: "Warded Beast".to_string(),
        type_line: "Creature \u{2014} Beast".to_string(),
        mana_cost: Some("{2}{G}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    })
}

fn rule(oracle: &str) -> Value {
    let parsed = parse(oracle);
    assert_eq!(
        parsed.status, "canonical",
        "{oracle}: {:#?}",
        parsed.abilities
    );
    parsed.abilities[0].rule.clone().expect("canonical rule")
}

#[test]
fn a_while_condition_and_an_added_instruction_stay_independent() {
    let rule = rule(
        "If damage would be dealt to this creature while it has a +1/+1 counter on it, prevent that damage and remove that many +1/+1 counters from it.",
    );
    assert_eq!(
        rule["condition"],
        json!({
            "kind": "objectMatchesFilter",
            "object": { "kind": "self" },
            "where": { "kind": "hasCounter", "counter": "+1/+1" },
        })
    );
    let modifier = &rule["modifiers"][0];
    assert_eq!(modifier["event"]["recipients"], json!([{ "kind": "self" }]));
    let replacement = &modifier["replacement"];
    assert_eq!(replacement["kind"], "prevent");
    let then = replacement["then"].as_array().expect("added instructions");
    assert_eq!(then.len(), 1, "{rule:#}");
    assert_eq!(then[0]["kind"], "removeCounters");
    assert_eq!(then[0]["permanent"], json!({ "kind": "self" }));
    assert_eq!(then[0]["count"]["decisionId"], "damageAmount");
    assert_eq!(then[0]["shortfall"], "removeAvailable");
}

#[test]
fn a_following_sentence_and_a_list_are_the_same_addition() {
    let sentence = rule(
        "If damage would be dealt to this creature, prevent that damage. Remove a +1/+1 counter from this creature.",
    );
    assert!(sentence.get("condition").is_none(), "{sentence:#}");
    let then = &sentence["modifiers"][0]["replacement"]["then"];
    assert_eq!(then[0]["kind"], "removeCounters", "{sentence:#}");

    let list = rule(
        "If damage would be dealt to this creature, prevent that damage, remove that many +1/+1 counters from this creature, and create that many 1/1 colorless Spirit creature tokens.",
    );
    let then = list["modifiers"][0]["replacement"]["then"]
        .as_array()
        .expect("added instructions");
    assert_eq!(then.len(), 2, "{list:#}");
    assert_eq!(then[1]["kind"], "createTokens");
}

#[test]
fn damage_prevented_this_way_is_the_prevented_part_not_the_event() {
    let rule = rule(
        "If damage would be dealt to this creature, prevent that damage. Put a -1/-1 counter on this creature for each 1 damage prevented this way.",
    );
    let then = &rule["modifiers"][0]["replacement"]["then"];
    assert_eq!(
        then[0]["count"]["decisionId"], "damagePreventedAmount",
        "{rule:#}"
    );
}

#[test]
fn a_plain_prevention_adds_nothing_and_unread_additions_refuse_the_card() {
    let plain = rule("If damage would be dealt to this creature, prevent that damage.");
    assert!(
        plain["modifiers"][0]["replacement"].get("then").is_none(),
        "{plain:#}"
    );
    for oracle in [
        // A trigger on this prevention's own outcome is not recorded.
        "If damage would be dealt to this creature, prevent that damage. When damage is prevented this way, draw a card.",
        // Outside a prevention's program nothing records the amount.
        "Whenever this creature attacks, you gain life equal to the damage prevented this way.",
        // `while` states a condition of the event, not an instruction.
        "If damage would be dealt to this creature while, prevent that damage.",
    ] {
        assert_ne!(parse(oracle).status, "canonical", "{oracle}");
    }
}
