//! Runtime proofs of the batch 21 review follow-ups: a delayed step trigger
//! that reads the tokens an optional action created runs harmlessly when
//! the action was declined (CR 603.7c, 608.2d), and the damage one
//! `forEachObject` instruction deals is one simultaneous event, observed
//! once by `whenever you're dealt damage` and once per source by `whenever
//! a source deals damage to you` (CR 120.3, 603.2c). Each rule is parsed
//! from Oracle text and certified executable.
use super::*;

fn parsed_rules(type_line: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: "Review Probe".to_string(),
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
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect()
}

/// Declines every resolution choice (the first option is the decline).
struct DeclineEverything;

impl DecisionProvider for DeclineEverything {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        (!request.options.is_empty())
            .then_some(0)
            .ok_or_else(|| EngineError::new("review follow-up decision has no option"))
    }
}

const SEANCE: &str = "At the beginning of each upkeep, you may exile target creature card from your graveyard. If you do, create a token that's a copy of that card, except it's a Spirit in addition to its other types. Exile it at the beginning of the next end step.";

/// Seance's upkeep trigger resolved with `provider`; returns the engine,
/// the id of an unrelated token that must survive the end step, and the
/// tokens the trigger created.
fn resolve_seance<P: DecisionProvider>(provider: &mut P) -> (GameEngine, String, Vec<String>) {
    let rule = parsed_rules("Enchantment", SEANCE).remove(0);
    let mut engine = test_engine(2);
    let mut definition = test_definition("seance", "Enchantment");
    definition.rules = vec![rule.clone()];
    let seance = test_instance("seance", definition, "player-0");
    engine.state.players[0].battlefield.push(seance.clone());
    let mut bystander = test_instance(
        "bystander-token",
        test_definition("bystander-token", "Creature \u{2014} Spirit"),
        "player-0",
    );
    bystander.definition.is_token = true;
    engine.state.players[0].battlefield.push(bystander);
    engine.state.players[0].graveyard.push(test_instance(
        "bear",
        test_definition("bear", "Creature \u{2014} Bear"),
        "player-0",
    ));
    let stack_object = StackObject {
        id: "stack:seance".to_string(),
        controller: "player-0".to_string(),
        card: seance,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "targetCard".to_string(),
            TargetRef::Card {
                instance_id: "bear".to_string(),
            },
        )]),
    };
    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &stack_object,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        provider,
    )
    .expect("Seance's trigger resolves");
    let created = engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == "tokenCreated")
        .filter_map(|event| event.card_instance_id.clone())
        .collect::<Vec<_>>();
    (engine, "bystander-token".to_string(), created)
}

fn run_end_step(engine: &mut GameEngine) {
    engine.enqueue_step_triggers("endStep");
    while !engine.state.stack.is_empty() {
        engine
            .resolve_top_stack(&mut EmeritusDecisionProvider)
            .expect("the delayed end-step trigger resolves");
    }
}

#[test]
fn a_declined_optional_action_leaves_the_delayed_token_reader_without_objects() {
    let (mut engine, bystander, created) = resolve_seance(&mut DeclineEverything);
    assert!(created.is_empty(), "no token without the exile");
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == "bear"),
        "the declined exile leaves the card in the graveyard"
    );
    let delayed = engine
        .state
        .rule_modifiers
        .iter()
        .find(|modifier| value_kind(modifier) == Some("delayedStepTrigger"))
        .expect("the end-step reader is installed with an empty capture");
    assert!(
        delayed["capturedBindings"]["createdTokens"]
            .as_array()
            .is_none_or(Vec::is_empty),
        "{delayed:#}"
    );
    run_end_step(&mut engine);
    assert!(
        engine.permanent_position(&bystander).is_some(),
        "an unbound reader exiles nothing"
    );
}

