//! Runtime proofs of `double the number of each kind of counter` (CR
//! 701.10e), from the rules real Oracle text parses to.
use super::parsed_card_support::{Wanted, parsed_rules, permanent, put_permanent, stack_for};
use super::*;

/// Runs the first rule's effects with these declared targets.
fn double(engine: &mut GameEngine, text: &str, targets: &[(&str, &str)]) {
    let rules = parsed_rules("Doubling Probe", "Sorcery", "{2}{G}", text);
    let card = test_instance("spell", test_definition("spell", "Sorcery"), "player-0");
    let mut stack_object = stack_for(card, "spellAbility");
    stack_object.targets = targets
        .iter()
        .map(|(id, permanent)| {
            (
                (*id).to_string(),
                TargetRef::Permanent {
                    instance_id: (*permanent).to_string(),
                },
            )
        })
        .collect();
    engine
        .execute_effects(
            &rules[0]["effects"],
            &stack_object,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut Wanted::default(),
        )
        .expect("the doubling runs");
}

fn board() -> GameEngine {
    let mut engine = test_engine(2);
    for id in ["marked", "other"] {
        put_permanent(&mut engine, 0, id, "Creature \u{2014} Bear", Vec::new());
    }
    engine.state.players[0].battlefield[0].counters =
        BTreeMap::from([("+1/+1".to_string(), 3), ("charge".to_string(), 2)]);
    engine.state.players[0].battlefield[1].counters = BTreeMap::from([("oil".to_string(), 1)]);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

#[test]
fn every_kind_present_on_the_target_is_doubled() {
    let mut engine = board();
    double(
        &mut engine,
        "Double the number of each kind of counter on target permanent.",
        &[("targetPermanent", "marked")],
    );
    let marked = &permanent(&engine, "marked").expect("it stays").counters;
    assert_eq!(marked.get("+1/+1").copied(), Some(6));
    assert_eq!(marked.get("charge").copied(), Some(4));
    // A kind another permanent has is not given to the target.
    assert_eq!(marked.get("oil").copied().unwrap_or(0), 0);
    let other = &permanent(&engine, "other").expect("it stays").counters;
    assert_eq!(other.get("oil").copied(), Some(1));
}

#[test]
fn a_target_without_counters_receives_none() {
    let mut engine = board();
    engine.state.players[0].battlefield[1].counters.clear();
    double(
        &mut engine,
        "Double the number of each kind of counter on target permanent.",
        &[("targetPermanent", "other")],
    );
    let other = permanent(&engine, "other").expect("it stays");
    assert!(other.counters.values().all(|count| *count == 0));
}
