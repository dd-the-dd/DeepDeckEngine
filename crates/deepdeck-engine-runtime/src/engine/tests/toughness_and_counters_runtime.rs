//! State-based actions on a creature's toughness and counters (CR 704.5f,
//! 704.5q).
use super::*;

/// A 2/2 with these counters, once state-based actions are checked.
fn checked(rules: Vec<Value>, counters: &[(&str, i32)], damage: i32) -> GameEngine {
    let mut definition = test_definition("bear", "Creature - Bear");
    definition.power = Some("2".to_string());
    definition.toughness = Some("2".to_string());
    definition.rules = rules;
    let mut bear = test_instance("bear", definition, "player-0");
    for (kind, count) in counters {
        bear.counters.insert((*kind).to_string(), *count);
    }
    bear.damage_marked = damage;
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield = vec![bear];
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted with an incarnation");
    engine
        .check_state_based_actions_with_provider(None)
        .expect("state-based actions are performed");
    engine
}

#[test]
fn opposite_counters_cancel_each_other() {
    let left = |plus: i32, minus: i32| {
        let engine = checked(Vec::new(), &[("+1/+1", plus), ("-1/-1", minus)], 0);
        let bear = &engine.state.players[0].battlefield[0];
        let of = |kind: &str| bear.counters.get(kind).copied();
        (of("+1/+1"), of("-1/-1"))
    };
    assert_eq!(left(2, 1), (Some(1), None));
    assert_eq!(left(1, 2), (None, Some(1)));
    assert_eq!(left(1, 1), (None, None));
}

#[test]
fn an_indestructible_creature_without_toughness_dies() {
    let indestructible =
        || vec![json!({"kind": "keywordAbility", "ability": {"kind": "indestructible"}})];
    let there = |counters: &[(&str, i32)], damage: i32| {
        let engine = checked(indestructible(), counters, damage);
        engine.permanent_position("bear").is_some()
    };
    assert!(there(&[], 2), "damage does not destroy it");
    assert!(there(&[("-1/-1", 1)], 1), "it has a toughness left");
    assert!(!there(&[("-1/-1", 2)], 0), "toughness 0");
    assert!(!there(&[("-1/-1", 3)], 0), "toughness below 0");
}
