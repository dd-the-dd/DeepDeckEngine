//! Real Oracle text -> primitive IR -> engine behavior for derived player
//! performers and shuffle-into operands (batch 24): a player named through
//! an object relation (`NAME's owner`, `her controller`) performs the
//! ordinary action as its own instruction (CR 608.2c, 109.5), declared
//! permanents shuffled into their owners' libraries (CR 701.24b, 400.3), and
//! a mixed permanent collection shuffled into each owner's library, each
//! library shuffled once.
use super::*;

fn parsed_rules(name: &str, type_line: &str, oracle: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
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
    assert_eq!(parsed.status, "canonical", "{oracle}");
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{rule:#}"))
        .collect()
}

fn effect_rule(rules: &[Value]) -> Value {
    rules
        .iter()
        .find(|rule| {
            rule["effects"]
                .as_array()
                .is_some_and(|effects| !effects.is_empty())
        })
        .cloned()
        .expect("a rule with effects")
}

fn target_ids(rule: &Value) -> Vec<String> {
    rule["declaration"]["decisions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|decision| value_kind(decision) == Some("chooseTargets"))
        .filter_map(|decision| decision["id"].as_str().map(str::to_string))
        .collect()
}

fn stack_object(card: CardInstance, controller: &str, rule: &Value) -> StackObject {
    StackObject {
        id: "stack:derived-performer-probe".to_string(),
        controller: controller.to_string(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: rule["kind"].as_str().map(str::to_string),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

fn resolve(engine: &mut GameEngine, stack: &StackObject) {
    let effects = stack.ability_rule.as_ref().expect("a rule")["effects"].clone();
    execute_effects_at_resolution_start(
        engine,
        &effects,
        stack,
        &mut BTreeMap::new(),
        &mut stack.decisions.clone(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the compiled program executes");
}

fn zone_has(cards: &[CardInstance], instance_id: &str) -> bool {
    cards.iter().any(|card| card.instance_id == instance_id)
}

fn shuffled_players(engine: &GameEngine, events_before: usize) -> Vec<Option<String>> {
    engine.state.events[events_before..]
        .iter()
        .filter(|event| event.kind == "zoneShuffled")
        .map(|event| event.player_id.clone())
        .collect()
}

/// Rishadan Pawnshop: `Shuffle target nontoken permanent you control into
/// its owner's library.` The declared permanent goes to its owner's
/// library, and only that library is shuffled.
#[test]
fn a_declared_permanent_is_shuffled_into_its_owners_library() {
    let rules = parsed_rules(
        "Rishadan Pawnshop",
        "Artifact",
        "{2}, {T}: Shuffle target nontoken permanent you control into its owner's library.",
    );
    let rule = effect_rule(&rules);
    let [target_id] = target_ids(&rule)
        .try_into()
        .expect("one declared permanent");
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield.push(test_instance(
        "relic",
        test_definition("relic", "Artifact"),
        "player-0",
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let library_before = engine.state.players[0].library.len();
    let source = test_instance(
        "pawnshop",
        test_definition("pawnshop", "Artifact"),
        "player-0",
    );
    let mut stack = stack_object(source, "player-0", &rule);
    stack.targets.insert(
        target_id,
        TargetRef::Permanent {
            instance_id: "relic".to_string(),
        },
    );
    designate_fixture_targets(&engine, &mut stack);
    let events_before = engine.state.events.len();
    resolve(&mut engine, &stack);
    assert!(zone_has(&engine.state.players[0].library, "relic"));
    assert!(!zone_has(&engine.state.players[0].battlefield, "relic"));
    assert_eq!(engine.state.players[0].library.len(), library_before + 1);
    assert_eq!(
        shuffled_players(&engine, events_before),
        vec![Some("player-0".to_string())]
    );
}

/// `shuffle all creatures into their owners' libraries`, as the shared
/// selected-permanent lowering emits it: each creature goes to its own
/// owner's library and each of those libraries is shuffled exactly once.
#[test]
fn a_mixed_permanent_collection_is_shuffled_into_each_owners_library() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        test_instance(
            "bear",
            test_definition("bear", "Creature - Bear"),
            "player-0",
        ),
        test_instance("cat", test_definition("cat", "Creature - Cat"), "player-0"),
    ];
    engine.state.players[1].battlefield = vec![
        test_instance(
            "wolf",
            test_definition("wolf", "Creature - Wolf"),
            "player-1",
        ),
        test_instance("rock", test_definition("rock", "Artifact"), "player-1"),
    ];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let effects = json!([
        {
            "kind": "moveCards",
            "cards": {
                "kind": "eachPermanent",
                "where": {"kind": "cardTypeContains", "value": "Creature"},
            },
            "to": {
                "kind": "library",
                "player": {"kind": "ownerOf", "object": {"kind": "candidate"}},
                "position": "bottom",
            },
            "order": {"kind": "random"},
            "bind": "shuffledPermanents",
        },
        {
            "kind": "shuffleLibrariesHolding",
            "cards": {"kind": "boundObjects", "binding": "shuffledPermanents"},
        },
    ]);
    assert!(effects.as_array().unwrap().iter().all(effect_supported));
    let rule = json!({"kind": "spellAbility", "source": {"kind": "self"}, "effects": effects});
    let source = test_instance(
        "upheaval",
        test_definition("upheaval", "Sorcery"),
        "player-0",
    );
    let stack = stack_object(source, "player-0", &rule);
    let events_before = engine.state.events.len();
    resolve(&mut engine, &stack);
    assert!(zone_has(&engine.state.players[0].library, "bear"));
    assert!(zone_has(&engine.state.players[0].library, "cat"));
    assert!(zone_has(&engine.state.players[1].library, "wolf"));
    assert!(zone_has(&engine.state.players[1].battlefield, "rock"));
    let mut shuffled = shuffled_players(&engine, events_before);
    shuffled.sort();
    assert_eq!(
        shuffled,
        vec![Some("player-0".to_string()), Some("player-1".to_string())]
    );
}

/// `NAME's controller sacrifices a creature.` (a no-code combination of the
/// source-name relation and the performed sacrifice): the source's current
/// controller, not the ability's controller, chooses and sacrifices one of
/// its own creatures. They differ once control of the source changes while
/// the ability is on the stack.
#[test]
fn the_source_names_controller_performs_the_sacrifice() {
    let rules = parsed_rules(
        "Ransom Idol",
        "Artifact",
        "{1}: Ransom Idol's controller sacrifices a creature.",
    );
    let rule = effect_rule(&rules);
    let mut engine = test_engine(2);
    let mut idol = test_instance("idol", test_definition("idol", "Artifact"), "player-1");
    idol.controller = "player-1".to_string();
    engine.state.players[1].battlefield = vec![
        idol.clone(),
        test_instance(
            "wolf",
            test_definition("wolf", "Creature - Wolf"),
            "player-1",
        ),
    ];
    engine.state.players[0].battlefield = vec![test_instance(
        "bear",
        test_definition("bear", "Creature - Bear"),
        "player-0",
    )];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    // The ability's controller (player-0, who activated it before control
    // of the idol changed) is not the idol's controller on resolution: the
    // performer is read from the object then (CR 608.2c, 109.4).
    let stack = stack_object(idol, "player-0", &rule);
    resolve(&mut engine, &stack);
    assert!(zone_has(&engine.state.players[1].graveyard, "wolf"));
    assert!(zone_has(&engine.state.players[0].battlefield, "bear"));
}

/// Gandalf, Wandering Wizard: `Gandalf's owner shuffles him into their
/// library and draws three cards.` The owner performs both actions: the
/// source goes into the owner's library and the owner draws.
#[test]
fn the_source_names_owner_shuffles_it_away_and_draws() {
    let rules = parsed_rules(
        "Gandalf, Wandering Wizard",
        "Legendary Creature - Avatar Wizard",
        "{6}: Gandalf's owner shuffles him into their library and draws three cards.",
    );
    let rule = effect_rule(&rules);
    let mut engine = test_engine(2);
    let gandalf = test_instance(
        "gandalf",
        test_definition("gandalf", "Legendary Creature - Avatar Wizard"),
        "player-1",
    );
    engine.state.players[1].battlefield = vec![gandalf.clone()];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let hand_before = engine.state.players[1].hand.len();
    let stack = stack_object(gandalf, "player-1", &rule);
    resolve(&mut engine, &stack);
    assert!(!zone_has(&engine.state.players[1].battlefield, "gandalf"));
    assert!(
        zone_has(&engine.state.players[1].library, "gandalf")
            || zone_has(&engine.state.players[1].hand, "gandalf"),
        "the source went into its owner's library before the draw"
    );
    assert!(engine.state.players[1].hand.len() >= hand_before + 3);
}

/// Liliana's Defeat: `If that permanent was a Liliana planeswalker, her
/// controller loses 3 life.` The personal possessive names the destroyed
/// permanent's controller, read as last known information.
#[test]
fn her_controller_names_the_destroyed_planeswalkers_controller() {
    let rules = parsed_rules(
        "Liliana's Defeat",
        "Sorcery",
        "Destroy target black creature or black planeswalker. If that permanent was a Liliana planeswalker, her controller loses 3 life.",
    );
    let rule = effect_rule(&rules);
    let [target_id] = target_ids(&rule)
        .try_into()
        .expect("one declared permanent");
    let mut engine = test_engine(2);
    let mut liliana = test_definition("liliana", "Legendary Planeswalker - Liliana");
    liliana.mana_cost = "{B}{B}".to_string();
    let mut walker = test_instance("liliana", liliana, "player-1");
    walker.counters.insert("loyalty".to_string(), 3);
    engine.state.players[1].battlefield = vec![walker];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let source = test_instance("defeat", test_definition("defeat", "Sorcery"), "player-0");
    let mut stack = stack_object(source, "player-0", &rule);
    stack.targets.insert(
        target_id,
        TargetRef::Permanent {
            instance_id: "liliana".to_string(),
        },
    );
    designate_fixture_targets(&engine, &mut stack);
    resolve(&mut engine, &stack);
    assert!(zone_has(&engine.state.players[1].graveyard, "liliana"));
    assert_eq!(engine.state.players[1].life, 17);
    assert_eq!(engine.state.players[0].life, 20);
}
