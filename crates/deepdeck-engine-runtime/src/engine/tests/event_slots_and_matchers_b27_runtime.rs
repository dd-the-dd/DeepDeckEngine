//! Runtime proofs of the batch 27 event slots and matchers: the first
//! occurrence each turn of a source-scoped event (CR 603.2), a damage
//! source that is a resolving spell (CR 120.1), and `other` naming the
//! triggering event's object in an intervening `if` (CR 603.4). Each rule
//! is parsed from its Oracle text and certified executable first.
use super::*;

fn parsed_rules(name: &str, type_line: &str, text: &str) -> Vec<Value> {
    let request = OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some(String::new()),
        oracle_text: Some(text.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    };
    let parsed = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || parse_oracle_card(request))
        .expect("parser thread starts")
        .join()
        .expect("parser thread completes");
    assert_eq!(parsed.status, "canonical", "{text}: {:?}", parsed.abilities);
    parsed
        .abilities
        .into_iter()
        .filter_map(|ability| ability.rule)
        .inspect(|rule| assert!(rule_is_executable(rule), "{text}: {rule:#}"))
        .collect()
}

fn permanent(id: &str, type_line: &str, rules: Vec<Value>, owner: &str) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.rules = rules;
    let mut instance = test_instance(id, definition, owner);
    instance.attached_to = None;
    instance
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

fn triggered_abilities(engine: &GameEngine) -> usize {
    engine
        .state
        .stack
        .iter()
        .filter(|object| object.ability_kind.as_deref() == Some("triggeredAbility"))
        .count()
}

#[test]
fn first_damage_each_turn_triggers_once_across_two_damage_events() {
    let rules = parsed_rules(
        "Probe First Damage",
        "Creature — Beast",
        "Whenever this creature is dealt damage for the first time each turn, put a +1/+1 counter on it.",
    );
    assert_eq!(
        rules[0]["event"]["firstTimeEachTurn"],
        json!(true),
        "{:#}",
        rules[0]
    );
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield =
        vec![permanent("beast", "Creature — Beast", rules, "player-0")];
    engine.state.players[0].battlefield[0].definition.toughness = Some("10".to_string());
    engine.state.players[1].battlefield = vec![permanent(
        "shocker",
        "Creature — Goblin",
        Vec::new(),
        "player-1",
    )];
    let beast = TargetRef::Permanent {
        instance_id: "beast".to_string(),
    };
    damage(&mut engine, beast.clone(), 1, "shocker");
    assert_eq!(triggered_abilities(&engine), 1, "the first damage triggers");
    // A second, separate damage event in the same turn is not the first.
    damage(&mut engine, beast, 1, "shocker");
    assert_eq!(
        triggered_abilities(&engine),
        1,
        "the second damage is suppressed"
    );
}

#[test]
fn blaze_commando_triggers_on_spell_damage_only() {
    let rules = parsed_rules(
        "Blaze Commando",
        "Creature — Minotaur Soldier",
        "Whenever an instant or sorcery spell you control deals damage, create two 1/1 red and white Soldier creature tokens with haste.",
    );
    assert_eq!(
        rules[0]["event"]["source"]["kind"],
        json!("spells"),
        "{:#}",
        rules[0]
    );
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![
        permanent("commando", "Creature — Minotaur Soldier", rules, "player-0"),
        permanent("ally", "Creature — Goblin", Vec::new(), "player-0"),
    ];
    let mut bolt = test_instance("bolt", test_definition("bolt", "Instant"), "player-0");
    bolt.controller = "player-0".to_string();
    engine.state.stack.push(StackObject {
        id: "bolt-spell".to_string(),
        controller: "player-0".to_string(),
        card: bolt,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    });
    let opponent = TargetRef::Player {
        player_id: "player-1".to_string(),
    };
    // A creature's damage is not a spell's.
    damage(&mut engine, opponent.clone(), 2, "ally");
    assert_eq!(
        triggered_abilities(&engine),
        0,
        "creature damage is ignored"
    );
    // The resolving instant deals damage from the stack.
    damage(&mut engine, opponent, 3, "bolt");
    assert_eq!(triggered_abilities(&engine), 1, "spell damage triggers");
}

fn valakut_with_mountains(mountains: usize) -> GameEngine {
    let rules = parsed_rules(
        "Valakut, the Molten Pinnacle",
        "Land",
        "This land enters tapped.\nWhenever a Mountain you control enters, if you control at least five other Mountains, you may have this land deal 3 damage to any target.\n{T}: Add {R}.",
    );
    let guard = rules
        .iter()
        .find(|rule| rule.get("condition").is_some())
        .expect("the guarded trigger");
    assert_eq!(
        guard["condition"]["left"]["excludeEventObject"],
        json!(true),
        "{guard:#}"
    );
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![permanent("valakut", "Land", rules, "player-0")];
    for index in 0..mountains {
        engine.state.players[0].battlefield.push(permanent(
            &format!("mountain-{index}"),
            "Basic Land — Mountain",
            Vec::new(),
            "player-0",
        ));
    }
    engine
}

