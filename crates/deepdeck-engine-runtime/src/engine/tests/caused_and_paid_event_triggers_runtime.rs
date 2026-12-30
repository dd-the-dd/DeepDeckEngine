//! Real Oracle text -> IR -> engine behavior of triggers on what a player or
//! an opponent causes: a destroyed permanent (CR 603.10a, 701.8), an
//! artifact tapped for mana (CR 605.3), life paid (CR 119.4), a first tap in
//! a turn (CR 603.2), an attack or cast union (CR 603.2), and of a leaves-
//! the-battlefield shuffle by an attached permanent's owner (CR 701.24b).
use super::parsed_card_support::{Wanted, parsed_rules, permanent, put_permanent, stack_for};
use super::*;

fn admit(engine: &mut GameEngine) {
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
}

/// Places the waiting triggers and returns how many are on the stack.
fn place(engine: &mut GameEngine) -> usize {
    engine
        .check_state_based_actions_with_provider(Some(&mut Wanted::default()))
        .expect("the triggers are placed");
    engine.state.stack.len()
}

fn settle(engine: &mut GameEngine) {
    place(engine);
    while !engine.state.stack.is_empty() {
        engine
            .resolve_top_stack(&mut Wanted::default())
            .expect("a trigger resolves");
    }
}

fn counters(engine: &GameEngine, id: &str, kind: &str) -> i32 {
    permanent(engine, id)
        .and_then(|card| card.counters.get(kind).copied())
        .unwrap_or(0)
}

#[test]
fn an_opponents_spell_destroying_a_noncreature_permanent_triggers_once() {
    let rules = parsed_rules(
        "Karmic Justice",
        "Enchantment",
        "{2}{W}",
        "Whenever a spell or ability an opponent controls destroys a noncreature permanent you control, you may destroy target permanent that opponent controls.",
    );
    for (destroyed, controller, triggers) in [
        ("relic", "player-1", 1),
        ("bear", "player-1", 0),
        ("relic", "player-0", 0),
        ("justice", "player-1", 1),
    ] {
        let mut engine = test_engine(2);
        put_permanent(&mut engine, 0, "justice", "Enchantment", rules.clone());
        put_permanent(&mut engine, 0, "relic", "Artifact", Vec::new());
        put_permanent(&mut engine, 0, "bear", "Creature - Bear", Vec::new());
        put_permanent(&mut engine, 1, "theirs", "Artifact", Vec::new());
        admit(&mut engine);
        let spell = test_instance("spell", test_definition("spell", "Instant"), controller);
        engine
            .destroy_permanent_from_stack(destroyed, &stack_for(spell, "spellAbility"))
            .expect("the permanent is destroyed");
        assert!(permanent(&engine, destroyed).is_none());
        assert_eq!(place(&mut engine), triggers, "{destroyed} by {controller}");
    }
}

#[test]
fn the_artifact_an_opponent_taps_for_mana_changes_control() {
    let rules = parsed_rules(
        "Treasure Nabber",
        "Creature \u{2014} Goblin Rogue",
        "{2}{R}",
        "Whenever an opponent taps an artifact for mana, gain control of that artifact until the end of your next turn.",
    );
    for (type_line, holder) in [("Artifact", "player-0"), ("Land", "player-1")] {
        let mut engine = test_engine(2);
        put_permanent(&mut engine, 0, "nabber", "Creature - Goblin", rules.clone());
        put_permanent(&mut engine, 1, "source", type_line, Vec::new());
        admit(&mut engine);
        let source = permanent(&engine, "source").expect("the source").clone();
        engine.enqueue_mana_ability_activated_triggers(&source, &["C".to_string()], true);
        settle(&mut engine);
        let source = permanent(&engine, "source").expect("it stays");
        assert_eq!(source.controller, holder, "{type_line}");
        assert_eq!(
            engine.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("controlUntilEndOfNextTurn")
                    && modifier["playerId"] == "player-0"
            }),
            holder == "player-0"
        );
    }
}

