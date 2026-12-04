//! Runtime proofs of the batch-19 performer cells: a declared player who
//! looks at their own library and acts on the cards (the `look` performer
//! row), a declaration of up to one target player as a performer (zero or
//! one performance), and a counted extra-turn grant (one turn per count,
//! CR 500.7). Each case starts from Oracle text, so the parser-to-runtime
//! path is the one proved.
use super::*;

fn parse(name: &str, type_line: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .name("clause-subject-verb-cells-parser".to_string())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    assert_eq!(
        parsed.status, "canonical",
        "{oracle}: {:?}",
        parsed.diagnostics
    );
    let rules = parsed
        .abilities
        .iter()
        .map(|ability| ability.rule.clone().expect("canonical ability has a rule"))
        .collect::<Vec<_>>();
    assert!(rules.iter().all(rule_is_executable), "{oracle}: {rules:?}");
    rules
}

/// The first declared target decision id found in `value` (a `chosenTarget`
/// player or a `chosenTargets` population).
fn declared_target_id(value: &Value) -> Option<String> {
    match value {
        Value::Object(map) => {
            if matches!(
                map.get("kind").and_then(Value::as_str),
                Some("chosenTarget" | "chosenTargets")
            ) && let Some(id) = map.get("id").and_then(Value::as_str)
            {
                return Some(id.to_string());
            }
            map.values().find_map(declared_target_id)
        }
        Value::Array(items) => items.iter().find_map(declared_target_id),
        _ => None,
    }
}

/// The resolving object of `rule` from a source card of player 0, with the
/// declared players `targets` under the decision `target_id`.
fn stack_object(rule: &Value, type_line: &str, target_id: &str, targets: &[&str]) -> StackObject {
    let mut stack = StackObject {
        id: "stack:b19-performer".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "b19-source",
            test_definition("b19-source", type_line),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some(rule["kind"].as_str().unwrap_or("spellAbility").to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    for (index, player) in targets.iter().enumerate() {
        let key = if targets.len() == 1 {
            target_id.to_string()
        } else {
            format!("{target_id}:{index}")
        };
        stack.targets.insert(
            key,
            TargetRef::Player {
                player_id: player.to_string(),
            },
        );
    }
    stack
}

fn resolve(engine: &mut GameEngine, rule: &Value, stack: &StackObject) {
    let mut decisions = stack.decisions.clone();
    execute_effects_at_resolution_start(
        engine,
        &rule["effects"],
        stack,
        &mut BTreeMap::new(),
        &mut decisions,
        &mut RandomAi::seeded(19),
    )
    .expect("the effects resolve");
}

/// Real card (Time Stretch): `takes two extra turns` lowers to two grants
/// for the declared player, and both are pending after this turn.
#[test]
fn a_counted_extra_turn_grant_gives_the_declared_player_each_turn() {
    let rules = parse(
        "Time Stretch",
        "Sorcery",
        "Target player takes two extra turns after this one.",
    );
    let rule = &rules[0];
    let grants = rule["effects"]
        .as_array()
        .expect("effects")
        .iter()
        .filter(|effect| effect["kind"] == "grantExtraTurn")
        .count();
    assert_eq!(grants, 2, "{rule:#}");
    let target_id = declared_target_id(&rule["effects"]).expect("a declared player");
    let mut engine = test_engine(2);
    let stack = stack_object(rule, "Sorcery", &target_id, &["player-1"]);
    resolve(&mut engine, rule, &stack);
    let pending = engine
        .state
        .rule_modifiers
        .iter()
        .filter(|modifier| {
            modifier["kind"] == "extraTurnForPlayer" && modifier["playerId"] == "player-1"
        })
        .count();
    assert_eq!(pending, 2, "two extra turns for the target player");
}

/// Real card shape (Veteran Ice Climber): `up to one target player VERBs`
/// is performed by the declared player, and a declaration of no player is
/// an empty performance (CR 115.1, 601.2c).
#[test]
fn an_optional_declared_player_performs_once_or_not_at_all() {
    let rules = parse(
        "Optional Draw Probe",
        "Instant",
        "Up to one target player draws two cards.",
    );
    let rule = &rules[0];
    let target_id = declared_target_id(&rule["effects"]).expect("a declared population");
    for (targets, expected_gain) in [(&[][..], 0usize), (&["player-1"][..], 2usize)] {
        let mut engine = test_engine(2);
        let before = (
            engine.state.players[0].hand.len(),
            engine.state.players[1].hand.len(),
        );
        let stack = stack_object(rule, "Instant", &target_id, targets);
        resolve(&mut engine, rule, &stack);
        assert_eq!(
            engine.state.players[0].hand.len(),
            before.0,
            "the controller does not perform the action"
        );
        assert_eq!(
            engine.state.players[1].hand.len(),
            before.1 + expected_gain,
            "targets: {targets:?}"
        );
    }
}

/// Real card (Ashnod's Cylix): the declared player looks at the top three
/// cards of their own library, keeps one on top and exiles the rest; the
/// controller's library is untouched.
#[test]
fn a_declared_player_looks_at_and_acts_on_their_own_library() {
    let rules = parse(
        "Ashnod's Cylix",
        "Artifact",
        "{3}, {T}: Target player looks at the top three cards of their library, puts one of them back on top of their library, then exiles the rest.",
    );
    let rule = rules
        .iter()
        .find(|rule| rule["kind"] == "activatedAbility")
        .expect("the activated ability");
    let target_id = declared_target_id(&rule["effects"]).expect("a declared player");
    let mut engine = test_engine(2);
    let library = |engine: &GameEngine, player: usize| engine.state.players[player].library.len();
    let before = (library(&engine, 0), library(&engine, 1));
    let exile_before = engine.state.players[1].exile.len();
    let stack = stack_object(rule, "Artifact", &target_id, &["player-1"]);
    resolve(&mut engine, rule, &stack);
    assert_eq!(library(&engine, 0), before.0, "controller's library");
    assert_eq!(library(&engine, 1), before.1 - 2, "one of three stays");
    assert_eq!(engine.state.players[1].exile.len(), exile_before + 2);
}
