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
        .read_card_declarations_with_budget(
            card,
            "player-0",
            None,
            TargetingSource::spell(card),
            None,
            &mut |_, _| Ok::<usize, ()>(budget),
        )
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

fn speed_of(engine: &GameEngine, index: usize) -> Option<i32> {
    engine.state.players[index].counters.get("speed").copied()
}

fn pending_speed_triggers(engine: &GameEngine) -> usize {
    engine
        .state
        .stack
        .iter()
        .filter(|object| {
            object
                .ability_rule
                .as_ref()
                .is_some_and(|rule| rule["event"]["kind"] == "speedIncreaseTrigger")
        })
        .count()
}

/// CR 702.179d: an opponent's life loss during the active player's turn
/// triggers the active player's inherent speed ability. The increase is a
/// triggered ability on the stack, not an immediate change, and the ability
/// triggers only once each turn.
#[test]
fn speed_increases_through_a_triggered_ability_once_each_turn() {
    let mut engine = test_engine(3);
    engine.state.active_player = 0;
    engine.state.players[0]
        .counters
        .insert("speed".to_string(), 1);
    engine
        .lose_life("player-1", 2, "speed-test-source")
        .expect("the opponent loses life");
    assert_eq!(pending_speed_triggers(&engine), 1, "the ability triggers");
    assert_eq!(
        speed_of(&engine, 0),
        Some(1),
        "nothing changes before it resolves"
    );
    engine
        .resolve_top_stack(&mut RandomAi::seeded(7))
        .expect("the speed ability resolves");
    assert_eq!(speed_of(&engine, 0), Some(2));
    // Once each turn: another opponent's loss this turn does not trigger.
    engine
        .lose_life("player-2", 1, "speed-test-source")
        .expect("another opponent loses life");
    assert_eq!(pending_speed_triggers(&engine), 0);
    // The active player's own loss never triggers it.
    engine.state.turn_number += 1;
    engine
        .lose_life("player-0", 1, "speed-test-source")
        .expect("the active player loses life");
    assert_eq!(pending_speed_triggers(&engine), 0);
    // A new turn: the ability triggers again.
    engine
        .lose_life("player-1", 1, "speed-test-source")
        .expect("the opponent loses life");
    assert_eq!(pending_speed_triggers(&engine), 1);
    // A player without speed has no speed ability (CR 702.179b).
    let mut without_speed = test_engine(2);
    without_speed.state.active_player = 0;
    without_speed
        .lose_life("player-1", 3, "speed-test-source")
        .expect("the opponent loses life");
    assert_eq!(pending_speed_triggers(&without_speed), 0);
    assert_eq!(speed_of(&without_speed, 0), None);
}

/// CR 702.179d, 603.4: `if that player's speed is less than 4` is checked
/// as the ability triggers and as it resolves. At max speed it does not
/// trigger and so does not use the turn's trigger; a speed that reached 4
/// while the ability waited stays 4.
#[test]
fn the_speed_ability_checks_its_intervening_if_twice() {
    let mut engine = test_engine(2);
    engine.state.active_player = 0;
    engine.state.players[0]
        .counters
        .insert("speed".to_string(), 4);
    engine
        .lose_life("player-1", 1, "speed-test-source")
        .expect("the opponent loses life");
    assert_eq!(
        pending_speed_triggers(&engine),
        0,
        "max speed does not trigger"
    );
    engine.state.players[0]
        .counters
        .insert("speed".to_string(), 3);
    engine
        .lose_life("player-1", 1, "speed-test-source")
        .expect("the opponent loses life");
    assert_eq!(
        pending_speed_triggers(&engine),
        1,
        "the untriggered ability left the turn's trigger unused"
    );
    engine.state.players[0]
        .counters
        .insert("speed".to_string(), 4);
    engine
        .resolve_top_stack(&mut RandomAi::seeded(7))
        .expect("the speed ability resolves");
    assert_eq!(speed_of(&engine, 0), Some(4));
}

/// CR 702.179f, 109.5: a max speed ability of a card in a graveyard reads
/// the speed of the player who may activate it, its owner, never a stale
/// controller recorded on the card.
#[test]
fn a_graveyard_max_speed_ability_reads_its_owners_speed() {
    let mut definition = test_definition("graveyard-racer", "Creature - Pilot");
    definition.rules = vec![json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "activationZone": "graveyard",
        "activationCondition": controller_has_max_speed(),
        "costs": [{ "kind": "exileSource", "object": { "kind": "self" }, "zone": "graveyard" }],
        "effects": [{
            "kind": "gainLife",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "amount": { "kind": "integer", "value": 2 },
        }],
    })];
    assert!(activated_rule_supported(&definition.rules[0]));
    let offered = |owner_speed: i32, other_speed: i32| {
        let mut engine = test_engine(2);
        engine.state.step = GameStep::PrecombatMain;
        let mut card = test_instance("graveyard-racer", definition.clone(), "player-0");
        card.controller = "player-1".to_string();
        engine.state.players[0].graveyard.push(card);
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        engine.state.players[0]
            .counters
            .insert("speed".to_string(), owner_speed);
        engine.state.players[1]
            .counters
            .insert("speed".to_string(), other_speed);
        engine.legal_priority_actions(0).iter().any(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("graveyard-racer")
        })
    };
    assert!(offered(4, 1), "the owner has max speed");
    assert!(!offered(3, 4), "another player's max speed never opens it");
}

/// Bolg of the North: the reflexive trigger's `where X is that excess
/// damage` reads the damage instruction before its conditional, so the
/// whole card executes and amasses X.
#[test]
fn bolg_of_the_north_amasses_the_excess_damage() {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: "Bolg of the North".to_string(),
        type_line: "Legendary Creature \u{2014} Goblin Soldier".to_string(),
        mana_cost: Some("{2}{B}{R}".to_string()),
        oracle_text: Some("When Bolg enters, you may sacrifice another creature. When you do, Bolg deals damage equal to that creature's power to another target creature. If excess damage was dealt this way, amass Goblins X, where X is that excess damage. (Put X +1/+1 counters on an Army you control. It's also a Goblin. If you don't control an Army, create a 0/0 black Goblin Army creature token first.)".to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:?}", parsed.diagnostics);
    let rule = parsed.abilities[0].rule.clone().expect("a rule");
    assert!(rule_is_executable(&rule), "{rule:#}");
    let bound = super::super::action_result_readers::bind_rule(&rule).into_owned();
    assert!(
        !bound.to_string().contains("pendingActionResultQuantity"),
        "{bound:#}"
    );
    assert!(bound.to_string().contains(
        "\"id\":\"whereX\",\"kind\":\"bind\",\"value\":{\"id\":\"actionResult:0\",\"kind\":\"boundValue\"}"
    ), "{bound:#}");
}
