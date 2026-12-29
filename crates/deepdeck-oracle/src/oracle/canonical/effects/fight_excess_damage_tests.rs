use serde_json::{Value, json};

use crate::oracle::{OracleCardParseRequest, OracleCardParseResult, parse_oracle_card};

fn parse(oracle: &str) -> OracleCardParseResult {
    parse_oracle_card(OracleCardParseRequest {
        card_name: "Trial by Flame".to_string(),
        type_line: "Instant".to_string(),
        mana_cost: Some("{1}{R}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    })
}

fn effects(oracle: &str) -> Vec<Value> {
    let parsed = parse(oracle);
    assert_eq!(
        parsed.status, "canonical",
        "{oracle}: {:#?}",
        parsed.abilities
    );
    parsed.abilities[0].rule.as_ref().expect("a rule")["effects"]
        .as_array()
        .expect("effects")
        .clone()
}

#[test]
fn a_fight_records_the_excess_dealt_to_the_opponents_creature() {
    let effects = effects(
        "Target creature you control fights target creature an opponent controls. If the creature the opponent controls is dealt excess damage this way, add that much {R}.",
    );
    assert_eq!(effects.len(), 2, "{effects:#?}");
    assert_eq!(effects[0]["kind"], "fightPermanents");
    let binding = effects[0]["bindExcessToSecondAs"]
        .as_str()
        .expect("the fight records the excess");
    let bound = json!({ "kind": "boundValue", "id": binding });
    assert_eq!(
        effects[1]["condition"],
        json!({
            "kind": "compare",
            "left": bound,
            "operator": ">",
            "right": { "kind": "integer", "value": 0 },
        })
    );
    assert_eq!(effects[1]["then"][0]["kind"], "addMana");
    assert_eq!(effects[1]["then"][0]["mana"]["amount"], bound);
}

#[test]
fn a_fight_without_the_reader_records_nothing() {
    let effects =
        effects("Target creature you control fights target creature an opponent controls.");
    assert!(effects[0].get("bindExcessToSecondAs").is_none());
}

#[test]
fn a_description_without_a_proven_fighter_refuses_the_spell() {
    for oracle in [
        // Neither fighter is declared as an opponent's.
        "Target creature fights another target creature. If the creature the opponent controls is dealt excess damage this way, add that much {R}.",
        // The opponent's creature is the first fighter, whose excess damage
        // is not recorded.
        "Target creature an opponent controls fights target creature you control. If the creature the opponent controls is dealt excess damage this way, add that much {R}.",
        // No fight at all.
        "Draw a card. If the creature the opponent controls is dealt excess damage this way, add that much {R}.",
    ] {
        assert_ne!(parse(oracle).status, "canonical", "{oracle}");
    }
}