#[test]
fn a_performed_optional_action_lets_the_delayed_reader_exile_its_token() {
    let (mut engine, bystander, created) = resolve_seance(&mut EmeritusDecisionProvider);
    assert_eq!(created.len(), 1, "one Spirit copy");
    assert!(engine.permanent_position(&created[0]).is_some());
    run_end_step(&mut engine);
    assert!(engine.permanent_position(&created[0]).is_none());
    assert!(engine.permanent_position(&bystander).is_some());
}

/// Resolves the instant `oracle` with a `whenever you're dealt damage`
/// and a per-source observer of player 0, three creatures of player 0 and
/// one of player 1.
fn resolve_damage_spell(oracle: &str) -> GameEngine {
    let spell = parsed_rules("Instant", oracle).remove(0);
    let dealt = parsed_rules(
        "Enchantment",
        "Whenever you're dealt damage, you gain 1 life.",
    );
    let per_source = parsed_rules(
        "Enchantment",
        "Whenever a source deals damage to you, you gain 1 life.",
    );
    let mut engine = test_engine(2);
    for (id, rules) in [("dealt-observer", dealt), ("source-observer", per_source)] {
        let mut definition = test_definition(id, "Enchantment");
        definition.rules = rules;
        engine.state.players[0]
            .battlefield
            .push(test_instance(id, definition, "player-0"));
    }
    for (id, owner) in [
        ("bear-a", 0),
        ("bear-b", 0),
        ("bear-c", 0),
        ("their-bear", 1),
    ] {
        engine.state.players[owner].battlefield.push(test_instance(
            id,
            test_definition(id, "Creature \u{2014} Bear"),
            &format!("player-{owner}"),
        ));
    }
    let stack_object = StackObject {
        id: "stack:spell".to_string(),
        controller: "player-0".to_string(),
        card: test_instance("spell", test_definition("spell", "Instant"), "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    execute_effects_at_resolution_start(
        &mut engine,
        &spell["effects"],
        &stack_object,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the spell resolves");
    engine
}

/// The damage amounts of the triggers `source` put on the stack.
fn trigger_amounts(engine: &GameEngine, source: &str) -> Vec<i64> {
    engine
        .state
        .stack
        .iter()
        .filter(|object| object.card.instance_id == source)
        .map(|object| object.decisions["damageAmount"].as_i64().unwrap_or(-1))
        .collect()
}

/// Rakdos Charm's `Each creature deals 1 damage to its controller.`: one
/// instruction, so one damage event however many creatures deal damage.
#[test]
fn simultaneous_damage_from_each_creature_is_one_event_for_the_player() {
    let engine = resolve_damage_spell("Each creature deals 1 damage to its controller.");
    assert_eq!(engine.state.players[0].life, 17);
    assert_eq!(engine.state.players[1].life, 19);
    assert_eq!(
        trigger_amounts(&engine, "dealt-observer"),
        vec![3],
        "one simultaneous event of the total"
    );
    assert_eq!(
        trigger_amounts(&engine, "source-observer"),
        vec![1, 1, 1],
        "one trigger per source"
    );
}

/// Near miss: two instructions are two damage events, each observed once.
#[test]
fn separate_damage_instructions_are_separate_events_for_the_player() {
    let engine = resolve_damage_spell(
        "Each creature deals 1 damage to its controller. Then each creature deals 1 damage to its controller.",
    );
    assert_eq!(engine.state.players[0].life, 14);
    assert_eq!(trigger_amounts(&engine, "dealt-observer"), vec![3, 3]);
    assert_eq!(trigger_amounts(&engine, "source-observer").len(), 6);
}

/// Accepts every resolution choice (the last option performs it).
struct AcceptEverything;

impl DecisionProvider for AcceptEverything {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        request
            .options
            .len()
            .checked_sub(1)
            .ok_or_else(|| EngineError::new("review follow-up decision has no option"))
    }
}

const ETHER_WELL: &str = "Put target creature on top of its owner's library. If that creature is red, you may put it on the bottom of its owner's library instead.";

/// Resolves Ether Well on player 1's creature costing `mana_cost`; returns
/// the creature's index in its owner's library.
fn resolve_ether_well<P: DecisionProvider>(mana_cost: &str, provider: &mut P) -> usize {
    let spell = parsed_rules("Instant", ETHER_WELL).remove(0);
    let mut engine = test_engine(2);
    let mut creature = test_definition("their-creature", "Creature \u{2014} Goblin");
    creature.mana_cost = mana_cost.to_string();
    engine.state.players[1]
        .battlefield
        .push(test_instance("their-creature", creature, "player-1"));
    let stack_object = StackObject {
        id: "stack:ether-well".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "ether-well",
            test_definition("ether-well", "Instant"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "targetPermanent".to_string(),
            TargetRef::Permanent {
                instance_id: "their-creature".to_string(),
            },
        )]),
    };
    execute_effects_at_resolution_start(
        &mut engine,
        &spell["effects"],
        &stack_object,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        provider,
    )
    .expect("Ether Well resolves");
    assert!(engine.permanent_position("their-creature").is_none());
    engine.state.players[1]
        .library
        .iter()
        .position(|card| card.instance_id == "their-creature")
        .expect("the creature is in its owner's library")
}

