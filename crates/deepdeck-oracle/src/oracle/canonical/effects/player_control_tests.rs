use serde_json::{Value, json};

use crate::oracle::{OracleCardParseRequest, OracleCardParseResult, parse_oracle_card};

fn parse(name: &str, type_line: &str, mana_cost: &str, oracle: &str) -> OracleCardParseResult {
    parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(mana_cost.to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    })
}

/// Every `controlPlayer` of the card, wherever it is nested.
fn controls(parsed: &OracleCardParseResult) -> Vec<Value> {
    fn collect(value: &Value, found: &mut Vec<Value>) {
        match value {
            Value::Object(object) => {
                if value["kind"] == "controlPlayer" {
                    found.push(value.clone());
                }
                object.values().for_each(|child| collect(child, found));
            }
            Value::Array(items) => items.iter().for_each(|child| collect(child, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for ability in &parsed.abilities {
        if let Some(rule) = &ability.rule {
            collect(rule, &mut found);
        }
    }
    found
}

const REMINDER: &str = "(You see all cards that player could see and make all decisions for them.)";

#[test]
fn the_printed_player_controlling_cards_are_read() {
    let mindslaver = format!(
        "{{4}}, {{T}}, Sacrifice Mindslaver: You control target player during that player's next turn. {REMINDER}"
    );
    let worst_fears = format!(
        "You control target player during that player's next turn. Exile Worst Fears. {REMINDER}"
    );
    let cube = format!(
        "Whenever you draw your second card each turn, create a 2/1 black Villain creature token with menace and put a plan counter on this enchantment.\nWhen the seventh plan counter is put on this enchantment, sacrifice it. When you do, you control target opponent during their next turn. {REMINDER}"
    );
    for (name, type_line, mana_cost, oracle, windows) in [
        (
            "Mindslaver",
            "Legendary Artifact",
            "{6}",
            mindslaver.as_str(),
            vec!["nextTurn"],
        ),
        (
            "Worst Fears",
            "Sorcery",
            "{7}{B}",
            worst_fears.as_str(),
            vec!["nextTurn"],
        ),
        (
            "Sorin Markov",
            "Legendary Planeswalker \u{2014} Sorin",
            "{3}{B}{B}{B}",
            "\u{2212}7: You control target player during that player's next turn.",
            vec!["nextTurn"],
        ),
        (
            "Construct a Cosmic Cube",
            "Enchantment \u{2014} Plan",
            "{1}{U}{B}",
            cube.as_str(),
            vec!["nextTurn"],
        ),
    ] {
        let parsed = parse(name, type_line, mana_cost, oracle);
        assert_eq!(
            parsed.status, "canonical",
            "{name}: {:#?}",
            parsed.abilities
        );
        let read = controls(&parsed);
        assert_eq!(
            read.iter()
                .map(|control| control["window"].as_str().expect("a window"))
                .collect::<Vec<_>>(),
            windows,
            "{name}"
        );
        assert!(
            read.iter()
                .all(|control| control.get("extraTurnAfter").is_none())
        );
    }
}

#[test]
fn emrakul_gives_an_extra_turn_after_the_controlled_one() {
    let parsed = parse(
        "Emrakul, the Promised End",
        "Legendary Creature \u{2014} Eldrazi",
        "{13}",
        "This spell costs {1} less to cast for each card type among cards in your graveyard.\nWhen you cast this spell, you gain control of target opponent during that player's next turn. After that turn, that player takes an extra turn.\nFlying, trample, protection from instants",
    );
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let read = controls(&parsed);
    assert_eq!(read.len(), 1);
    assert_eq!(read[0]["window"], "nextTurn");
    assert_eq!(read[0]["extraTurnAfter"], true);
}

#[test]
fn opposition_agent_controls_the_search_and_exiles_what_it_finds() {
    let parsed = parse(
        "Opposition Agent",
        "Creature \u{2014} Human Rogue",
        "{2}{B}",
        "Flash\nYou control your opponents while they're searching their libraries.\nWhile an opponent is searching their library, they exile each card they find. You may play those cards for as long as they remain exiled, and you may spend mana as though it were mana of any color to cast them.",
    );
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let modifiers = parsed
        .abilities
        .iter()
        .filter_map(|ability| ability.rule.as_ref())
        .filter(|rule| rule["kind"] == "staticAbility")
        .flat_map(|rule| rule["modifiers"].as_array().cloned().unwrap_or_default())
        .collect::<Vec<_>>();
    let opponents = json!({
        "kind": "opponentsOf",
        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
    });
    assert!(modifiers.contains(&json!({
        "kind": "controlSearchingPlayers", "players": opponents,
    })));
    assert!(modifiers.contains(&json!({
        "kind": "exileCardsFoundInLibrary",
        "players": opponents,
        "spendManaAsThough": { "spent": "any", "asThough": "anyColor" },
    })));
}

#[test]
fn a_control_without_a_supported_window_stays_unread() {
    for oracle in [
        "You control target player during their next upkeep.",
        "You control target player during your next turn.",
    ] {
        let parsed = parse("Quiet Hand", "Sorcery", "{3}{B}", oracle);
        assert_ne!(parsed.status, "canonical", "{oracle}");
    }
}
