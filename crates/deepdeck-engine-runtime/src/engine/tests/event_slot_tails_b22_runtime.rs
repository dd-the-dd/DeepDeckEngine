//! Runtime proofs of the batch 22 event-slot tails: the owner of a step
//! event named by a complement (`each other player's`, CR 102.2) or by a
//! designation (`the monarch's`, CR 724.1), a spell paragraph opening with a
//! delayed step timing (CR 603.7a), and a batch of damage sources (`one or
//! more creatures you control deal damage`, CR 603.2c). Each rule is parsed
//! from Oracle text and certified executable, then run; each test also runs
//! the near miss that must not trigger.
use super::*;

fn parsed_rules(type_line: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: "Event Slot Probe".to_string(),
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

fn permanent(id: &str, type_line: &str, rules: Vec<Value>, owner: &str) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.rules = rules;
    let mut instance = test_instance(id, definition, owner);
    instance.attached_to = None;
    instance
}

fn resolve_stack(engine: &mut GameEngine) {
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    while !engine.state.stack.is_empty() {
        engine
            .resolve_top_stack(&mut EmeritusDecisionProvider)
            .expect("the triggered ability resolves");
    }
}

fn begin_step(engine: &mut GameEngine, active_player: usize, step: &str) {
    engine.state.active_player = active_player;
    engine.enqueue_step_triggers(step);
}

