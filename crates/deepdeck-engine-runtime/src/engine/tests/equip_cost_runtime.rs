//! Runtime proofs of an equip ability reducing its own cost (CR 601.2f,
//! 602.2b), from the rules real Oracle text parses to.
use super::parsed_card_support::{parsed_rules, permanent, put_permanent};
use super::*;

/// The reduction of `equip` attached to nothing, targeting `bearer`.
fn reduction(engine: &mut GameEngine, name: &str, equip: &str) -> i32 {
    let rules = parsed_rules(name, "Artifact \u{2014} Equipment", "{1}", equip);
    put_permanent(
        engine,
        0,
        "equipment",
        "Artifact \u{2014} Equipment",
        rules.clone(),
    );
    put_permanent(engine, 0, "bearer", "Creature \u{2014} Bear", Vec::new());
    let bearer = engine.state.players[0]
        .battlefield
        .iter_mut()
        .find(|card| card.instance_id == "bearer")
        .expect("a bearer");
    bearer.definition.power = Some("2".to_string());
    bearer.definition.toughness = Some("2".to_string());
    bearer.definition.mana_cost = "{G}{W}".to_string();
    bearer.counters.insert("+1/+1".to_string(), 1);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let equipment = permanent(engine, "equipment").expect("it is there").clone();
    engine.equip_own_cost_reduction(&rules[0]["ability"], &equipment, "player-0", "bearer")
}

#[test]
fn a_reduction_counts_the_other_equipment() {
    let text = "Equip {3}. This ability costs {1} less to activate for each other Equipment you control. ({3}: Attach to target creature you control. Equip only as a sorcery.)";
    assert_eq!(reduction(&mut test_engine(2), "Plate Armor", text), 0);
    let mut engine = test_engine(2);
    put_permanent(
        &mut engine,
        0,
        "sword",
        "Artifact \u{2014} Equipment",
        Vec::new(),
    );
    assert_eq!(reduction(&mut engine, "Plate Armor", text), 1);
}

#[test]
fn a_reduction_reads_the_targeted_creature() {
    let power = "Equip {10}. This ability costs {X} less to activate, where X is the power of the creature it targets.";
    let colors = "Equip {4}. This ability costs {1} less to activate for each color of the creature it targets.";
    assert_eq!(
        reduction(&mut test_engine(2), "Belt of Giant Strength", power),
        3
    );
    assert_eq!(
        reduction(&mut test_engine(2), "Dragonfire Blade", colors),
        2
    );
}

#[test]
fn a_conditional_reduction_waits_for_its_condition() {
    let text = "Equip {2}. This ability costs {2} less to activate if you have one or fewer cards in hand.";
    let mut engine = test_engine(2);
    assert!(engine.state.players[0].hand.len() > 1);
    assert_eq!(reduction(&mut engine, "Arm-Mounted Anchor", text), 0);
    let mut engine = test_engine(2);
    engine.state.players[0].hand.clear();
    assert_eq!(reduction(&mut engine, "Arm-Mounted Anchor", text), 2);
}
