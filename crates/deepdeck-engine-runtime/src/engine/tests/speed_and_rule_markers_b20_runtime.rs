//! Runtime proofs of the batch-20 rule markers: the max-speed ability gate
//! and `Start your engines!` (CR 702.179), opponent-only activation (CR
//! 602.5) and a bounded announced X (CR 107.3, 601.2b).
use super::*;

/// The one max-speed representation (CR 702.179f): the player's speed
/// record compared with 4, as `you have max speed` and the band gate lower.
fn has_max_speed(player: Value) -> Value {
    json!({
        "kind": "compare",
        "left": { "kind": "countPlayerCounters", "counter": "speed", "player": player },
        "operator": ">=",
        "right": { "kind": "integer", "value": 4 },
    })
}

fn controller_has_max_speed() -> Value {
    has_max_speed(json!({ "kind": "controllerOf", "object": { "kind": "self" } }))
}

fn source_for(engine: &mut GameEngine, owner: &str) -> CardInstance {
    let source = test_instance(
        "speed-source",
        test_definition("speed-source", "Creature - Pilot"),
        owner,
    );
    let index = engine.player_index(owner).expect("a fixture player");
    engine.state.players[index].battlefield.push(source.clone());
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    source
}

/// Gas Guzzler / Hazoret: a `Max speed —` ability works only once its
/// controller's speed is 4 (CR 702.179f).
#[test]
fn the_max_speed_gate_opens_at_speed_four() {
    let mut engine = test_engine(2);
    let source = source_for(&mut engine, "player-0");
    let gate = controller_has_max_speed();
    let holds = |engine: &GameEngine| {
        engine.condition_value_with_source(&gate, "player-0", &BTreeMap::new(), Some(&source))
    };
    assert!(!holds(&engine), "no speed");
    engine.state.players[0]
        .counters
        .insert("speed".to_string(), 3);
    assert!(!holds(&engine), "speed 3");
    engine.state.players[0]
        .counters
        .insert("speed".to_string(), 4);
    assert!(holds(&engine), "speed 4");
    // Another player's speed never opens the gate.
    engine.state.players[0]
        .counters
        .insert("speed".to_string(), 1);
    engine.state.players[1]
        .counters
        .insert("speed".to_string(), 4);
    assert!(!holds(&engine), "an opponent at max speed");
}

/// CR 702.179b: a player who controls a permanent with `Start your
/// engines!` and has no speed gets speed 1; a set speed is kept.
#[test]
fn start_your_engines_sets_a_missing_speed_to_one() {
    let mut engine = test_engine(2);
    let mut definition = test_definition("engine-starter", "Creature - Pilot");
    definition.rules = vec![json!({
        "kind": "keywordAbility",
        "ability": { "kind": "startYourEngines" },
    })];
    engine.state.players[0].battlefield.push(test_instance(
        "engine-starter",
        definition,
        "player-0",
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine.start_engines_state_based_action();
    assert_eq!(engine.state.players[0].counters.get("speed"), Some(&1));
    assert_eq!(engine.state.players[1].counters.get("speed"), None);
    engine.state.players[0]
        .counters
        .insert("speed".to_string(), 3);
    engine.start_engines_state_based_action();
    assert_eq!(engine.state.players[0].counters.get("speed"), Some(&3));
}

/// Detention Vortex: `Only your opponents may activate this ability` reads
/// the activating player against the source's controller.
#[test]
fn only_an_opponent_of_the_controller_may_activate() {
    let mut engine = test_engine(2);
    let source = source_for(&mut engine, "player-0");
    let condition = json!({
        "kind": "playerIsOpponentOf",
        "player": { "kind": "abilityController" },
        "of": { "kind": "controllerOfObject", "object": { "kind": "self" } },
    });
    let activator_may = |engine: &GameEngine, activator: &str| {
        engine.condition_value_with_source(&condition, activator, &BTreeMap::new(), Some(&source))
    };
    assert!(activator_may(&engine, "player-1"));
    assert!(!activator_may(&engine, "player-0"));
    // The unused combination: max speed of the source's controller and an
    // opponent activator together.
    let combined = json!({
        "kind": "and",
        "operands": [
            has_max_speed(json!({ "kind": "controllerOfObject", "object": { "kind": "self" } })),
            condition.clone(),
        ],
    });
    engine.state.players[0]
        .counters
        .insert("speed".to_string(), 4);
    assert!(engine.condition_value_with_source(
        &combined,
        "player-1",
        &BTreeMap::new(),
        Some(&source)
    ));
    engine.state.players[0]
        .counters
        .insert("speed".to_string(), 2);
    engine.state.players[1]
        .counters
        .insert("speed".to_string(), 4);
    assert!(!engine.condition_value_with_source(
        &combined,
        "player-1",
        &BTreeMap::new(),
        Some(&source)
    ));
}

fn bounded_x_spell(decision: Value) -> CardDefinition {
    let mut definition = test_definition("bounded-x", "Sorcery");
    definition.mana_cost = "{X}{U}{B}".to_string();
    definition.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "declaration": { "kind": "castingDeclaration", "decisions": [decision] },
        "effects": [],
    })];
    definition
}

fn announced_x_values(engine: &GameEngine, card: &CardDefinition, budget: usize) -> Vec<i64> {
    engine
        .read_card_declarations_with_budget(card, "player-0", None, None, &mut |_, _| {
            Ok::<usize, ()>(budget)
        })
        .ok()
        .expect("the declarations are readable")
        .iter()
        .filter_map(|declaration| declaration.decisions.get("xValue").and_then(Value::as_i64))
        .collect()
}

/// Mind Grind: `X can't be 0` refuses X = 0 while casting; `X can't be
/// greater than N` bounds X by N and by the mana that can still be paid.
#[test]
fn a_bounded_x_refuses_values_outside_its_bounds() {
    let engine = test_engine(2);
    let non_zero = bounded_x_spell(json!({ "id": "xValue", "kind": "chooseNumber", "minimum": 1 }));
    assert_eq!(announced_x_values(&engine, &non_zero, 3), vec![1, 2, 3]);
    let at_most_two = bounded_x_spell(json!({
        "id": "xValue",
        "kind": "chooseNumber",
        "minimum": 0,
        "maximum": { "kind": "integer", "value": 2 },
    }));
    assert_eq!(announced_x_values(&engine, &at_most_two, 5), vec![0, 1, 2]);
    assert_eq!(announced_x_values(&engine, &at_most_two, 1), vec![0, 1]);
}
