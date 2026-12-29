//! `prevent that damage and EFFECT` (CR 615.5): the effect happens once per
//! application of the prevention, immediately after the simultaneous event
//! the damage belongs to, and even for unpreventable damage (CR 615.12).
use super::parsed_card_support::{Wanted, parsed_rules, permanent, put_permanent, stack_for};
use super::*;

const PHANTOM: &str = "If damage would be dealt to this creature, prevent that damage. Remove a +1/+1 counter from this creature.";
const KNIGHT: &str = "If damage would be dealt to this creature while it has a +1/+1 counter on it, prevent that damage and remove a +1/+1 counter from it.";
const HYDRA: &str = "If damage would be dealt to this creature, prevent that damage and remove that many +1/+1 counters from it.";
const LIVES: &str = "If a source would deal damage to you, prevent that damage and put an incarnation counter on this enchantment.";
const GUARDIAN: &str = "If damage would be dealt to another creature you control, prevent that damage. Put a +1/+1 counter on that creature for each 1 damage prevented this way.";

/// Player 0 controls the probe with three +1/+1 counters; player 1 controls
/// two 2/2 attackers.
fn engine_with(type_line: &str, oracle: &str) -> GameEngine {
    let rules = parsed_rules("Rider Probe", type_line, "{2}{W}", oracle);
    let mut engine = test_engine(2);
    put_permanent(&mut engine, 0, "probe", type_line, rules);
    if let Some(probe) = engine.state.players[0].battlefield.first_mut() {
        probe.definition.power = Some("0".to_string());
        probe.definition.toughness = Some("5".to_string());
        probe.counters.insert("+1/+1".to_string(), 3);
    }
    for id in ["first", "second"] {
        put_permanent(&mut engine, 1, id, "Creature — Ogre", Vec::new());
    }
    for ogre in &mut engine.state.players[1].battlefield {
        ogre.definition.power = Some("2".to_string());
        ogre.definition.toughness = Some("2".to_string());
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture admission");
    engine
}

fn counters(engine: &GameEngine, id: &str, name: &str) -> i32 {
    permanent(engine, id)
        .and_then(|card| card.counters.get(name).copied())
        .unwrap_or(0)
}

/// Player 1's two creatures attack player 0; the probe blocks both or none.
fn both_attack(engine: &mut GameEngine, blocked: bool) {
    let attack = || AttackAssignment {
        defender: TargetRef::Player {
            player_id: "player-0".to_string(),
        },
        defending_player_id: "player-0".to_string(),
    };
    let ids = ["first".to_string(), "second".to_string()];
    let attacks = ids
        .iter()
        .map(|id| (id.clone(), attack()))
        .collect::<BTreeMap<_, _>>();
    let mut blocks = BTreeMap::new();
    let mut assignments = BTreeMap::new();
    if blocked {
        for id in &ids {
            blocks.insert(id.clone(), vec!["probe".to_string()]);
            assignments.insert(id.clone(), BTreeMap::from([("probe".to_string(), 2)]));
        }
    }
    engine
        .resolve_combat_damage(&attacks, &blocks, &assignments)
        .expect("the combat damage step resolves");
}

fn damage_probe(engine: &mut GameEngine, amount: i32) {
    engine
        .deal_damage(
            TargetRef::Permanent {
                instance_id: "probe".to_string(),
            },
            amount,
            "first",
        )
        .expect("the damage event resolves");
}

#[test]
fn simultaneous_damage_of_two_sources_is_one_application() {
    let mut engine = engine_with("Creature — Spirit", PHANTOM);
    both_attack(&mut engine, true);
    assert_eq!(counters(&engine, "probe", "+1/+1"), 2);
    assert_eq!(
        permanent(&engine, "probe").map(|probe| probe.damage_marked),
        Some(0)
    );
}

#[test]
fn separate_damage_events_are_separate_applications() {
    let mut engine = engine_with("Creature — Spirit", PHANTOM);
    damage_probe(&mut engine, 4);
    damage_probe(&mut engine, 1);
    assert_eq!(counters(&engine, "probe", "+1/+1"), 1);
}

#[test]
fn the_last_counter_prevents_all_the_simultaneous_damage() {
    let mut engine = engine_with("Creature — Human Knight", KNIGHT);
    engine.state.players[0].battlefield[0]
        .counters
        .insert("+1/+1".to_string(), 1);
    both_attack(&mut engine, true);
    let probe = permanent(&engine, "probe").expect("the probe survives");
    assert_eq!(probe.damage_marked, 0);
    assert_eq!(counters(&engine, "probe", "+1/+1"), 0);
    // Without a counter the ability no longer applies.
    damage_probe(&mut engine, 2);
    assert_eq!(
        permanent(&engine, "probe").map(|probe| probe.damage_marked),
        Some(2)
    );
}

#[test]
fn that_many_is_the_prevented_total_of_the_event() {
    let mut engine = engine_with("Creature — Hydra", HYDRA);
    damage_probe(&mut engine, 2);
    assert_eq!(counters(&engine, "probe", "+1/+1"), 1);
    let mut engine = engine_with("Creature — Hydra", HYDRA);
    engine.state.players[0].battlefield[0]
        .counters
        .insert("+1/+1".to_string(), 6);
    both_attack(&mut engine, true);
    assert_eq!(counters(&engine, "probe", "+1/+1"), 2);
}

#[test]
fn a_source_worded_prevention_applies_to_each_source() {
    let mut engine = engine_with("Enchantment", LIVES);
    let life = engine.state.players[0].life;
    both_attack(&mut engine, false);
    assert_eq!(engine.state.players[0].life, life);
    assert_eq!(counters(&engine, "probe", "incarnation"), 2);
}

#[test]
fn another_damaged_creature_receives_the_counters() {
    let mut engine = engine_with("Creature — Elemental Incarnation", GUARDIAN);
    put_permanent(&mut engine, 0, "ward", "Creature — Bear", Vec::new());
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture admission");
    engine
        .deal_damage(
            TargetRef::Permanent {
                instance_id: "ward".to_string(),
            },
            3,
            "first",
        )
        .expect("the damage event resolves");
    assert_eq!(counters(&engine, "ward", "+1/+1"), 3);
    // The guardian itself is not `another creature`.
    damage_probe(&mut engine, 1);
    assert_eq!(counters(&engine, "probe", "+1/+1"), 3);
}

#[test]
fn unpreventable_damage_is_dealt_and_still_costs_a_counter() {
    let mut engine = engine_with("Creature — Spirit", PHANTOM);
    let rules = parsed_rules(
        "Leyline Probe",
        "Enchantment",
        "{2}{R}{R}",
        "Damage can't be prevented.",
    );
    put_permanent(&mut engine, 1, "leyline", "Enchantment", rules);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture admission");
    damage_probe(&mut engine, 2);
    assert_eq!(
        permanent(&engine, "probe").map(|probe| probe.damage_marked),
        Some(2)
    );
    assert_eq!(counters(&engine, "probe", "+1/+1"), 2);
}

#[test]
fn an_instructions_damage_applies_the_rider_after_the_instruction() {
    let mut engine = engine_with("Creature — Hydra", HYDRA);
    let rules = parsed_rules(
        "Rider Pyre",
        "Sorcery",
        "{1}{R}",
        "Rider Pyre deals 2 damage to each creature.",
    );
    let spell = test_instance("pyre", test_definition("pyre", "Sorcery"), "player-1");
    engine
        .execute_effects(
            &rules[0]["effects"],
            &stack_for(spell, "spellAbility"),
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut Wanted::default(),
        )
        .expect("the sweeper resolves");
    assert_eq!(counters(&engine, "probe", "+1/+1"), 1);
}

#[test]
fn a_next_time_shield_deals_the_prevented_damage_to_the_sources_controller() {
    let rules = parsed_rules(
        "Rider Palm",
        "Instant",
        "{R}{W}",
        "The next time a source of your choice would deal damage to you this turn, prevent that damage. If damage is prevented this way, Rider Palm deals that much damage to that source's controller.",
    );
    let mut engine = engine_with("Creature — Spirit", PHANTOM);
    let spell = test_instance("palm", test_definition("palm", "Instant"), "player-0");
    engine.state.players[0].graveyard.push(spell.clone());
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture admission");
    let mut wanted = Wanted {
        values: vec!["first"],
        requests: 0,
    };
    engine
        .execute_effects(
            &rules[0]["effects"],
            &stack_for(spell, "spellAbility"),
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut wanted,
        )
        .expect("the shield is created");
    let lives = |engine: &GameEngine| {
        engine
            .state
            .players
            .iter()
            .map(|player| player.life)
            .collect::<Vec<_>>()
    };
    let before = lives(&engine);
    let hit = |engine: &mut GameEngine| {
        engine
            .deal_damage(
                TargetRef::Player {
                    player_id: "player-0".to_string(),
                },
                3,
                "first",
            )
            .expect("the damage event resolves");
    };
    hit(&mut engine);
    assert_eq!(lives(&engine), vec![before[0], before[1] - 3]);
    // The shield is used up.
    hit(&mut engine);
    assert_eq!(lives(&engine), vec![before[0] - 3, before[1] - 3]);
}

#[test]
fn a_shield_outlives_the_spell_copy_that_created_it() {
    let rules = parsed_rules(
        "Rider Reversal",
        "Instant",
        "{1}{W}{W}",
        "The next time a source of your choice would deal damage to you this turn, prevent that damage. You gain life equal to the damage prevented this way.",
    );
    let mut engine = engine_with("Creature — Spirit", PHANTOM);
    // The copy is in no zone once it resolved (CR 707.10a).
    let copy = test_instance("copy", test_definition("copy", "Instant"), "player-0");
    let mut wanted = Wanted {
        values: vec!["first"],
        requests: 0,
    };
    engine
        .execute_effects(
            &rules[0]["effects"],
            &stack_for(copy, "spellAbility"),
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut wanted,
        )
        .expect("the shield is created");
    let life = engine.state.players[0].life;
    engine
        .deal_damage(
            TargetRef::Player {
                player_id: "player-0".to_string(),
            },
            3,
            "first",
        )
        .expect("the damage event resolves");
    assert_eq!(engine.state.players[0].life, life + 3);
}
