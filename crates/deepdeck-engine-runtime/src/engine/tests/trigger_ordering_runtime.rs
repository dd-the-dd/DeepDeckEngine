//! CR 603.3b: simultaneous triggered abilities go on the stack in APNAP
//! order, each player choosing the order of their own.
use super::*;

/// Answers every trigger-order decision with the option labelled `first`,
/// records the decisions it saw, and refuses any other decision.
struct TriggerOrderProvider {
    first: &'static str,
    seen: Vec<EngineDecisionRequest>,
}

impl DecisionProvider for TriggerOrderProvider {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.seen.push(request.clone());
        request
            .options
            .iter()
            .position(|option| option.label.contains(self.first))
            .ok_or_else(|| EngineError::new("unexpected decision"))
    }
}

fn trigger(id: &str, controller: &str, effect: &str) -> StackObject {
    let mut card = test_definition(&format!("{id}-source"), "Creature - Bear");
    card.name = format!("{id} source");
    StackObject {
        id: id.to_string(),
        controller: controller.to_string(),
        card: test_instance(&format!("{id}-source"), card, controller),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(json!({"kind":"triggeredAbility","source":{"kind":"self"},
            "effects":[{"kind": effect}]})),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn stack_ids(engine: &GameEngine) -> Vec<&str> {
    engine
        .state
        .stack
        .iter()
        .map(|object| object.id.as_str())
        .collect()
}

#[test]
fn a_player_chooses_which_of_its_simultaneous_triggers_resolves_first() {
    let mut engine = test_engine(2);
    // Collected order: the draw went on the stack last, so it resolves first.
    engine.state.stack = vec![
        trigger("sacrifice", "player-0", "sacrificePermanent"),
        trigger("draw", "player-0", "drawCards"),
    ];
    let mut provider = TriggerOrderProvider {
        first: "sacrificePermanent",
        seen: Vec::new(),
    };
    engine.order_simultaneous_triggers(&mut provider).unwrap();
    assert_eq!(stack_ids(&engine), ["draw", "sacrifice"]);
    let [decision] = provider.seen.as_slice() else {
        panic!("one order decision for two triggers: {:?}", provider.seen);
    };
    assert_eq!(decision.player_id, "player-0");
    assert_eq!(
        decision.options[0].label, "Resolve first: draw source: drawCards",
        "the collected order is the first option"
    );

    // A settled order is not asked again.
    engine.order_simultaneous_triggers(&mut provider).unwrap();
    assert_eq!(provider.seen.len(), 1);
    assert_eq!(stack_ids(&engine), ["draw", "sacrifice"]);
}

#[test]
fn simultaneous_triggers_of_two_players_stack_in_apnap_order() {
    let mut engine = test_engine(2);
    engine.state.active_player = 0;
    // Collected with the active player's trigger on top.
    engine.state.stack = vec![
        trigger("opponent", "player-1", "gainLife"),
        trigger("active", "player-0", "drawCards"),
    ];
    let mut provider = TriggerOrderProvider {
        first: "no decision expected",
        seen: Vec::new(),
    };
    engine.order_simultaneous_triggers(&mut provider).unwrap();
    assert!(
        provider.seen.is_empty(),
        "one trigger each: nothing to order"
    );
    assert_eq!(
        stack_ids(&engine),
        ["active", "opponent"],
        "the active player's trigger goes on the stack first and resolves last"
    );
}

#[test]
fn an_ordered_stack_below_new_triggers_keeps_its_place() {
    let mut engine = test_engine(2);
    let mut settled = trigger("settled", "player-0", "gainLife");
    settled
        .decisions
        .insert("triggerOrderSettled".to_string(), Value::Bool(true));
    engine.state.stack = vec![settled, trigger("new", "player-0", "drawCards")];
    let mut provider = TriggerOrderProvider {
        first: "no decision expected",
        seen: Vec::new(),
    };
    engine.order_simultaneous_triggers(&mut provider).unwrap();
    assert!(
        provider.seen.is_empty(),
        "one new trigger: nothing to order"
    );
    assert_eq!(stack_ids(&engine), ["settled", "new"]);
}

#[test]
fn the_chosen_trigger_is_the_first_to_resolve() {
    let mut engine = test_engine(2);
    engine.state.players[0].library = (0..3)
        .map(|index| {
            test_instance(
                &format!("library-{index}"),
                test_definition("library-card", "Sorcery"),
                "player-0",
            )
        })
        .collect();
    let mut draw = trigger("draw", "player-0", "drawCards");
    draw.ability_rule = Some(json!({"kind":"triggeredAbility","source":{"kind":"self"},
        "effects":[{"kind":"drawCards","count":{"kind":"integer","value":1},
            "player":{"kind":"controllerOf","object":{"kind":"self"}}}]}));
    let mut life = trigger("life", "player-0", "gainLife");
    life.ability_rule = Some(json!({"kind":"triggeredAbility","source":{"kind":"self"},
        "effects":[{"kind":"gainLife","amount":{"kind":"integer","value":3},
            "player":{"kind":"controllerOf","object":{"kind":"self"}}}]}));
    // Collected with the draw on top.
    engine.state.stack = vec![life, draw];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let hand = engine.state.players[0].hand.len();
    let life = engine.state.players[0].life;
    let mut provider = TriggerOrderProvider {
        first: "gainLife",
        seen: Vec::new(),
    };
    engine.resolve_top_stack(&mut provider).unwrap();
    assert_eq!(provider.seen.len(), 1, "the order is chosen once");
    assert_eq!(
        engine.state.players[0].life,
        life + 3,
        "the life gain resolved"
    );
    assert_eq!(engine.state.players[0].hand.len(), hand, "the draw waits");
    assert_eq!(stack_ids(&engine), ["draw"]);
}
