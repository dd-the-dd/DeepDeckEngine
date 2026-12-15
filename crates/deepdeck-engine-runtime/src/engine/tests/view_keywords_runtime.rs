//! Real Oracle text -> engine -> the keyword list a view shows on each
//! battlefield permanent (`calculatedStats[id].keywords`): printed, granted
//! by a static or until end of turn, lost, and on non-creature permanents.
use super::*;

fn parsed_rules(name: &str, type_line: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    assert_eq!(
        parsed.status, "canonical",
        "{oracle}: {:#?}",
        parsed.abilities
    );
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .flat_map(|rule| crate::oracle::keyword_expansion_rules(&rule))
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect()
}

fn permanent(id: &str, type_line: &str, owner: &str, oracle: Option<&str>) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    if let Some(oracle) = oracle {
        definition.rules = parsed_rules(id, type_line, oracle);
    }
    let mut card = test_instance(id, definition, owner);
    card.summoning_sick = false;
    card
}

fn keywords(engine: &GameEngine, instance_id: &str) -> Vec<String> {
    GameEngine::calculated_permanent_stats(&engine.state)
        .remove(instance_id)
        .expect("every battlefield permanent has an entry")
        .keywords
}

#[test]
fn a_printed_keyword_is_listed_with_the_creature_stats() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![permanent(
        "drake",
        "Creature - Drake",
        "player-0",
        Some("Flying, vigilance"),
    )];

    let stats = GameEngine::calculated_permanent_stats(&engine.state);

    assert_eq!(
        stats["drake"],
        CalculatedPermanentStats {
            current_power: Some(2),
            current_toughness: Some(2),
            keywords: vec!["flying".to_string(), "vigilance".to_string()],
        }
    );
}

#[test]
fn a_static_grant_adds_the_keyword_to_every_affected_creature() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        permanent(
            "fervor",
            "Enchantment",
            "player-0",
            Some("Creatures you control have haste."),
        ),
        permanent("bear", "Creature - Bear", "player-0", None),
    ];
    engine.state.players[1].battlefield = vec![permanent(
        "opposing-bear",
        "Creature - Bear",
        "player-1",
        None,
    )];

    assert_eq!(keywords(&engine, "bear"), vec!["haste"]);
    assert!(keywords(&engine, "opposing-bear").is_empty());
    assert!(keywords(&engine, "fervor").is_empty());
}

#[test]
fn an_until_end_of_turn_grant_is_listed_until_it_expires() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield =
        vec![permanent("bear", "Creature - Bear", "player-0", None)];
    // The modifier a resolved `gains trample until end of turn` installs.
    let expires_before_turn = engine.state.turn_number + 1;
    engine.state.rule_modifiers.push(json!({
        "kind": "temporaryKeywordUntilTurn",
        "cardInstanceId": "bear",
        "keyword": "trample",
        "expiresBeforeTurn": expires_before_turn,
    }));

    assert_eq!(keywords(&engine, "bear"), vec!["trample"]);

    engine.state.turn_number += 1;
    assert!(keywords(&engine, "bear").is_empty());
}

#[test]
fn a_lost_keyword_is_not_listed() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        permanent(
            "drake",
            "Creature - Drake",
            "player-0",
            Some("Flying\nLifelink"),
        ),
        permanent(
            "gravity-sphere",
            "World Enchantment",
            "player-0",
            Some("All creatures lose flying."),
        ),
    ];

    assert_eq!(keywords(&engine, "drake"), vec!["lifelink"]);

    engine.state.rule_modifiers.push(json!({
        "kind": "loseAllAbilities",
        "cardInstanceId": "drake",
    }));
    assert!(keywords(&engine, "drake").is_empty());
}

#[test]
fn ward_and_protection_are_listed_without_their_parameter() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        permanent("warded", "Creature - Spirit", "player-0", Some("Ward {2}")),
        permanent(
            "knight",
            "Creature - Knight",
            "player-0",
            Some("First strike, protection from red"),
        ),
    ];

    assert_eq!(keywords(&engine, "warded"), vec!["ward"]);
    assert_eq!(
        keywords(&engine, "knight"),
        vec!["firstStrike", "protection"]
    );
}

#[test]
fn a_non_creature_permanent_gets_keywords_without_stats() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        permanent("relic", "Artifact", "player-0", Some("Indestructible")),
        permanent("plains", "Basic Land - Plains", "player-0", None),
    ];

    let stats = GameEngine::calculated_permanent_stats(&engine.state);

    assert_eq!(
        stats["relic"],
        CalculatedPermanentStats {
            current_power: None,
            current_toughness: None,
            keywords: vec!["indestructible".to_string()],
        }
    );
    assert_eq!(stats["plains"], CalculatedPermanentStats::default());
    // The creature-only reader keeps its shape for rules and fixtures.
    assert!(GameEngine::effective_power_toughness(&engine.state).is_empty());
}

#[test]
fn the_view_json_omits_empty_keywords_and_missing_stats() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        permanent("drake", "Creature - Drake", "player-0", Some("Flying")),
        permanent("bear", "Creature - Bear", "player-0", None),
        permanent("relic", "Artifact", "player-0", Some("Indestructible")),
        permanent("plains", "Basic Land - Plains", "player-0", None),
    ];

    let json = serde_json::to_value(GameEngine::calculated_permanent_stats(&engine.state))
        .expect("the stats serialize");

    assert_eq!(
        json,
        json!({
            "drake": { "currentPower": 2, "currentToughness": 2, "keywords": ["flying"] },
            "bear": { "currentPower": 2, "currentToughness": 2 },
            "relic": { "keywords": ["indestructible"] },
            "plains": {},
        })
    );
    // Data written before keywords existed still reads.
    let older: CalculatedPermanentStats =
        serde_json::from_value(json!({ "currentPower": 3, "currentToughness": 1 }))
            .expect("older stats deserialize");
    assert_eq!(older.keywords, Vec::<String>::new());
    assert_eq!(older.current_power, Some(3));
}