fn triggered_players(engine: &GameEngine) -> Vec<String> {
    engine
        .state
        .stack
        .iter()
        .map(|object| {
            object.decisions["triggeringPlayerId"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

#[test]
fn the_monarchs_end_step_triggers_only_in_the_monarchs_turn() {
    // Archivist of Gondor's second ability.
    let rules = parsed_rules(
        "Creature \u{2014} Human Advisor",
        "At the beginning of the monarch's end step, that player draws a card.",
    );
    assert_eq!(rules[0]["event"]["player"]["kind"], "filterPlayers");
    let mut engine = test_engine(3);
    engine.state.players[0]
        .battlefield
        .push(permanent("archivist", "Creature", rules, "player-0"));
    // Near miss: nobody is the monarch.
    begin_step(&mut engine, 1, "endStep");
    assert!(engine.state.stack.is_empty(), "no monarch");
    engine.become_monarch("player-1");
    engine.state.stack.clear();
    // Near miss: the monarch exists, but another player's end step began.
    begin_step(&mut engine, 2, "endStep");
    assert!(engine.state.stack.is_empty(), "not the monarch's turn");
    // The monarch is an opponent of the controller: the trigger observes
    // that opponent's end step and binds that player.
    begin_step(&mut engine, 1, "endStep");
    assert_eq!(triggered_players(&engine), vec!["player-1".to_string()]);
    engine.state.stack.clear();
    // Another step of the monarch's turn is no end step.
    begin_step(&mut engine, 1, "upkeep");
    assert!(engine.state.stack.is_empty(), "the monarch's upkeep");
}

#[test]
fn each_other_players_draw_step_excludes_the_controller() {
    // Well of Ideas' second ability.
    let rules = parsed_rules(
        "Enchantment",
        "At the beginning of each other player's draw step, that player draws a card.",
    );
    assert_eq!(rules[0]["event"]["player"]["kind"], "playersExcept");
    let mut engine = test_engine(3);
    engine.state.players[0]
        .battlefield
        .push(permanent("well", "Enchantment", rules, "player-0"));
    begin_step(&mut engine, 0, "draw");
    assert!(
        engine.state.stack.is_empty(),
        "the controller's own draw step"
    );
    begin_step(&mut engine, 2, "draw");
    assert_eq!(triggered_players(&engine), vec!["player-2".to_string()]);
    engine.state.stack.clear();
    begin_step(&mut engine, 1, "upkeep");
    assert!(engine.state.stack.is_empty(), "another step");
}

#[test]
fn a_spell_paragraph_with_a_delayed_step_creates_the_delayed_trigger() {
    // Glorious End's and the pacts' shape: the second paragraph is one more
    // instruction of the spell, not a printed trigger of an instant.
    let rules = parsed_rules(
        "Instant",
        "Draw a card.\nAt the beginning of your next upkeep, you lose the game.",
    );
    assert_eq!(rules.len(), 1, "one spell ability: {rules:#?}");
    let rule = rules[0].clone();
    let mut engine = test_engine(3);
    engine.state.players[0].library.push(test_instance(
        "library-card",
        test_definition("library-card", "Instant"),
        "player-0",
    ));
    let stack = StackObject {
        id: "stack:pact".to_string(),
        controller: "player-0".to_string(),
        card: test_instance("pact", test_definition("pact", "Instant"), "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the spell resolves");
    assert!(!engine.state.players[0].has_lost, "nothing happens at once");
    // Near miss: an opponent's upkeep is not the controller's.
    begin_step(&mut engine, 1, "upkeep");
    resolve_stack(&mut engine);
    assert!(!engine.state.players[0].has_lost, "an opponent's upkeep");
    begin_step(&mut engine, 0, "upkeep");
    resolve_stack(&mut engine);
    assert!(
        engine.state.players[0].has_lost,
        "the controller's next upkeep"
    );
}

fn damage(engine: &mut GameEngine, target: TargetRef, amount: i32, source: &str) {
    engine
        .deal_damage_amount_with_kind_and_origin(
            target,
            amount,
            source,
            false,
            QuantityOrigin::Effect,
            None,
        )
        .expect("damage resolves");
}

fn player_target(id: &str) -> TargetRef {
    TargetRef::Player {
        player_id: id.to_string(),
    }
}

#[test]
fn one_or_more_creatures_you_control_trigger_once_per_event_and_recipient() {
    // Francisco, Fowl Marauder's trigger shape with a numeric effect.
    let rules = parsed_rules(
        "Creature \u{2014} Bird Pirate",
        "Whenever one or more creatures you control deal damage to a player, you gain that much life.",
    );
    assert_eq!(rules[0]["event"]["aggregation"], "sourceBatch");
    let setup = |rules: Vec<Value>| {
        let mut engine = test_engine(3);
        engine.state.players[0].battlefield = vec![
            permanent(
                "observer",
                "Creature \u{2014} Bird Pirate",
                rules,
                "player-0",
            ),
            permanent("bear-a", "Creature \u{2014} Bear", Vec::new(), "player-0"),
            permanent("bear-b", "Creature \u{2014} Bear", Vec::new(), "player-0"),
        ];
        engine.state.players[1].battlefield = vec![permanent(
            "their-bear",
            "Creature \u{2014} Bear",
            Vec::new(),
            "player-1",
        )];
        engine
    };
    // Two sources, one recipient, one event: one trigger with the total.
    let mut engine = setup(rules.clone());
    let scope = engine.begin_event_batch();
    damage(&mut engine, player_target("player-1"), 2, "bear-a");
    damage(&mut engine, player_target("player-1"), 3, "bear-b");
    engine.end_event_batch(scope);
    assert_eq!(engine.state.stack.len(), 1);
    assert_eq!(engine.state.stack[0].decisions["damageAmount"], 5);
    resolve_stack(&mut engine);
    assert_eq!(engine.state.players[0].life, 25);
    // Two recipients of one event: one trigger per damaged player.
    let mut engine = setup(rules.clone());
    let scope = engine.begin_event_batch();
    damage(&mut engine, player_target("player-1"), 2, "bear-a");
    damage(&mut engine, player_target("player-2"), 1, "bear-b");
    engine.end_event_batch(scope);
    assert_eq!(engine.state.stack.len(), 2);
    // Separate events trigger separately.
    let mut engine = setup(rules.clone());
    damage(&mut engine, player_target("player-1"), 2, "bear-a");
    damage(&mut engine, player_target("player-1"), 2, "bear-b");
    assert_eq!(engine.state.stack.len(), 2);
    // Near misses: an opponent's creature, and damage to a creature.
    let mut engine = setup(rules);
    damage(&mut engine, player_target("player-0"), 2, "their-bear");
    damage(
        &mut engine,
        TargetRef::Permanent {
            instance_id: "their-bear".to_string(),
        },
        2,
        "bear-a",
    );
    assert!(engine.state.stack.is_empty());
}

#[test]
fn one_or_more_creatures_dealing_combat_damage_to_one_or_more_players_trigger_once() {
    // Contaminant Grafter's and The Destined Thief's trigger shape: one
    // batch of sources and one batch of damaged players (CR 603.2c).
    let rules = parsed_rules(
        "Creature \u{2014} Phyrexian Druid",
        "Whenever one or more creatures you control deal combat damage to one or more players, you gain 1 life.",
    );
    assert_eq!(rules[0]["event"]["aggregation"], "sourceBatch");
    assert_eq!(rules[0]["event"]["recipientBatch"], true);
    let setup = |rules: Vec<Value>| {
        let mut engine = test_engine(3);
        engine.state.players[0].battlefield = vec![
            permanent("observer", "Creature \u{2014} Druid", rules, "player-0"),
            permanent("bear-a", "Creature \u{2014} Bear", Vec::new(), "player-0"),
            permanent("bear-b", "Creature \u{2014} Bear", Vec::new(), "player-0"),
        ];
        engine
    };
    let combat_damage = |engine: &mut GameEngine, target: &str, amount: i32, source: &str| {
        engine
            .deal_damage_amount_with_kind_and_origin(
                player_target(target),
                amount,
                source,
                true,
                QuantityOrigin::Effect,
                None,
            )
            .expect("damage resolves");
    };
    // Two sources and two damaged players in one event: one trigger.
    let mut engine = setup(rules.clone());
    let scope = engine.begin_event_batch();
    combat_damage(&mut engine, "player-1", 2, "bear-a");
    combat_damage(&mut engine, "player-2", 3, "bear-b");
    engine.end_event_batch(scope);
    assert_eq!(engine.state.stack.len(), 1);
    resolve_stack(&mut engine);
    assert_eq!(engine.state.players[0].life, 21);
    // Near miss: noncombat damage does not trigger.
    let mut engine = setup(rules);
    damage(&mut engine, player_target("player-1"), 2, "bear-a");
    assert!(engine.state.stack.is_empty());
}

#[test]
fn a_created_source_batch_damage_trigger_triggers_once_per_event_this_turn() {
    // Forth Eorlingas!'s created trigger (CR 603.7c): it lasts the turn and
    // triggers once for each simultaneous event, whatever its size.
    let rules = parsed_rules(
        "Sorcery",
        "Whenever one or more creatures you control deal combat damage to one or more players this turn, you gain 1 life.",
    );
    let rule = rules[0].clone();
    let mut engine = test_engine(3);
    engine.state.players[0].battlefield = vec![
        permanent("bear-a", "Creature \u{2014} Bear", Vec::new(), "player-0"),
        permanent("bear-b", "Creature \u{2014} Bear", Vec::new(), "player-0"),
    ];
    let stack = StackObject {
        id: "stack:forth".to_string(),
        controller: "player-0".to_string(),
        card: test_instance("forth", test_definition("forth", "Sorcery"), "player-0"),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the spell resolves");
    let combat_damage = |engine: &mut GameEngine, target: &str, source: &str| {
        engine
            .deal_damage_amount_with_kind_and_origin(
                player_target(target),
                2,
                source,
                true,
                QuantityOrigin::Effect,
                None,
            )
            .expect("damage resolves");
    };
    let scope = engine.begin_event_batch();
    combat_damage(&mut engine, "player-1", "bear-a");
    combat_damage(&mut engine, "player-2", "bear-b");
    engine.end_event_batch(scope);
    assert_eq!(engine.state.stack.len(), 1, "one trigger for the event");
    resolve_stack(&mut engine);
    assert_eq!(engine.state.players[0].life, 21);
    // The trigger stays for the turn: a later event triggers it again.
    let scope = engine.begin_event_batch();
    combat_damage(&mut engine, "player-1", "bear-a");
    engine.end_event_batch(scope);
    assert_eq!(engine.state.stack.len(), 1, "a later event triggers again");
}
