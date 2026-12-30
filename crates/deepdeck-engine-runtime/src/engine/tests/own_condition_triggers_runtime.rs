//! Real Oracle text -> engine: a triggered ability's intervening `if` (CR
//! 603.4) reads the ability's own record and its own event, whatever path
//! publishes it, and an amount without a value is reported.
use super::parsed_card_support::{parsed_rules, put_permanent, stack_for};
use super::*;

const CARPET: &str = "At the beginning of each of your main phases, if you haven't added mana with this ability this turn, you may add X mana of any one color, where X is the number of Islands target opponent controls.";

/// Carpet of Flowers for player 0 against `islands` Islands.
fn carpet_against(islands: usize) -> GameEngine {
    let mut engine = test_engine(2);
    for player in &mut engine.state.players {
        player.battlefield.clear();
        player.mana_pool.clear();
    }
    put_permanent(
        &mut engine,
        0,
        "carpet",
        "Enchantment",
        parsed_rules("Carpet of Flowers", "Enchantment", "{G}", CARPET),
    );
    for index in 0..islands {
        put_permanent(
            &mut engine,
            1,
            &format!("island-{index}"),
            "Basic Land — Island",
            Vec::new(),
        );
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

/// Answers `you may`, and keeps what was offered.
struct May {
    accept: bool,
    offered: usize,
}

impl DecisionProvider for May {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.kind == DecisionKind::ResolutionChoice
            && let Some(perform) = request
                .options
                .iter()
                .position(|option| option.label.contains("optional effects"))
        {
            self.offered += 1;
            return Ok(if self.accept { perform } else { 1 - perform });
        }
        Ok(0)
    }
}

/// Begins `step`; returns whether the ability triggered and what is floating
/// for player 0 once it resolved.
fn begin(engine: &mut GameEngine, step: &str, accept: bool) -> (bool, Vec<String>) {
    engine.state.players[0].mana_pool.clear();
    engine.enqueue_step_triggers(step);
    let triggered = !engine.state.stack.is_empty();
    if triggered {
        let mut provider = May { accept, offered: 0 };
        engine
            .resolve_top_stack(&mut provider)
            .expect("the trigger resolves");
        assert_eq!(provider.offered, 1, "`you may` is asked");
    }
    let pool = engine.state.players[0]
        .mana_pool
        .iter()
        .map(|mana| mana.symbol.clone())
        .collect();
    (triggered, pool)
}

#[test]
fn an_ability_that_added_no_mana_yet_triggers_and_adds_once_a_turn() {
    // Three Islands: three mana of one color, then not again this turn.
    let mut engine = carpet_against(3);
    let (triggered, pool) = begin(&mut engine, "precombatMain", true);
    assert!(triggered);
    assert_eq!(pool.len(), 3);
    assert!(pool.iter().all(|symbol| *symbol == pool[0]), "{pool:?}");
    assert!(!begin(&mut engine, "postcombatMain", true).0);
    engine.state.turn_number += 1;
    assert_eq!(begin(&mut engine, "precombatMain", true).1.len(), 3);

    // Declined, it has added nothing: the second main phase triggers.
    let mut engine = carpet_against(3);
    assert_eq!(
        begin(&mut engine, "precombatMain", false),
        (true, Vec::new())
    );
    assert_eq!(begin(&mut engine, "postcombatMain", true).1.len(), 3);

    // No Island: it triggers in both main phases and adds nothing.
    let mut engine = carpet_against(0);
    for step in ["precombatMain", "postcombatMain"] {
        assert_eq!(begin(&mut engine, step, true), (true, Vec::new()), "{step}");
    }
}

#[test]
fn that_player_of_a_step_condition_is_the_player_whose_step_began() {
    for (own_hand, their_hand, triggers) in [(5, 1, true), (0, 5, false)] {
        let mut engine = test_engine(2);
        put_permanent(
            &mut engine,
            0,
            "muse",
            "Creature — Spirit",
            parsed_rules(
                "Lavaborn Muse",
                "Creature — Spirit",
                "{3}{R}",
                "At the beginning of each opponent's upkeep, if that player has two or fewer cards in hand, this creature deals 3 damage to that player.",
            ),
        );
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        engine.state.players[0].hand.truncate(own_hand);
        engine.state.players[1].hand.truncate(their_hand);
        engine.state.active_player = 1;
        engine.enqueue_step_triggers("upkeep");
        assert_eq!(
            !engine.state.stack.is_empty(),
            triggers,
            "hands of {own_hand} and {their_hand}"
        );
    }
}

fn unresolved(engine: &GameEngine) -> usize {
    engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == "conditionUnresolved")
        .count()
}

#[test]
fn an_amount_without_a_value_is_reported_and_the_game_goes_on() {
    let missing = json!({
        "kind": "compare",
        "left": { "kind": "decisionResult", "decisionId": "never-asked" },
        "operator": ">=",
        "right": { "kind": "integer", "value": 1 },
    });
    let mut engine = test_engine(2);
    put_permanent(
        &mut engine,
        0,
        "probe",
        "Enchantment",
        vec![json!({
            "kind": "triggeredAbility",
            "source": { "kind": "self" },
            "event": {
                "kind": "stepBegan",
                "step": "upkeep",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            },
            "condition": missing,
            "effects": [{
                "kind": "drawCards",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "count": { "kind": "integer", "value": 1 },
            }],
        })],
    );
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine.enqueue_step_triggers("upkeep");
    engine.enqueue_step_triggers("upkeep");
    assert!(engine.state.stack.is_empty());
    assert_eq!(unresolved(&engine), 1, "once a turn");
    engine.check_quantity_failure().expect("no failure");
}

#[test]
fn an_unresolved_amount_counts_only_when_it_decides_the_condition() {
    let engine = test_engine(2);
    let compare = |left: Value| {
        json!({
            "kind": "compare",
            "left": left,
            "operator": ">=",
            "right": { "kind": "integer", "value": 1 },
        })
    };
    let missing = compare(json!({ "kind": "decisionResult", "decisionId": "never-asked" }));
    let met = compare(json!({ "kind": "integer", "value": 2 }));
    let unmet = compare(json!({ "kind": "integer", "value": 0 }));
    let object = stack_for(
        test_instance("probe", test_definition("probe", "Enchantment"), "player-0"),
        "triggeredAbility",
    );
    for (kind, other, reported) in [
        ("and", &met, true),
        ("and", &unmet, false),
        ("or", &met, false),
        ("or", &unmet, true),
    ] {
        let condition = json!({ "kind": kind, "operands": [missing.clone(), other] });
        let found = engine.unresolved_condition_amount(
            &condition,
            &object,
            &BTreeMap::new(),
            &BTreeMap::new(),
        );
        assert_eq!(found.is_some(), reported, "{condition}");
    }
}