#[test]
fn the_source_or_the_commander_attacking_is_the_same_event() {
    let rules = parsed_rules(
        "Ainok Strike Leader",
        "Creature \u{2014} Dog Warrior",
        "{1}{W}",
        "Whenever you attack with this creature and/or your commander, for each opponent, create a 1/1 red Goblin creature token that's tapped and attacking that player.",
    );
    let event = rules[0]["event"].clone();
    let mut engine = test_engine(2);
    put_permanent(&mut engine, 0, "leader", "Creature - Dog", rules);
    put_permanent(
        &mut engine,
        0,
        "commander",
        "Legendary Creature - Elf",
        Vec::new(),
    );
    put_permanent(&mut engine, 0, "bear", "Creature - Bear", Vec::new());
    engine.state.players[0].battlefield[1]
        .definition
        .is_commander = true;
    let mut borrowed = test_definition("borrowed", "Legendary Creature - Ox");
    borrowed.is_commander = true;
    let mut borrowed = test_instance("borrowed", borrowed, "player-1");
    borrowed.controller = "player-0".to_string();
    engine.state.players[0].battlefield.push(borrowed);
    admit(&mut engine);
    let leader = permanent(&engine, "leader").expect("the leader").clone();
    for (attackers, observed) in [
        (vec!["leader"], true),
        (vec!["commander"], true),
        (vec!["leader", "commander"], true),
        // CR 903.3: another player's commander is not yours.
        (vec!["borrowed"], false),
        (vec!["bear"], false),
    ] {
        let ids = attackers
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        assert_eq!(
            engine.attack_batch_observed(&event, &leader, &ids),
            observed,
            "{attackers:?}"
        );
    }
}

#[test]
fn only_paid_life_becomes_counters() {
    let rules = parsed_rules(
        "Font of Agonies",
        "Enchantment",
        "{B}",
        "Whenever you pay life, put that many blood counters on this enchantment.",
    );
    let mut engine = test_engine(2);
    put_permanent(&mut engine, 0, "font", "Enchantment", rules);
    admit(&mut engine);
    engine.pay_life(0, 3, None, "test");
    engine.publish_life_payments();
    settle(&mut engine);
    assert_eq!(counters(&engine, "font", "blood"), 3);
    engine.pay_life(1, 2, None, "test");
    engine.publish_life_payments();
    engine.enqueue_life_lost_triggers("player-0", 2, None, false);
    settle(&mut engine);
    assert_eq!(counters(&engine, "font", "blood"), 3);
}

#[test]
fn a_creature_grows_the_first_time_it_is_tapped_in_its_controllers_turn() {
    let rules = parsed_rules(
        "Tale of Katara and Toph",
        "Enchantment",
        "{2}{G}",
        "Creatures you control have \"Whenever this creature becomes tapped for the first time during each of your turns, put a +1/+1 counter on it.\"",
    );
    for (active_player, grown) in [(0, 1), (1, 0)] {
        let mut engine = test_engine(2);
        engine.state.active_player = active_player;
        put_permanent(&mut engine, 0, "tale", "Enchantment", rules.clone());
        for id in ["first", "second"] {
            put_permanent(&mut engine, 0, id, "Creature - Bear", Vec::new());
        }
        admit(&mut engine);
        for id in ["first", "first", "second"] {
            let (player, index) = engine.permanent_position(id).expect("the creature");
            engine.state.players[player].battlefield[index].tapped = false;
            let source = engine
                .tap_permanent(id)
                .expect("it is on the battlefield")
                .expect("it was untapped");
            engine.enqueue_permanent_tapped_triggers(&source);
            settle(&mut engine);
        }
        // Each creature has its own first time.
        assert_eq!(counters(&engine, "first", "+1/+1"), grown);
        assert_eq!(counters(&engine, "second", "+1/+1"), grown);
    }
}

