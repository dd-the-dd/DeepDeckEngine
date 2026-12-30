use serde_json::json;

use crate::oracle::{OracleCardParseRequest, OracleCardParseResult, parse_oracle_card};

fn parse(type_line: &str, oracle: &str) -> OracleCardParseResult {
    parse_oracle_card(OracleCardParseRequest {
        card_name: "Quiet Archive".to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{1}{U}{B}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    })
}

#[test]
fn the_controllers_and_the_action_are_independent_fields() {
    for (controllers, expected) in [
        (
            "your opponents",
            json!({
                "kind": "opponentsOf",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            }),
        ),
        (
            "you",
            json!({ "kind": "controllerOf", "object": { "kind": "self" } }),
        ),
    ] {
        let oracle = format!(
            "Spells and abilities {controllers} control can't cause their controller to search their library."
        );
        let parsed = parse("Legendary Planeswalker \u{2014} Ashiok", &oracle);
        assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
        let rule = parsed.abilities[0].rule.as_ref().expect("a rule");
        assert_eq!(rule["kind"], "staticAbility");
        assert_eq!(
            rule["modifiers"],
            json!([{
                "kind": "prohibitCausedAction",
                "controllers": expected,
                "action": "searchOwnLibrary",
            }])
        );
    }
}

#[test]
fn another_affected_player_or_action_stays_unread() {
    for (type_line, oracle) in [
        (
            "Enchantment",
            "Spells and abilities your opponents control can't cause you to discard cards.",
        ),
        (
            "Enchantment",
            "Spells and abilities you control can't cause you to sacrifice permanents.",
        ),
        (
            "Enchantment",
            "Spells and abilities your opponents control can't cause their controller to draw cards.",
        ),
        (
            "Sorcery",
            "Spells and abilities your opponents control can't cause their controller to search their library.",
        ),
    ] {
        assert_ne!(parse(type_line, oracle).status, "canonical", "{oracle}");
    }
}
