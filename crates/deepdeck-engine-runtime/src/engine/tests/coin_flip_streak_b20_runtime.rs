//! `flip a coin until you lose a flip` (CR 705.2): one coin at a time, the
//! streak ending with its first lost flip, every flip one outcome of the
//! same instruction. Proven over the engine's seeded generator.
use super::*;

fn controller() -> Value {
    json!({ "kind": "controllerOf", "object": { "kind": "self" } })
}

fn compile(name: &str, type_line: &str, oracle_text: &str, ability: usize) -> Value {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: None,
        oracle_text: Some(oracle_text.to_string()),
        layout: None,
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let rule = parsed.abilities[ability]
        .rule
        .clone()
        .expect("canonical rule");
    assert!(rule_is_executable(&rule), "{rule:#}");
    rule
}

fn spell_stack() -> StackObject {
    StackObject {
        id: "coin-streak".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "coin-streak-source",
            test_definition("coin-streak-source", "Sorcery"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn flips(engine: &GameEngine) -> Vec<bool> {
    engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == "coinFlipped")
        .map(|event| event.detail["won"].as_bool().expect("a flip outcome"))
        .collect()
}

/// Unseen combination: the streak's won flips read by another action.
#[test]
fn a_flip_streak_ends_at_its_first_loss_and_counts_every_win() {
    let rule = compile(
        "Test Lucky Streak",
        "Sorcery",
        "Flip a coin until you lose a flip. You gain 1 life for each flip you won.",
        0,
    );
    assert_eq!(rule["effects"][0]["untilFlipLost"], json!(true), "{rule:#}");
    let mut longest = 0;
    for seed in 0..24 {
        let mut engine = test_engine(2);
        engine.rng = StdRng::seed_from_u64(seed);
        execute_effects_at_resolution_start(
            &mut engine,
            &rule["effects"],
            &spell_stack(),
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut RandomAi::seeded(7),
        )
        .expect("the program resolves");
        let streak = flips(&engine);
        let (last, wins) = streak.split_last().expect("at least one flip");
        assert!(!last, "the streak ends with a lost flip: {streak:?}");
        assert!(wins.iter().all(|won| *won), "every earlier flip was won");
        assert_eq!(
            engine.state.players[0].life,
            20 + i32::try_from(wins.len()).expect("a short streak"),
            "one life per won flip"
        );
        longest = longest.max(wins.len());
    }
    assert!(longest > 0, "some seed wins a flip before losing one");
}

/// A streak flips one coin at a time; any other count is refused.
#[test]
fn a_flip_streak_flips_one_coin_at_a_time() {
    let streak = |count: i64, until: Value| {
        json!({
            "kind": "flipCoins",
            "player": controller(),
            "count": { "kind": "integer", "value": count },
            "bind": "randomOutcome:coinFlip",
            "untilFlipLost": until,
        })
    };
    assert!(effect_supported(&streak(1, json!(true))));
    assert!(!effect_supported(&streak(1, json!("yes"))));
    let mut engine = test_engine(2);
    let error = execute_effects_at_resolution_start(
        &mut engine,
        &json!([streak(2, json!(true))]),
        &spell_stack(),
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut RandomAi::seeded(7),
    );
    assert!(error.is_err(), "two coins per flip is no streak");
}
