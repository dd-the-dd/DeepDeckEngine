//! Created and delayed triggers over the full step and event grammar
//! (CR 603.7): steps and phases of a named turn, and a created trigger that
//! declares its own targets when it triggers (CR 603.3d).
use super::*;

fn creature(id: &str, owner: &str) -> CardInstance {
    test_instance(id, test_definition(id, "Creature"), owner)
}

fn life_of(engine: &GameEngine, id: &str) -> i32 {
    engine
        .state
        .players
        .iter()
        .find(|player| player.id == id)
        .expect("player")
        .life
}

fn plus_counters(engine: &GameEngine, id: &str) -> i64 {
    engine
        .state
        .players
        .iter()
        .flat_map(|player| player.battlefield.iter())
        .find(|card| card.instance_id == id)
        .and_then(|card| card.counters.get("+1/+1").map(|count| *count as i64))
        .unwrap_or(0)
}

/// The canonical rule of a one-ability card parsed from Oracle text,
/// proved executable before it runs.
fn parsed_rule(type_line: &str, text: &str) -> Value {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Probe".to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(
        parsed.status, "canonical",
        "{text}: {:#?}",
        parsed.abilities
    );
    let rule = parsed.abilities[0].rule.clone().expect("a canonical rule");
    assert!(rule_is_executable(&rule), "{text}: {rule:#}");
    rule
}

/// Runs the installing action of a parsed rule alone, controlled by
/// `player-0`.
fn install(engine: &mut GameEngine, rule: &Value, index: usize) {
    let effects = json!([rule["effects"][index].clone()]);
    let stack = StackObject {
        id: "stack:b16-installer".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "b16-installer",
            test_definition("b16-installer", "Sorcery"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    execute_effects_at_resolution_start(
        engine,
        &effects,
        &stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut RandomAi::seeded(7),
    )
    .expect("the installing action resolves");
}

/// `your next main phase` waits for either main phase of its controller's
/// turn (CR 505.1), never another step.
#[test]
fn a_main_phase_trigger_wakes_at_the_next_main_phase_only() {
    let rule = parsed_rule(
        "Instant",
        "You gain 1 life. At the beginning of your next main phase, you gain 2 life.",
    );
    assert_eq!(rule["effects"][1]["step"], "mainPhase", "{rule:#}");
    let mut engine = test_engine(2);
    engine.state.active_player = 0;
    install(&mut engine, &rule, 1);
    assert_eq!(engine.fire_delayed_step_triggers("endStep"), 0);
    assert_eq!(engine.fire_delayed_step_triggers("beginCombat"), 0);
    let life = life_of(&engine, "player-0");
    assert_eq!(engine.fire_delayed_step_triggers("postcombatMain"), 1);
    engine
        .resolve_top_stack(&mut RandomAi::seeded(7))
        .expect("the delayed trigger resolves");
    assert_eq!(life_of(&engine, "player-0"), life + 2);
    assert_eq!(
        engine.fire_delayed_step_triggers("precombatMain"),
        0,
        "the delayed trigger was consumed"
    );
}

/// `the end step on your next turn` skips this turn's end step and an
/// opponent's turn (CR 500.1, 603.7a).
#[test]
fn the_end_step_on_your_next_turn_skips_this_turn_and_other_turns() {
    let rule = parsed_rule(
        "Sorcery",
        "You gain 1 life. At the beginning of the end step on your next turn, you gain 2 life.",
    );
    assert_eq!(rule["effects"][1]["nextTurn"], true, "{rule:#}");
    let mut engine = test_engine(2);
    engine.state.active_player = 0;
    install(&mut engine, &rule, 1);
    assert_eq!(engine.fire_delayed_step_triggers("endStep"), 0, "this turn");
    engine.state.turn_number += 1;
    engine.state.active_player = 1;
    assert_eq!(
        engine.fire_delayed_step_triggers("endStep"),
        0,
        "an opponent's turn"
    );
    engine.state.turn_number += 1;
    engine.state.active_player = 0;
    assert_eq!(engine.fire_delayed_step_triggers("endStep"), 1);
}

/// A created trigger declares its own target when it triggers (CR 603.3d):
/// the creating spell declared only its own target, and the trigger's target
/// is chosen among the objects that exist when it triggers.
#[test]
fn a_created_trigger_chooses_its_own_target_when_it_triggers() {
    // Unseen combination: a keyword grant, then a created death trigger
    // whose action targets.
    let rule = parsed_rule(
        "Instant",
        "Target creature gains flying until end of turn. Whenever a creature you control dies this turn, put a +1/+1 counter on target creature you control.",
    );
    let install_rule = &rule["effects"][1];
    assert_eq!(install_rule["kind"], "installCreatedTrigger", "{rule:#}");
    assert_eq!(
        install_rule["declaration"]["decisions"][0]["kind"],
        "chooseTargets"
    );
    assert_eq!(
        rule["declaration"]["decisions"].as_array().map(Vec::len),
        Some(1),
        "the creating spell declares only its own target"
    );
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        creature("victim", "player-0"),
        creature("survivor", "player-0"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    install(&mut engine, &rule, 1);
    engine
        .move_permanent_to_graveyard("victim", "destroyed")
        .expect("the creature dies");
    assert_eq!(engine.state.stack.len(), 1, "the created trigger triggers");
    engine
        .commit_pending_triggered_targets(&mut RandomAi::seeded(7))
        .expect("the trigger's own target is chosen");
    assert_eq!(
        engine.state.stack[0].targets.values().collect::<Vec<_>>(),
        vec![&TargetRef::Permanent {
            instance_id: "survivor".to_string()
        }]
    );
    engine
        .resolve_top_stack(&mut RandomAi::seeded(7))
        .expect("the created trigger resolves");
    assert_eq!(plus_counters(&engine, "survivor"), 1);
}
