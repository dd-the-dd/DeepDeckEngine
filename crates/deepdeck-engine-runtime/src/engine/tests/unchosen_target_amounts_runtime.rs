//! An `up to one target` slot left empty (CR 601.2c) whose object an amount
//! measures: `becomes an artifact creature with power and toughness each
//! equal to its mana value`, `you gain life equal to its power`. The
//! ability resolves and does nothing with the missing object; it is never
//! an unresolved number that stops the game.
use super::*;

fn rules_of(type_line: &str, cost: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: "Probe".to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(cost.to_string()),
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
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect()
}

fn engine_with(permanents: Vec<CardInstance>) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    for player in &mut engine.state.players {
        player.battlefield.clear();
    }
    engine.state.players[0].battlefield = permanents;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

fn permanent(id: &str, type_line: &str, cost: &str) -> CardInstance {
    let mut card = test_instance(id, test_definition(id, type_line), "player-0");
    card.definition.mana_cost = cost.to_string();
    card.summoning_sick = false;
    card
}

/// Resolves `rule` of `source` with its one optional slot given `target`,
/// or the committed empty selection.
fn resolve(engine: &mut GameEngine, source: &str, kind: &str, rule: &Value, target: Option<&str>) {
    let declared = &rule["declaration"]["decisions"][0];
    assert_eq!(declared["minimum"], 0, "an optional slot: {rule:#}");
    let slot = declared["id"].as_str().expect("a target slot").to_string();
    let mut decisions = BTreeMap::new();
    let mut targets = BTreeMap::new();
    match target {
        Some(id) => {
            targets.insert(
                slot,
                TargetRef::Permanent {
                    instance_id: id.to_string(),
                },
            );
        }
        None => {
            decisions.insert(slot, json!([]));
        }
    }
    let (player, index) = engine.permanent_position(source).expect("source exists");
    let stack = StackObject {
        id: format!("stack:{source}"),
        controller: "player-0".to_string(),
        card: engine.state.players[player].battlefield[index].clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some(kind.to_string()),
        ability_rule: Some(rule.clone()),
        decisions: decisions.clone(),
        targets,
    };
    execute_effects_at_resolution_start(
        engine,
        &rule["effects"],
        &stack,
        &mut BTreeMap::new(),
        &mut decisions,
        &mut EmeritusDecisionProvider,
    )
    .expect("the ability resolves");
}

const ANIMATE: &str = "+1: Until your next turn, up to one target noncreature artifact becomes an artifact creature with power and toughness each equal to its mana value.";

/// Karn, the Great Creator's +1 with no artifact to name: a legal
/// activation (the loyalty is the point of it) that used to stop the game.
#[test]
fn an_animation_with_no_target_chosen_resolves_and_changes_nothing() {
    let rules = rules_of("Legendary Planeswalker \u{2014} Karn", "{4}", ANIMATE);
    let rule = rules
        .iter()
        .find(|rule| rule["declaration"]["decisions"][0]["minimum"] == 0)
        .expect("the +1");
    let board = || {
        engine_with(vec![
            permanent("karn", "Legendary Planeswalker \u{2014} Karn", "{4}"),
            permanent("relic", "Artifact", "{3}"),
            permanent("mox", "Artifact", ""),
        ])
    };
    let mut engine = board();
    let before = engine.state.players[0].battlefield.clone();
    resolve(&mut engine, "karn", "activatedAbility", rule, None);
    assert_eq!(engine.state.players[0].battlefield, before);

    let mut engine = board();
    resolve(&mut engine, "karn", "activatedAbility", rule, Some("relic"));
    let relic = &engine.state.players[0].battlefield[1];
    assert!(engine.permanent_is_creature(relic));
    assert_eq!(engine.current_power(relic), 3);
    assert_eq!(engine.current_toughness(relic), 3);
}

/// `You gain life equal to its power`: the recipient exists, the measured
/// creature does not (CR 107.2), so the player gains 0 life.
#[test]
fn an_amount_measured_on_no_target_is_zero() {
    let oracle = "When this creature enters, tap up to one target creature. You gain life equal to its power.";
    let rules = rules_of("Creature \u{2014} Unicorn", "{2}{G}", oracle);
    let rule = rules
        .iter()
        .find(|rule| rule["event"]["kind"] == "enterBattlefield")
        .expect("the entry trigger");
    let board = || {
        let mut giant = permanent("giant", "Creature - Giant", "{4}{G}");
        giant.definition.power = Some("5".to_string());
        giant.definition.toughness = Some("5".to_string());
        engine_with(vec![
            permanent("unicorn", "Creature \u{2014} Unicorn", "{2}{G}"),
            giant,
        ])
    };
    let mut engine = board();
    resolve(&mut engine, "unicorn", "triggeredAbility", rule, None);
    assert_eq!(engine.state.players[0].life, 20);
    let mut engine = board();
    resolve(
        &mut engine,
        "unicorn",
        "triggeredAbility",
        rule,
        Some("giant"),
    );
    assert_eq!(engine.state.players[0].life, 25);
}

/// Only a committed empty selection measures 0: a slot that no decision
/// mentions is a missing designation, and stays an error.
#[test]
fn a_slot_nobody_declared_is_still_an_unresolved_number() {
    let mut engine = engine_with(vec![permanent("karn", "Artifact", "{4}")]);
    let stack = StackObject {
        id: "stack:karn".to_string(),
        controller: "player-0".to_string(),
        card: engine.state.players[0].battlefield[0].clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let amount = json!({
        "kind": "manaValueOf",
        "object": { "kind": "chosenTarget", "id": "targetPermanent" },
    });
    let read = |engine: &mut GameEngine, decisions: &BTreeMap<String, Value>| {
        engine.checked_runtime_numeric_expression(
            &amount,
            &stack,
            &BTreeMap::new(),
            decisions,
            "probe",
        )
    };
    assert!(read(&mut engine, &BTreeMap::new()).is_err());
    let left_empty = BTreeMap::from([("targetPermanent".to_string(), json!([]))]);
    assert_eq!(read(&mut engine, &left_empty).expect("a number"), 0);
}
