//! Real Oracle text -> primitive IR -> engine behavior for the effect
//! sequence's tails and durations: a temporary pair restriction granted as
//! the affected object's own rule (`can't be blocked this turn except by
//! QUERY`, CR 509.1b, 611.2a), the one trailing duration of a verb chain
//! given back to its first predicate, and the `except for` exclusion of a
//! mass operand (CR 608.2c).
use super::*;

fn parse(name: &str, type_line: &str, oracle: &str) -> crate::oracle::OracleCardParseResult {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}".to_string()),
        oracle_text: Some(oracle.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    std::thread::Builder::new()
        .name("sequence-tails-durations-parser".to_string())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes")
}

/// The executable rules of a printed card; each must pass the engine's own
/// support predicate.
fn compiled(name: &str, type_line: &str, oracle: &str) -> Vec<Value> {
    let parsed = parse(name, type_line, oracle);
    assert_eq!(
        parsed.status, "canonical",
        "{oracle}: {:?}",
        parsed.diagnostics
    );
    let rules = parsed
        .abilities
        .iter()
        .map(|ability| ability.rule.clone().expect("canonical ability has a rule"))
        .collect::<Vec<_>>();
    assert!(rules.iter().all(rule_is_executable), "{oracle}: {rules:?}");
    rules
}

fn permanent(id: &str, type_line: &str, owner: &str, rules: Vec<Value>) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.rules = rules;
    let mut card = test_instance(id, definition, owner);
    card.summoning_sick = false;
    card
}

fn creature(id: &str, owner: &str) -> CardInstance {
    permanent(id, "Creature - Soldier", owner, Vec::new())
}

fn battlefield_card(engine: &GameEngine, id: &str) -> CardInstance {
    let (player_index, card_index) = engine
        .permanent_position(id)
        .expect("card is on battlefield");
    engine.state.players[player_index].battlefield[card_index].clone()
}

fn can_block(engine: &GameEngine, blocker: &str, attacker: &str) -> bool {
    engine.can_block(
        &battlefield_card(engine, blocker),
        &battlefield_card(engine, attacker),
    )
}

/// The first declared target id of a rule.
fn first_target_id(rule: &Value) -> String {
    rule["declaration"]["decisions"]
        .as_array()
        .and_then(|decisions| decisions.first())
        .and_then(|decision| decision["id"].as_str())
        .expect("the rule declares one target")
        .to_string()
}

