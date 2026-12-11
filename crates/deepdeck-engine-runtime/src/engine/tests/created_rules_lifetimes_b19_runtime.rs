//! Effect-created rules of batch 19: the intervening `if` of a delayed step
//! trigger (CR 603.4) is checked when the trigger would trigger and again as
//! it resolves, over the objects the trigger captured (CR 603.7c); preposed
//! `This turn,` lifetimes and mana-retention amendments compile to the
//! executable forms the runtime already runs.
use super::*;

fn controller() -> Value {
    json!({ "kind": "controllerOf", "object": { "kind": "self" } })
}

fn creature(id: &str, owner: &str) -> CardInstance {
    test_instance(id, test_definition(id, "Creature"), owner)
}

fn ability_stack(rule_effects: Value, target: &str) -> StackObject {
    StackObject {
        id: "stack:intervening-if".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "intervening-if-source",
            test_definition("intervening-if-source", "Sorcery"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: Some(json!({
            "kind": "spellAbility",
            "source": { "kind": "self" },
            "effects": rule_effects,
        })),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "targetCreature".to_string(),
            TargetRef::Permanent {
                instance_id: target.to_string(),
            },
        )]),
    }
}

/// `At the beginning of the next end step, if that creature is on the
/// battlefield, you gain 3 life.` as the lowering writes it: the condition
/// moved from a conditional instruction onto the trigger and reads the
/// same captured target as the actions would.
fn guarded_gain_life() -> Value {
    json!([{
        "kind": "installDelayedStepTrigger",
        "step": "endStep",
        "controller": controller(),
        "condition": {
            "kind": "objectOnBattlefield",
            "object": { "kind": "boundValue", "id": "delayedCapture1_0" },
        },
        "effects": [{
            "kind": "gainLife",
            "player": { "kind": "abilityController" },
            "amount": 3,
        }],
        "captureReferences": [{
            "binding": "delayedCapture1_0",
            "reference": { "kind": "chosenTarget", "id": "targetCreature" },
        }],
    }])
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

fn installed_engine() -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.players[0]
        .battlefield
        .push(creature("guarded-creature", "player-0"));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let effects = guarded_gain_life();
    assert!(rule_is_executable(&json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "effects": effects,
    })));
    let stack = ability_stack(effects.clone(), "guarded-creature");
    execute_effects_at_resolution_start(
        &mut engine,
        &effects,
        &stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut RandomAi::seeded(7),
    )
    .expect("the creating effect resolves");
    // The condition is not checked when the creating effect resolves.
    assert!(engine.state.stack.is_empty());
    engine
}

fn remove_guarded_creature(engine: &mut GameEngine) {
    let (player, index) = engine
        .permanent_position("guarded-creature")
        .expect("the creature is on the battlefield");
    let card = engine.state.players[player].battlefield.remove(index);
    engine.state.players[player].graveyard.push(card);
}

fn waiting_delayed_triggers(engine: &GameEngine) -> usize {
    engine
        .state
        .rule_modifiers
        .iter()
        .filter(|modifier| value_kind(modifier) == Some("delayedStepTrigger"))
        .count()
}

#[test]
fn a_true_intervening_if_lets_the_delayed_trigger_resolve() {
    let mut engine = installed_engine();
    let before = life_of(&engine, "player-0");
    assert_eq!(engine.fire_delayed_step_triggers("endStep"), 1);
    assert_eq!(
        engine.state.stack.len(),
        1,
        "the condition holds: it triggers"
    );
    engine
        .resolve_top_stack(&mut RandomAi::seeded(7))
        .expect("the delayed trigger resolves");
    assert_eq!(life_of(&engine, "player-0"), before + 3);
    assert_eq!(
        waiting_delayed_triggers(&engine),
        0,
        "a step trigger fires once"
    );
}

#[test]
fn a_false_intervening_if_suppresses_the_trigger_and_consumes_it() {
    let mut engine = installed_engine();
    remove_guarded_creature(&mut engine);
    assert_eq!(engine.fire_delayed_step_triggers("endStep"), 1);
    assert!(
        engine.state.stack.is_empty(),
        "the captured creature left: the trigger does not trigger (CR 603.4)"
    );
    assert_eq!(
        waiting_delayed_triggers(&engine),
        0,
        "the delayed trigger is consumed by its step even when suppressed"
    );
}

#[test]
fn the_intervening_if_is_rechecked_as_the_trigger_resolves() {
    let mut engine = installed_engine();
    let before = life_of(&engine, "player-0");
    assert_eq!(engine.fire_delayed_step_triggers("endStep"), 1);
    assert_eq!(engine.state.stack.len(), 1);
    // The creature leaves while the trigger waits on the stack.
    remove_guarded_creature(&mut engine);
    engine
        .resolve_top_stack(&mut RandomAi::seeded(7))
        .expect("the delayed trigger resolves and does nothing");
    assert_eq!(life_of(&engine, "player-0"), before);
}

#[test]
fn parsed_batch19_created_rules_are_executable() {
    for (name, type_line, text) in [
        (
            "Harsh Justice",
            "Instant",
            "This turn, whenever an attacking creature deals combat damage to you, it deals that much damage to its controller.",
        ),
        (
            "Probe Guarded Steal",
            "Sorcery",
            "Gain control of target creature until end of turn. Untap that creature. It gains haste until end of turn. At the beginning of the next end step, if it's on the battlefield, sacrifice it.",
        ),
        (
            "Probe Guarded Return",
            "Sorcery",
            "Exile target creature you control. At the beginning of the next end step, if you control three or more creatures, return that card to the battlefield under its owner's control.",
        ),
        (
            "Probe Compound Retention",
            "Sorcery",
            "Add {R}{R}{R} and draw a card. Until end of turn, you don't lose this mana as steps and phases end.",
        ),
    ] {
        let parsed = parse_oracle_card(OracleCardParseRequest {
            card_name: name.to_string(),
            type_line: type_line.to_string(),
            mana_cost: Some("{2}".to_string()),
            oracle_text: Some(text.to_string()),
            layout: Some("normal".to_string()),
            faces: Vec::new(),
        });
        assert_eq!(
            parsed.status, "canonical",
            "{name}: {:#?}",
            parsed.abilities
        );
        for ability in &parsed.abilities {
            let rule = ability.rule.as_ref().expect("a canonical rule");
            assert!(rule_is_executable(rule), "{name}: {rule:#}");
        }
    }
}