#[test]
fn a_cast_spell_or_an_attacking_creature_exiles_the_source() {
    let rules = parsed_rules(
        "Norin the Wary",
        "Legendary Creature \u{2014} Human Warrior",
        "{R}",
        "When a player casts a spell or a creature attacks, exile Norin. Return it to the battlefield under its owner's control at the beginning of the next end step.",
    );
    for attack in [false, true] {
        let mut engine = test_engine(2);
        engine.state.active_player = 1;
        put_permanent(
            &mut engine,
            0,
            "norin",
            "Legendary Creature - Human",
            rules.clone(),
        );
        put_permanent(&mut engine, 1, "bear", "Creature - Bear", Vec::new());
        admit(&mut engine);
        if attack {
            engine.state.step = GameStep::DeclareAttackers;
            engine.state.combat.attackers = vec![DeclaredAttacker {
                attacker_id: "bear".to_string(),
                defender: TargetRef::Player {
                    player_id: "player-0".to_string(),
                },
                defending_player_id: "player-0".to_string(),
            }];
            engine.enqueue_declared_attacker_triggers(&["bear".to_string()]);
        } else {
            let spell = test_definition("spell", "Instant");
            engine.enqueue_spell_cast_triggers("player-1", &spell, &BTreeMap::new());
        }
        settle(&mut engine);
        assert!(permanent(&engine, "norin").is_none(), "attack: {attack}");
        assert_eq!(engine.state.players[0].exile.len(), 1);
    }
}

#[test]
fn either_dealer_of_the_damage_goads_the_damaged_players_creatures() {
    let rules = parsed_rules(
        "Komainu Battle Armor",
        "Artifact Creature \u{2014} Equipment Dog",
        "{2}{R}",
        "Whenever this creature or equipped creature deals combat damage to a player, goad each creature that player controls.",
    );
    for (dealer, goads) in [("armor", true), ("wearer", true), ("other", false)] {
        let mut engine = test_engine(2);
        put_permanent(
            &mut engine,
            0,
            "armor",
            "Artifact Creature - Equipment Dog",
            rules.clone(),
        );
        for id in ["wearer", "other"] {
            put_permanent(&mut engine, 0, id, "Creature - Bear", Vec::new());
        }
        put_permanent(&mut engine, 1, "victim", "Creature - Ox", Vec::new());
        if dealer != "armor" {
            engine.state.players[0].battlefield[0].attached_to = Some("wearer".to_string());
        }
        admit(&mut engine);
        engine.enqueue_combat_damage_to_player_triggers(dealer, "player-1", 2);
        settle(&mut engine);
        let goaded = engine
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| value_kind(modifier) == Some("goaded"))
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        assert_eq!(goaded.len(), usize::from(goads), "{dealer}: {goaded:?}");
        assert!(goaded.iter().all(|modifier| modifier.contains("victim")));
    }
}

#[test]
fn the_enchanted_creatures_owner_shuffles_it_into_their_library() {
    let rules = parsed_rules(
        "Watery Grasp",
        "Enchantment \u{2014} Aura",
        "{U}",
        "Enchant creature\nEnchanted creature doesn't untap during its controller's untap step.\nWaterbend {5}: Enchanted creature's owner shuffles it into their library. (While paying a waterbend cost, you can tap your artifacts and creatures to help. Each one pays for {1}.)",
    );
    let shuffle = rules
        .iter()
        .find(|rule| value_kind(rule) == Some("activatedAbility"))
        .expect("the activated ability")
        .clone();
    let mut engine = test_engine(2);
    put_permanent(&mut engine, 0, "grasp", "Enchantment - Aura", rules);
    put_permanent(&mut engine, 1, "victim", "Creature - Ox", Vec::new());
    engine.state.players[0].battlefield[0].attached_to = Some("victim".to_string());
    admit(&mut engine);
    let before = engine.state.players[1].library.len();
    let grasp = permanent(&engine, "grasp").expect("the Aura").clone();
    super::parsed_card_support::run_effects(&mut engine, &shuffle, grasp, &mut Wanted::default());
    assert!(permanent(&engine, "victim").is_none());
    assert_eq!(engine.state.players[1].library.len(), before + 1);
}
