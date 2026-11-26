//! Runtime proofs of the shared object-query atoms of batch 13: the source
//! self-reference as a block-restriction and destruction operand, the
//! existential battlefield count, the source-bound comparison amount of a
//! trigger event filter, and the `this combat` history period.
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
        .name("shared-object-query-atoms-parser".to_string())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes")
}

/// The executable rules of a printed card; each passes the engine's own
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

fn creature_with_power(id: &str, owner: &str, power: &str) -> CardInstance {
    let mut card = permanent(id, "Creature - Soldier", owner, Vec::new());
    card.definition.power = Some(power.to_string());
    card.definition.toughness = Some("4".to_string());
    card
}

fn attacking(engine: &mut GameEngine, attacker: &str, defending_player: &str) {
    engine.state.combat.attackers.push(DeclaredAttacker {
        attacker_id: attacker.to_string(),
        defender: TargetRef::Player {
            player_id: defending_player.to_string(),
        },
        defending_player_id: defending_player.to_string(),
    });
}

fn may_block(engine: &GameEngine, attacker: &str, blocker: &str) -> bool {
    engine
        .legal_blocker_actions(
            1,
            &[attacker.to_string()],
            &BTreeSet::new(),
            &BTreeMap::new(),
        )
        .iter()
        .any(|action| action.blocker_id.as_deref() == Some(blocker))
}

fn can_attack(engine: &GameEngine, attacker: &str) -> bool {
    engine
        .legal_attacker_actions(&BTreeSet::new())
        .iter()
        .any(|action| {
            action.kind == ActionKind::DeclareAttacker
                && action.attacker_id.as_deref() == Some(attacker)
        })
}

#[cfg(any(not(feature = "ci-test-partition"), feature = "ci-unit-tests-3"))]
#[test]
fn creatures_with_less_power_than_the_source_cannot_block_it() {
    // Skarrgan Pit-Skulk: the source self-reference is the blocked attacker;
    // the source's power is read as each block is declared (CR 509.1b).
    let mut engine = test_engine(2);
    let rules = compiled(
        "Skarrgan Pit-Skulk",
        "Creature - Human Warrior",
        "Creatures with power less than this creature's power can't block it.",
    );
    let mut skulk = permanent("skulk", "Creature - Human Warrior", "player-0", rules);
    skulk.definition.power = Some("3".to_string());
    skulk.definition.toughness = Some("3".to_string());
    engine.state.players[0].battlefield = vec![skulk];
    engine.state.players[1].battlefield = vec![
        creature_with_power("small", "player-1", "2"),
        creature_with_power("equal", "player-1", "3"),
    ];
    attacking(&mut engine, "skulk", "player-1");
    assert!(!may_block(&engine, "skulk", "small"));
    assert!(may_block(&engine, "skulk", "equal"));
}

#[cfg(any(not(feature = "ci-test-partition"), feature = "ci-unit-tests-3"))]
#[test]
fn destroying_this_enchantment_destroys_only_its_source() {
    // Ice Cage / Lethal Vapors: `destroy this enchantment` names the source,
    // never a declared target or another permanent of the same type.
    let mut engine = test_engine(2);
    let rules = compiled(
        "Self Destroy Probe",
        "Enchantment",
        "{1}: Destroy this enchantment.",
    );
    let rule = rules[0].clone();
    engine.state.players[0].battlefield = vec![
        permanent("caged", "Enchantment", "player-0", rules),
        permanent("bystander", "Enchantment", "player-0", Vec::new()),
    ];
    let source = engine.state.players[0].battlefield[0].clone();
    let stack_object = StackObject {
        id: "stack:self-destroy".to_string(),
        controller: "player-0".to_string(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".to_string()),
        ability_rule: Some(rule.clone()),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    execute_effects_at_resolution_start(
        &mut engine,
        &rule["effects"],
        &stack_object,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the destruction resolves");
    assert!(engine.permanent_position("caged").is_none());
    assert!(engine.permanent_position("bystander").is_some());
}

#[cfg(any(not(feature = "ci-test-partition"), feature = "ci-unit-tests-3"))]
#[test]
fn an_existential_battlefield_count_gates_the_attack_as_permanents_change() {
    // Glacial Crasher: `can't attack unless there is a Mountain on the
    // battlefield` counts the permanents of every player (CR 110.1).
    let mut engine = test_engine(2);
    let rules = compiled(
        "Glacial Crasher",
        "Creature - Elemental",
        "This creature can't attack unless there is a Mountain on the battlefield.",
    );
    engine.state.players[0].battlefield = vec![permanent(
        "crasher",
        "Creature - Elemental",
        "player-0",
        rules,
    )];
    assert!(!can_attack(&engine, "crasher"));
    engine.state.players[1].battlefield.push(permanent(
        "mountain",
        "Land - Mountain",
        "player-1",
        Vec::new(),
    ));
    assert!(can_attack(&engine, "crasher"));
}

#[cfg(any(not(feature = "ci-test-partition"), feature = "ci-unit-tests-3"))]
#[test]
fn a_source_bound_event_amount_reads_the_sources_counters_now() {
    // Chalice of the Void: the spell's mana value is compared with the
    // number of charge counters on the source as the event is matched.
    let engine = test_engine(2);
    let mut chalice = permanent("chalice", "Artifact", "player-0", Vec::new());
    chalice.counters.insert("charge".to_string(), 2);
    let filter = json!({
        "kind": "compare",
        "operator": "==",
        "left": { "kind": "manaValueOf", "object": { "kind": "candidate" } },
        "right": { "kind": "countCounters", "object": { "kind": "self" }, "counter": "charge" },
    });
    let bound = engine.bind_source_relative_filter(&filter, &chalice);
    assert_eq!(integer_value(&bound["right"]), Some(2));
    chalice.counters.insert("charge".to_string(), 0);
    let bound = engine.bind_source_relative_filter(&filter, &chalice);
    assert_eq!(integer_value(&bound["right"]), Some(0));
}

#[cfg(any(not(feature = "ci-test-partition"), feature = "ci-unit-tests-3"))]
#[test]
fn this_combat_reads_only_the_declarations_of_the_latest_combat_phase() {
    // Clockwork Beast: `attacked or blocked this combat` (CR 506.1).
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![creature_with_power("beast", "player-0", "2")];
    let beast = engine.state.players[0].battlefield[0].clone();
    assert_eq!(
        engine.permanent_history_this_combat(&beast, "attackedThisCombat"),
        Some(false),
        "no combat phase has begun this turn"
    );
    engine.record_event(
        "combatPhaseStarted",
        Some("player-0".to_string()),
        None,
        json!({}),
    );
    engine.record_event(
        "attackerDeclared",
        Some("player-0".to_string()),
        Some("beast".to_string()),
        json!({}),
    );
    assert_eq!(
        engine.permanent_history_this_combat(&beast, "attackedThisCombat"),
        Some(true)
    );
    assert_eq!(
        engine.permanent_history_this_combat(&beast, "blockedThisCombat"),
        Some(false)
    );
    // An additional combat phase begins: the earlier declaration is not of
    // this combat.
    engine.record_event(
        "combatPhaseStarted",
        Some("player-0".to_string()),
        None,
        json!({}),
    );
    assert_eq!(
        engine.permanent_history_this_combat(&beast, "attackedThisCombat"),
        Some(false)
    );
    assert_eq!(
        engine.permanent_history_this_combat(&beast, "attackedThisTurn"),
        None
    );
}