/// Resolves `rule` from `card`, the source the effects name as `self`.
fn resolve_from(
    engine: &mut GameEngine,
    card: CardInstance,
    ability_kind: &str,
    rule: &Value,
    targets: BTreeMap<String, TargetRef>,
) {
    let stack_object = StackObject {
        id: "stack:sequence-tails".to_string(),
        controller: "player-0".to_string(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some(ability_kind.to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets,
    };
    execute_effects_at_resolution_start(
        engine,
        &rule["effects"],
        &stack_object,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the parsed program resolves");
}

fn spell_card() -> CardInstance {
    test_instance(
        "sequence-tails-spell",
        test_definition("sequence-tails-spell", "Sorcery"),
        "player-0",
    )
}

#[test]
fn a_temporary_except_by_evasion_is_the_objects_own_rule_until_cleanup() {
    // Gingerbrute: the duration stands between the restriction and its
    // blockers; the evasion is granted to the source until end of turn.
    let rules = compiled(
        "Gingerbrute",
        "Artifact Creature - Food Golem",
        "Haste\n{1}: This creature can't be blocked this turn except by creatures with haste.\n{2}, {T}, Sacrifice this creature: You gain 3 life.",
    );
    let evasion = rules
        .iter()
        .find(|rule| rule.to_string().contains("blockRestriction"))
        .cloned()
        .expect("the activated evasion grants a blocking restriction");
    let mut engine = test_engine(2);
    let gingerbrute = permanent(
        "gingerbrute",
        "Artifact Creature - Food Golem",
        "player-0",
        rules,
    );
    engine.state.players[0].battlefield = vec![gingerbrute];
    engine.state.players[1].battlefield = vec![
        creature("plain", "player-1"),
        permanent(
            "hasty",
            "Creature - Goblin",
            "player-1",
            vec![json!({ "kind": "haste" })],
        ),
    ];
    assert!(can_block(&engine, "plain", "gingerbrute"));
    let source = battlefield_card(&engine, "gingerbrute");
    resolve_from(
        &mut engine,
        source,
        "activatedAbility",
        &evasion,
        BTreeMap::new(),
    );
    assert!(!can_block(&engine, "plain", "gingerbrute"));
    assert!(can_block(&engine, "hasty", "gingerbrute"));
    // CR 514.2: the granted rule ends with the turn.
    engine
        .cleanup(&mut EmeritusDecisionProvider)
        .expect("cleanup runs");
    assert!(can_block(&engine, "plain", "gingerbrute"));
}

#[test]
fn coordinated_except_by_blockers_admit_either_alternative() {
    // Fast's restriction: `by Vehicles or by creatures with haste` is one
    // union of permitted blockers, granted to the declared target.
    let rule = compiled(
        "Fast Probe",
        "Instant",
        "Target creature can't be blocked this turn except by Vehicles or by creatures with haste.",
    )
    .remove(0);
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![creature("runner", "player-0")];
    engine.state.players[1].battlefield = vec![
        creature("plain", "player-1"),
        permanent(
            "hasty",
            "Creature - Goblin",
            "player-1",
            vec![json!({ "kind": "haste" })],
        ),
        permanent(
            "cart",
            "Artifact Creature - Vehicle",
            "player-1",
            Vec::new(),
        ),
    ];
    let target = first_target_id(&rule);
    resolve_from(
        &mut engine,
        spell_card(),
        "spellAbility",
        &rule,
        BTreeMap::from([(
            target,
            TargetRef::Permanent {
                instance_id: "runner".to_string(),
            },
        )]),
    );
    assert!(!can_block(&engine, "plain", "runner"));
    assert!(can_block(&engine, "hasty", "runner"));
    assert!(can_block(&engine, "cart", "runner"));
}

#[test]
fn a_target_that_cant_block_the_source_is_fixed_to_the_granting_source() {
    // Duct Crawler: the target gains, until end of turn, a rule naming the
    // source of the granting effect (CR 509.1b, 611.2c); other attackers and
    // other blockers are unaffected, and the rule ends with the turn.
    let rules = compiled(
        "Duct Crawler",
        "Creature - Insect",
        "{1}{R}: Target creature can't block this creature this turn.",
    );
    let ability = rules[0].clone();
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        permanent("crawler", "Creature - Insect", "player-0", rules),
        creature("ally", "player-0"),
    ];
    engine.state.players[1].battlefield =
        vec![creature("wall", "player-1"), creature("other", "player-1")];
    let source = battlefield_card(&engine, "crawler");
    let target = first_target_id(&ability);
    resolve_from(
        &mut engine,
        source,
        "activatedAbility",
        &ability,
        BTreeMap::from([(
            target,
            TargetRef::Permanent {
                instance_id: "wall".to_string(),
            },
        )]),
    );
    assert!(!can_block(&engine, "wall", "crawler"));
    assert!(can_block(&engine, "wall", "ally"));
    assert!(can_block(&engine, "other", "crawler"));
    engine
        .cleanup(&mut EmeritusDecisionProvider)
        .expect("cleanup runs");
    assert!(can_block(&engine, "wall", "crawler"));
}

#[test]
fn a_stat_change_takes_the_trailing_duration_of_its_verb_chain() {
    // Leering Gargoyle's shape as a spell: `gets -2/+2 and loses flying
    // until end of turn` scopes both predicates with the one duration.
    let rule = compiled(
        "Gargoyle Probe",
        "Instant",
        "Target creature gets -2/+2 and loses flying until end of turn.",
    )
    .remove(0);
    let durations = rule["effects"]
        .as_array()
        .expect("effects")
        .iter()
        .filter_map(|effect| effect["duration"]["kind"].as_str())
        .collect::<Vec<_>>();
    assert!(
        !durations.is_empty()
            && durations
                .iter()
                .all(|kind| *kind == "untilEndOfCurrentTurn"),
        "{rule:#}"
    );
    let mut engine = test_engine(2);
    engine.state.players[1].battlefield = vec![permanent(
        "flyer",
        "Creature - Bird",
        "player-1",
        vec![json!({ "kind": "flying" })],
    )];
    let target = first_target_id(&rule);
    resolve_from(
        &mut engine,
        spell_card(),
        "spellAbility",
        &rule,
        BTreeMap::from([(
            target,
            TargetRef::Permanent {
                instance_id: "flyer".to_string(),
            },
        )]),
    );
    let flyer = battlefield_card(&engine, "flyer");
    assert_eq!(engine.current_power(&flyer), 0);
    assert!(!engine.permanent_has_keyword(&flyer, "flying"));
    engine
        .cleanup(&mut EmeritusDecisionProvider)
        .expect("cleanup runs");
    let flyer = battlefield_card(&engine, "flyer");
    assert_eq!(engine.current_power(&flyer), 2);
    assert!(engine.permanent_has_keyword(&flyer, "flying"));

    // Fear of Falling's chain: `loses flying until your next turn` ends
    // before the controller's next turn begins (CR 611.2a), not at cleanup.
    let rule = compiled(
        "Falling Probe",
        "Instant",
        "Target creature gets -2/-0 and loses flying until your next turn.",
    )
    .remove(0);
    let mut engine = test_engine(2);
    engine.state.players[1].battlefield = vec![permanent(
        "flyer",
        "Creature - Bird",
        "player-1",
        vec![json!({ "kind": "flying" })],
    )];
    let target = first_target_id(&rule);
    resolve_from(
        &mut engine,
        spell_card(),
        "spellAbility",
        &rule,
        BTreeMap::from([(
            target,
            TargetRef::Permanent {
                instance_id: "flyer".to_string(),
            },
        )]),
    );
    let controller_next_turn = engine
        .next_turn_number_for_player("player-0")
        .expect("the controller takes another turn");
    engine
        .cleanup(&mut EmeritusDecisionProvider)
        .expect("cleanup runs");
    let flyer = battlefield_card(&engine, "flyer");
    assert!(!engine.permanent_has_keyword(&flyer, "flying"));
    engine.state.turn_number = controller_next_turn - 1;
    let flyer = battlefield_card(&engine, "flyer");
    assert!(
        !engine.permanent_has_keyword(&flyer, "flying"),
        "the loss lasts through the opponent's turn"
    );
    engine.state.turn_number = controller_next_turn;
    let flyer = battlefield_card(&engine, "flyer");
    assert!(engine.permanent_has_keyword(&flyer, "flying"));
}

#[test]
fn a_mass_bounce_spares_the_excepted_creature_types() {
    // Whelming Wave: `except for Krakens, Leviathans, Octopuses, and
    // Serpents` removes those creatures from the returned collection.
    let rule = compiled(
        "Whelming Wave",
        "Sorcery",
        "Return all creatures to their owners' hands except for Krakens, Leviathans, Octopuses, and Serpents.",
    )
    .remove(0);
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        creature("soldier", "player-0"),
        permanent("kraken", "Creature - Kraken", "player-0", Vec::new()),
    ];
    engine.state.players[1].battlefield = vec![
        permanent("serpent", "Creature - Serpent", "player-1", Vec::new()),
        creature("rival", "player-1"),
    ];
    resolve_from(
        &mut engine,
        spell_card(),
        "spellAbility",
        &rule,
        BTreeMap::new(),
    );
    assert!(engine.permanent_position("kraken").is_some());
    assert!(engine.permanent_position("serpent").is_some());
    assert!(engine.permanent_position("soldier").is_none());
    assert!(engine.permanent_position("rival").is_none());
    assert!(
        engine.state.players[1]
            .hand
            .iter()
            .any(|card| card.definition.name == "rival")
    );
}

#[test]
fn a_collection_except_by_restriction_reaches_each_member_until_cleanup() {
    // Dread Charge: every black creature its controller controls gains the
    // restriction; the opponent's black creature does not.
    let rule = compiled(
        "Dread Charge",
        "Sorcery",
        "Black creatures you control can't be blocked this turn except by black creatures.",
    )
    .remove(0);
    let mut engine = test_engine(2);
    let black = |id: &str, owner: &str| {
        let mut card = creature(id, owner);
        card.definition.mana_cost = "{B}".to_string();
        card
    };
    engine.state.players[0].battlefield = vec![black("knight", "player-0")];
    engine.state.players[1].battlefield =
        vec![creature("plain", "player-1"), black("shade", "player-1")];
    resolve_from(
        &mut engine,
        spell_card(),
        "spellAbility",
        &rule,
        BTreeMap::new(),
    );
    assert!(!can_block(&engine, "plain", "knight"));
    assert!(can_block(&engine, "shade", "knight"));
    engine
        .cleanup(&mut EmeritusDecisionProvider)
        .expect("cleanup runs");
    assert!(can_block(&engine, "plain", "knight"));
}