/// `If COND, you may X instead.`: declining X performs the replaced
/// instruction (CR 608.2c); a creature that fails COND takes the same path.
#[test]
fn a_declined_optional_instead_performs_the_replaced_instruction() {
    let top = resolve_ether_well("{G}", &mut AcceptEverything);
    let declined = resolve_ether_well("{R}", &mut DeclineEverything);
    let accepted = resolve_ether_well("{R}", &mut AcceptEverything);
    assert_eq!(declined, top, "declining puts the red creature on top");
    assert_ne!(accepted, top, "accepting puts it on the bottom instead");
}

/// Zenith Chronicler: `each other player` is every player but the one who
/// cast the spell, not every player but the ability's controller.
#[test]
fn each_other_player_excludes_the_triggering_player() {
    let rule = parsed_rules(
        "Creature \u{2014} Human Wizard",
        "Whenever a player casts their first multicolored spell each turn, each other player draws a card.",
    )
    .remove(0);
    let mut engine = test_engine(3);
    let mut definition = test_definition("chronicler", "Creature \u{2014} Human Wizard");
    definition.rules = vec![rule.clone()];
    let chronicler = test_instance("chronicler", definition, "player-0");
    engine.state.players[0].battlefield.push(chronicler.clone());
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let hands = |engine: &GameEngine| {
        engine
            .state
            .players
            .iter()
            .map(|player| player.hand.len())
            .collect::<Vec<_>>()
    };
    let before = hands(&engine);
    engine.put_triggered_ability_on_stack_with_decisions(
        &chronicler,
        rule,
        BTreeMap::from([(
            "triggeringPlayerId".to_string(),
            Value::String("player-1".to_string()),
        )]),
    );
    while !engine.state.stack.is_empty() {
        engine
            .resolve_top_stack(&mut EmeritusDecisionProvider)
            .expect("the trigger resolves");
    }
    let after = hands(&engine);
    assert_eq!(after[0], before[0] + 1, "the controller draws");
    assert_eq!(after[1], before[1], "the caster does not draw");
    assert_eq!(after[2], before[2] + 1, "the other opponent draws");
}

/// A colored reduction restating the payer-chosen number of an additional
/// cost is an executable casting declaration (CR 118.7b-c, 601.2f).
#[test]
fn a_colored_reduction_scaled_by_the_chosen_payment_is_executable() {
    let rule = parsed_rules(
        "Instant",
        "As an additional cost to cast this spell, you may exile any number of black cards from your hand. This spell costs {B} less to cast for each card exiled this way.\nDraw two cards.",
    )
    .remove(0);
    assert_eq!(
        rule["declaration"]["costReductions"][0]["coloredMana"]["times"],
        json!({"kind": "decisionResult", "decisionId": "costChosenAmount"})
    );
}