fn mountain_enters(engine: &mut GameEngine) {
    let entering = permanent(
        "entering-mountain",
        "Basic Land — Mountain",
        Vec::new(),
        "player-0",
    );
    engine.state.players[0].battlefield.push(entering.clone());
    engine.enqueue_enter_battlefield_triggers(&entering);
}

#[test]
fn valakut_counts_five_other_mountains_besides_the_entering_one() {
    // Five Mountains already there: the entering sixth has five others.
    let mut engine = valakut_with_mountains(5);
    mountain_enters(&mut engine);
    assert_eq!(triggered_abilities(&engine), 1, "five other Mountains");
    // Four already there: five Mountains in all, but only four others.
    let mut engine = valakut_with_mountains(4);
    mountain_enters(&mut engine);
    assert_eq!(
        triggered_abilities(&engine),
        0,
        "the entering Mountain is not counted"
    );
}

fn first_damage_rules() -> Vec<Value> {
    parsed_rules(
        "Probe First Damage",
        "Creature — Beast",
        "Whenever this creature is dealt damage for the first time each turn, put a +1/+1 counter on it.",
    )
}

/// A beast with `rules`, and an opponent's damage source.
fn first_damage_board(rules: Vec<Value>) -> (GameEngine, TargetRef) {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield =
        vec![permanent("beast", "Creature — Beast", rules, "player-0")];
    engine.state.players[0].battlefield[0].definition.toughness = Some("10".to_string());
    engine.state.players[1].battlefield = vec![permanent(
        "shocker",
        "Creature — Goblin",
        Vec::new(),
        "player-1",
    )];
    let beast = TargetRef::Permanent {
        instance_id: "beast".to_string(),
    };
    (engine, beast)
}

/// Two instances of the same ability on one object each trigger once for
/// the first occurrence (CR 113.2c), and neither for a later one: the
/// marker is kept per ability instance, not per rule text.
#[test]
fn two_identical_first_damage_abilities_each_trigger_once() {
    let rule = first_damage_rules().remove(0);
    let (mut engine, beast) = first_damage_board(vec![rule.clone(), rule]);
    damage(&mut engine, beast.clone(), 1, "shocker");
    assert_eq!(triggered_abilities(&engine), 2, "each instance triggers");
    engine.record_event(
        "priorityPassed",
        Some("player-0".to_string()),
        None,
        json!({}),
    );
    damage(&mut engine, beast, 1, "shocker");
    assert_eq!(triggered_abilities(&engine), 2, "no instance retriggers");
}

/// The first occurrence is read from the object's event log: an ability
/// gained after the object was already dealt damage this turn does not
/// trigger on the second damage (CR 603.2). Sibling: gained before any
/// damage, the same ability triggers on the first one.
#[test]
fn an_ability_gained_after_the_first_damage_does_not_trigger_on_a_later_one() {
    let rules = first_damage_rules();
    for (damaged_before, expected) in [(true, 0), (false, 1)] {
        let (mut engine, beast) = first_damage_board(Vec::new());
        if damaged_before {
            damage(&mut engine, beast.clone(), 1, "shocker");
        }
        engine.record_event(
            "priorityPassed",
            Some("player-0".to_string()),
            None,
            json!({}),
        );
        engine.state.players[0].battlefield[0].definition.rules = rules.clone();
        damage(&mut engine, beast, 1, "shocker");
        assert_eq!(
            triggered_abilities(&engine),
            expected,
            "damaged before the ability was gained: {damaged_before}"
        );
    }
}

/// A first occurrence that the event's own `while` condition suppresses is
/// still the first one (CR 603.2): its marker is recorded, so a later
/// occurrence that turn does not trigger once the condition holds.
/// Sibling: with the condition true from the start, the first triggers.
#[test]
fn a_first_occurrence_suppressed_by_its_while_condition_is_still_consumed() {
    let mut rule = first_damage_rules().remove(0);
    rule["eventCondition"] = json!({
        "kind": "controlsPermanent",
        "where": { "kind": "cardTypeContains", "value": "Artifact" },
    });
    let relic = || permanent("relic", "Artifact", Vec::new(), "player-0");
    for (artifact_first, expected) in [(false, 0), (true, 1)] {
        let (mut engine, beast) = first_damage_board(vec![rule.clone()]);
        if artifact_first {
            engine.state.players[0].battlefield.push(relic());
        }
        damage(&mut engine, beast.clone(), 1, "shocker");
        if !artifact_first {
            assert_eq!(triggered_abilities(&engine), 0, "the condition fails");
            engine.state.players[0].battlefield.push(relic());
        }
        damage(&mut engine, beast, 1, "shocker");
        assert_eq!(
            triggered_abilities(&engine),
            expected,
            "artifact before the first damage: {artifact_first}"
        );
    }
}
