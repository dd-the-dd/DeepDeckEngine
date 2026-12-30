//! Real Oracle text -> IR -> engine behavior of statics that count or name
//! what the source is attached to, what it attacks, or what its controller
//! has: counted attachments (CR 303.4), attacking alone (CR 506.5), the
//! defending player's lands (CR 506.2), a removed supertype (CR 205.4b), an
//! additional trigger (CR 603.2d), modified damage (CR 614.1a), mana
//! (CR 106.4, 106.12b) and the costs of casting and activating (CR 601.2f).
use std::collections::BTreeSet;

use super::super::damage_replacement::DamageEventView;
use super::super::quantity_replacement::OptionalQuantityProvider;
use super::parsed_card_support::{Wanted, parsed_rules, permanent, put_permanent, stack_for};
use super::*;

fn attach(engine: &mut GameEngine, player: usize, id: &str, type_line: &str, host: &str) {
    put_permanent(engine, player, id, type_line, Vec::new());
    engine.state.players[player]
        .battlefield
        .last_mut()
        .expect("the attachment")
        .attached_to = Some(host.to_string());
}

fn attack(engine: &mut GameEngine, attackers: &[&str]) {
    engine.state.active_player = 0;
    engine.state.step = GameStep::DeclareAttackers;
    engine.state.combat.attackers = attackers
        .iter()
        .map(|id| DeclaredAttacker {
            attacker_id: id.to_string(),
            defender: TargetRef::Player {
                player_id: "player-1".to_string(),
            },
            defending_player_id: "player-1".to_string(),
        })
        .collect();
    for card in &mut engine.state.players[0].battlefield {
        let attacking = attackers.contains(&card.instance_id.as_str());
        card.flags.insert("attacking".to_string(), attacking);
    }
}

fn power_toughness(engine: &GameEngine, id: &str) -> (i32, i32) {
    let current = &GameEngine::effective_power_toughness(&engine.state)[id];
    (current.current_power, current.current_toughness)
}

fn ready(engine: &mut GameEngine) {
    for player in &mut engine.state.players {
        for card in &mut player.battlefield {
            card.summoning_sick = false;
        }
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
}

#[test]
fn the_number_of_auras_on_the_creature_selects_its_base_size() {
    let rules = parsed_rules(
        "Timber Paladin",
        "Artifact Creature \u{2014} Knight",
        "{1}{G}",
        "As long as this creature is enchanted by exactly one Aura, it has base power and toughness 3/3.\nAs long as this creature is enchanted by exactly two Auras, it has base power and toughness 5/5 and vigilance.\nAs long as this creature is enchanted by three or more Auras, it has base power and toughness 10/10, vigilance, and trample.",
    );
    for (auras, size, vigilance, trample) in [
        (0, 2, false, false),
        (1, 3, false, false),
        (2, 5, true, false),
        (3, 10, true, true),
        (4, 10, true, true),
    ] {
        let mut engine = test_engine(2);
        put_permanent(
            &mut engine,
            0,
            "paladin",
            "Artifact Creature - Knight",
            rules.clone(),
        );
        // An Equipment is no Aura.
        attach(&mut engine, 0, "sword", "Artifact - Equipment", "paladin");
        for index in 0..auras {
            attach(
                &mut engine,
                index % 2,
                &format!("aura-{index}"),
                "Enchantment - Aura",
                "paladin",
            );
        }
        ready(&mut engine);
        let paladin = permanent(&engine, "paladin").expect("it stays").clone();
        assert_eq!(power_toughness(&engine, "paladin"), (size, size), "{auras}");
        assert_eq!(
            engine.permanent_has_keyword(&paladin, "vigilance"),
            vigilance,
            "{auras}"
        );
        assert_eq!(
            engine.permanent_has_keyword(&paladin, "trample"),
            trample,
            "{auras}"
        );
    }
}

#[test]
fn a_creature_that_can_only_attack_alone_is_never_one_of_two_attackers() {
    let rules = parsed_rules(
        "Errantry",
        "Enchantment \u{2014} Aura",
        "{1}{R}",
        "Enchant creature\nEnchanted creature gets +3/+0 and can only attack alone.",
    );
    let mut engine = test_engine(2);
    put_permanent(&mut engine, 0, "knight", "Creature - Knight", Vec::new());
    put_permanent(&mut engine, 0, "squire", "Creature - Human", Vec::new());
    put_permanent(&mut engine, 0, "errantry", "Enchantment - Aura", rules);
    engine.state.players[0].battlefield[2].attached_to = Some("knight".to_string());
    engine.state.active_player = 0;
    ready(&mut engine);
    assert_eq!(power_toughness(&engine, "knight"), (5, 2));
    let attackers = |selected: &[&str]| {
        let selected = selected.iter().map(ToString::to_string).collect();
        engine
            .legal_attacker_actions(&selected)
            .into_iter()
            .filter_map(|action| action.attacker_id)
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(
        attackers(&[]),
        BTreeSet::from(["knight".to_string(), "squire".to_string()])
    );
    assert!(attackers(&["knight"]).is_empty());
    assert!(!attackers(&["squire"]).contains("knight"));
}

#[test]
fn a_creature_attacking_alone_cannot_be_blocked() {
    let rules = parsed_rules(
        "Yuan-Ti Malison",
        "Creature \u{2014} Snake Rogue",
        "{1}{U}",
        "This creature can't be blocked as long as it's attacking alone.\nWhenever this creature deals combat damage to a player, venture into the dungeon. (Enter the first room or advance to the next room.)",
    );
    let mut engine = test_engine(2);
    put_permanent(&mut engine, 0, "malison", "Creature - Snake Rogue", rules);
    put_permanent(&mut engine, 0, "bear", "Creature - Bear", Vec::new());
    put_permanent(&mut engine, 1, "wall", "Creature - Wall", Vec::new());
    ready(&mut engine);
    for (attackers, blockable) in [(vec!["malison"], false), (vec!["malison", "bear"], true)] {
        attack(&mut engine, &attackers);
        let wall = permanent(&engine, "wall").expect("the wall").clone();
        let malison = permanent(&engine, "malison").expect("the attacker").clone();
        assert_eq!(
            engine.can_block(&wall, &malison),
            blockable,
            "{attackers:?}"
        );
    }
}

#[test]
fn the_source_enters_tapped_and_stays_tapped() {
    let rules = parsed_rules(
        "Traxos, Scourge of Kroog",
        "Legendary Artifact Creature \u{2014} Dragon Construct",
        "{4}",
        "Trample\nTraxos enters tapped and doesn't untap during your untap step.\nWhenever you cast a historic spell, untap Traxos. (Artifacts, legendaries, and Sagas are historic.)",
    );
    let mut engine = test_engine(2);
    let mut definition = test_definition("traxos", "Legendary Artifact Creature - Construct");
    definition.rules = rules;
    let mut traxos = test_instance("traxos", definition, "player-0");
    engine
        .apply_enter_replacements(&mut traxos, &mut Wanted::default())
        .expect("it enters");
    assert!(traxos.tapped);
    engine.state.players[0].battlefield.push(traxos);
    put_permanent(&mut engine, 0, "bear", "Creature - Bear", Vec::new());
    ready(&mut engine);
    for (id, held) in [("traxos", true), ("bear", false)] {
        let card = permanent(&engine, id).expect("on the battlefield");
        assert_eq!(
            engine.static_modifier_applies_to("doesNotUntap", card),
            held
        );
    }
}

#[test]
fn an_attacker_counts_the_lands_of_the_player_it_attacks() {
    let rules = parsed_rules(
        "Elturel Survivors",
        "Creature \u{2014} Tiefling Peasant",
        "{3}{R}",
        "As long as this creature is attacking, it gets +X/+0, where X is the number of lands defending player controls.",
    );
    let mut engine = test_engine(2);
    put_permanent(&mut engine, 0, "survivors", "Creature - Tiefling", rules);
    put_permanent(&mut engine, 0, "own-land", "Land", Vec::new());
    for id in ["land-1", "land-2", "land-3"] {
        put_permanent(&mut engine, 1, id, "Land", Vec::new());
    }
    put_permanent(&mut engine, 1, "their-bear", "Creature - Bear", Vec::new());
    ready(&mut engine);
    assert_eq!(power_toughness(&engine, "survivors"), (2, 2));
    attack(&mut engine, &["survivors"]);
    assert_eq!(power_toughness(&engine, "survivors"), (5, 2));
}

#[test]
fn only_the_token_loses_the_legendary_supertype() {
    let rules = parsed_rules(
        "Aeve, Progenitor Ooze",
        "Legendary Creature \u{2014} Ooze",
        "{2}{G}{G}{G}",
        "Aeve isn't legendary if it's a token.\nAeve enters with a +1/+1 counter on it for each other Ooze you control.",
    );
    let mut engine = test_engine(2);
    for id in ["card", "token"] {
        put_permanent(
            &mut engine,
            0,
            id,
            "Legendary Creature - Ooze",
            rules.clone(),
        );
    }
    engine.state.players[0].battlefield[1].definition.is_token = true;
    ready(&mut engine);
    for (id, legendary) in [("card", true), ("token", false)] {
        let ooze = permanent(&engine, id).expect("an Ooze");
        assert_eq!(engine.permanent_is_legendary(ooze), legendary, "{id}");
    }
}

#[test]
fn only_small_creatures_trigger_an_additional_time() {
    let delney = parsed_rules(
        "Delney, Streetwise Lookout",
        "Legendary Creature \u{2014} Human Scout",
        "{2}{W}",
        "If a triggered ability of a creature you control with power 2 or less triggers, that ability triggers an additional time.",
    );
    let watcher = parsed_rules(
        "Quiet Watcher",
        "Creature \u{2014} Bird",
        "{W}",
        "Whenever you cast a spell, you gain 1 life.",
    );
    for (power, gained) in [("2", 2), ("3", 1)] {
        let mut engine = test_engine(2);
        put_permanent(&mut engine, 0, "delney", "Creature - Human", delney.clone());
        put_permanent(
            &mut engine,
            0,
            "watcher",
            "Creature - Bird",
            watcher.clone(),
        );
        engine.state.players[0].battlefield[1].definition.power = Some(power.to_string());
        ready(&mut engine);
        let spell = test_definition("spell", "Instant");
        engine.enqueue_spell_cast_triggers("player-0", &spell, &BTreeMap::new());
        let provider = &mut Wanted::default();
        engine
            .check_state_based_actions_with_provider(Some(&mut *provider))
            .expect("the triggers are placed");
        while !engine.state.stack.is_empty() {
            engine.resolve_top_stack(provider).expect("one resolves");
        }
        assert_eq!(engine.state.players[0].life, 20 + gained, "power {power}");
    }
}

#[test]
fn damage_to_opponents_grows_by_the_counters_on_the_source() {
    let rules = parsed_rules(
        "Fated Firepower",
        "Enchantment",
        "{X}{R}{R}{R}",
        "If a source you control would deal damage to an opponent or a permanent an opponent controls, it deals that much damage plus an amount of damage equal to the number of fire counters on this enchantment instead.",
    );
    let mut engine = test_engine(2);
    put_permanent(&mut engine, 0, "firepower", "Enchantment", rules);
    put_permanent(&mut engine, 0, "bear", "Creature - Bear", Vec::new());
    ready(&mut engine);
    for counters in [0, 4] {
        engine.state.players[0].battlefield[0]
            .counters
            .insert("fire".to_string(), counters);
        for (player, extra) in [("player-1", counters), ("player-0", 0)] {
            let bear = permanent(&engine, "bear").expect("the source").clone();
            let target = TargetRef::Player {
                player_id: player.to_string(),
            };
            let outcome = engine
                .apply_damage_replacements(
                    &DamageEventView {
                        target: &target,
                        source_id: "bear",
                        source_card: Some(&bear),
                        source_controller: Some("player-0"),
                        source_is_spell: false,
                        combat: false,
                    },
                    3,
                    true,
                    &mut OptionalQuantityProvider(None),
                )
                .expect("the replacement applies");
            assert_eq!(outcome.amount, 3 + extra, "{player}");
        }
    }
}

#[test]
fn six_unspent_mana_of_any_type_grant_the_keywords() {
    let rules = parsed_rules(
        "Ozai, the Phoenix King",
        "Legendary Creature \u{2014} Human Noble",
        "{2}{B}{B}{R}{R}",
        "Ozai has flying and indestructible as long as you have six or more unspent mana.",
    );
    let mut engine = test_engine(2);
    put_permanent(&mut engine, 0, "ozai", "Legendary Creature - Human", rules);
    ready(&mut engine);
    for (amount, granted) in [(5, false), (6, true)] {
        engine.state.players[0].mana_pool = (0..amount)
            .map(|index| FloatingMana {
                symbol: if index % 2 == 0 { "R" } else { "C" }.to_string(),
                spend_restriction: None,
            })
            .collect();
        let ozai = permanent(&engine, "ozai").expect("on the battlefield");
        for keyword in ["flying", "indestructible"] {
            assert_eq!(engine.permanent_has_keyword(ozai, keyword), granted);
        }
    }
}

#[test]
fn an_opponents_effect_cannot_make_the_player_sacrifice() {
    let rules = parsed_rules(
        "Tajuru Preserver",
        "Creature \u{2014} Elf Shaman",
        "{1}{G}",
        "Spells and abilities your opponents control can't cause you to sacrifice permanents.",
    );
    let mut engine = test_engine(2);
    put_permanent(&mut engine, 0, "preserver", "Creature - Elf", rules);
    ready(&mut engine);
    for (controller, allowed) in [("player-1", false), ("player-0", true)] {
        let edict = test_instance("edict", test_definition("edict", "Sorcery"), controller);
        let stack_object = stack_for(edict, "spellAbility");
        assert_eq!(
            engine.effect_sacrifice_player_allowed("player-0", &stack_object),
            allowed,
            "{controller}"
        );
    }
}

#[test]
fn a_tapped_permanent_produces_the_multiplied_mana_for_its_controller_only() {
    for (words, factor) in [("twice", 2), ("three times", 3)] {
        let rules = parsed_rules(
            "Mana Reflection",
            "Enchantment",
            "{4}{G}{G}",
            &format!(
                "If you tap a permanent for mana, it produces {words} as much of that mana instead."
            ),
        );
        let mut engine = test_engine(2);
        put_permanent(&mut engine, 0, "reflection", "Enchantment", rules);
        ready(&mut engine);
        assert_eq!(engine.mana_production_factor("player-0"), factor);
        assert_eq!(engine.mana_production_factor("player-1"), 1);
    }
}

fn castable(engine: &GameEngine, id: &str) -> bool {
    engine.legal_priority_actions(0).into_iter().any(|action| {
        action.kind == ActionKind::CastSpell && action.card_instance_id.as_deref() == Some(id)
    })
}

#[test]
fn the_source_is_cast_from_its_graveyard_and_from_exile() {
    let rules = parsed_rules(
        "Squee, the Immortal",
        "Legendary Creature \u{2014} Goblin",
        "{1}{R}{R}",
        "You may cast this card from your graveyard or from exile.",
    );
    for (exile, with_rules) in [(true, true), (false, true), (true, false), (false, false)] {
        let mut engine = test_engine(2);
        engine.state.active_player = 0;
        engine.state.step = GameStep::PrecombatMain;
        let mut definition = test_definition("squee", "Legendary Creature - Goblin");
        if with_rules {
            definition.rules = rules.clone();
        }
        let squee = test_instance("squee", definition, "player-0");
        let player = &mut engine.state.players[0];
        if exile {
            player.exile.push(squee);
        } else {
            player.graveyard.push(squee);
        }
        ready(&mut engine);
        assert_eq!(castable(&engine, "squee"), with_rules, "exile: {exile}");
    }
}

#[test]
fn only_an_equip_ability_that_targets_the_enchanted_creature_costs_less() {
    let aura = parsed_rules(
        "Strong Back",
        "Enchantment \u{2014} Aura",
        "{2}{G}",
        "Enchant creature\nEquip abilities you activate that target enchanted creature cost {3} less to activate.\nAura spells you cast that target enchanted creature cost {3} less to cast.\nEnchanted creature gets +2/+2 for each Aura and Equipment attached to it.",
    );
    let equipment = parsed_rules(
        "Quiet Blade",
        "Artifact \u{2014} Equipment",
        "{1}",
        "Equipped creature gets +1/+0.\nEquip {3}",
    );
    // No mana is available: the equip ability is legal only when the
    // enchanted creature makes it free.
    for (host_controller, legal) in [(0, true), (1, false)] {
        let mut engine = test_engine(2);
        engine.state.active_player = 0;
        engine.state.step = GameStep::PrecombatMain;
        put_permanent(&mut engine, 0, "own", "Creature - Bear", Vec::new());
        put_permanent(&mut engine, 1, "theirs", "Creature - Bear", Vec::new());
        put_permanent(
            &mut engine,
            0,
            "blade",
            "Artifact - Equipment",
            equipment.clone(),
        );
        put_permanent(&mut engine, 0, "back", "Enchantment - Aura", aura.clone());
        let host = if host_controller == 0 {
            "own"
        } else {
            "theirs"
        };
        engine.state.players[0]
            .battlefield
            .last_mut()
            .expect("the Aura")
            .attached_to = Some(host.to_string());
        ready(&mut engine);
        let offered = engine.legal_priority_actions(0).into_iter().any(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some("blade")
        });
        assert_eq!(offered, legal, "{host}");
    }
}

#[test]
fn a_creature_grows_for_each_attachment_of_its_own() {
    // CR 611.3a: `it` is each affected creature, never the source. The
    // attachments of every player count, whoever controls them.
    let rules = parsed_rules(
        "Quiet Armory",
        "Enchantment",
        "{2}{G}",
        "Each creature you control gets +2/+2 for each Aura and Equipment attached to it.",
    );
    let mut engine = test_engine(2);
    put_permanent(&mut engine, 0, "armory", "Enchantment", rules);
    for id in ["dressed", "bare"] {
        put_permanent(&mut engine, 0, id, "Creature - Bear", Vec::new());
    }
    put_permanent(&mut engine, 1, "theirs", "Creature - Bear", Vec::new());
    attach(&mut engine, 0, "blade", "Artifact - Equipment", "dressed");
    attach(&mut engine, 1, "curse", "Enchantment - Aura", "dressed");
    attach(&mut engine, 1, "relic", "Artifact", "dressed");
    attach(&mut engine, 1, "gift", "Enchantment - Aura", "theirs");
    ready(&mut engine);
    assert_eq!(power_toughness(&engine, "dressed"), (6, 6));
    assert_eq!(power_toughness(&engine, "bare"), (2, 2));
    assert_eq!(power_toughness(&engine, "theirs"), (2, 2));
}

/// A player about to cast a spell of `mana_cost` that costs half their lands,
/// and the action that casts it when one is legal.
fn half_lands_cast(
    mana_cost: &str,
    lands: usize,
    land_rules: &[Value],
) -> (GameEngine, Option<LegalAction>) {
    let rules = parsed_rules(
        "Tectonic Split",
        "Enchantment",
        "{4}{G}{G}",
        "As an additional cost to cast this spell, sacrifice half the lands you control, rounded up.\nHexproof\nLands you control have \"{T}: Add three mana of any one color.\"",
    );
    let mut engine = test_engine(2);
    engine.state.active_player = 0;
    engine.state.step = GameStep::PrecombatMain;
    for index in 0..lands {
        let id = format!("land-{index}");
        put_permanent(&mut engine, 0, &id, "Land", land_rules.to_vec());
    }
    put_permanent(&mut engine, 0, "bear", "Creature - Bear", Vec::new());
    let mut definition = test_definition("split", "Enchantment");
    definition.rules = rules;
    definition.mana_cost = mana_cost.to_string();
    engine.state.players[0].hand = vec![test_instance("split", definition, "player-0")];
    ready(&mut engine);
    let action = engine.legal_priority_actions(0).into_iter().find(|action| {
        action.kind == ActionKind::CastSpell && action.card_instance_id.as_deref() == Some("split")
    });
    (engine, action)
}

#[test]
fn casting_sacrifices_half_the_lands_rounded_up() {
    for (lands, sacrificed) in [(0, 0), (1, 1), (3, 2), (4, 2)] {
        let (mut engine, action) = half_lands_cast("{0}", lands, &[]);
        engine
            .apply_priority_action(&action.expect("the lands can pay"), &mut Wanted::default())
            .expect("the spell is cast");
        assert!(permanent(&engine, "bear").is_some());
        assert_eq!(engine.state.players[0].graveyard.len(), sacrificed);
        assert_eq!(
            engine.state.players[0].battlefield.len(),
            lands - sacrificed + 1
        );
    }
}

#[test]
fn the_caster_names_each_sacrificed_land_whatever_their_number() {
    // Half of 24 lands: 2,704,156 sets of 12, every one of them reachable.
    let (mut engine, action) = half_lands_cast("{0}", 24, &[]);
    let wanted = [
        "land-23", "land-1", "land-22", "land-3", "land-21", "land-5", "land-20", "land-7",
        "land-19", "land-9", "land-18", "land-11",
    ];
    let mut provider = Wanted {
        values: wanted.to_vec(),
        requests: 0,
    };
    engine
        .apply_priority_action(&action.expect("the lands can pay"), &mut provider)
        .expect("the spell is cast");
    assert_eq!(provider.requests, 12);
    let buried = engine.state.players[0]
        .graveyard
        .iter()
        .map(|card| card.instance_id.as_str())
        .collect::<BTreeSet<_>>();
    assert_eq!(buried, wanted.into_iter().collect());
}

#[test]
fn the_mana_payment_leaves_the_lands_the_cost_still_takes() {
    // CR 118.3, 601.2f-h: a land sacrificed for mana can't be sacrificed
    // again, and the number was locked before the mana was made.
    let land = parsed_rules(
        "Quiet Vein",
        "Land",
        "",
        "{T}, Sacrifice this land: Add {C}{C}.",
    );
    for (lands, castable) in [(1, false), (2, true)] {
        let (mut engine, action) = half_lands_cast("{2}", lands, &land);
        assert_eq!(action.is_some(), castable, "{lands}");
        if let Some(action) = action {
            engine
                .apply_priority_action(&action, &mut Wanted::default())
                .expect("the spell is cast");
            assert_eq!(engine.state.players[0].graveyard.len(), 2);
        }
    }
}

#[test]
fn the_mana_spent_to_cast_the_source_is_read_through_its_pronoun() {
    // CR 201.5, 601.2h: `her` is the object that has the ability.
    let rules = parsed_rules(
        "Toph, Greatest Earthbender",
        "Legendary Creature \u{2014} Human Warrior Ally",
        "{2}{R}{G}",
        "When Toph enters, earthbend X, where X is the amount of mana spent to cast her.\nLand creatures you control have double strike.",
    );
    let earthbend = rules[0].clone();
    for (was_cast, spent, counters) in [(true, 4, 4), (false, 0, 0)] {
        let mut engine = test_engine(2);
        put_permanent(
            &mut engine,
            0,
            "toph",
            "Legendary Creature - Human",
            rules.clone(),
        );
        put_permanent(&mut engine, 0, "land", "Land", Vec::new());
        let toph = &mut engine.state.players[0].battlefield[0];
        if was_cast {
            toph.flags.insert("wasCast".to_string(), true);
            toph.flags.insert("manaSpentRecorded".to_string(), true);
            for threshold in 1..=spent {
                toph.flags
                    .insert(format!("manaSpent:total:{threshold}"), true);
            }
        }
        let mut stack = stack_for(toph.clone(), "triggeredAbility");
        let target_id = earthbend["declaration"]["decisions"][0]["id"]
            .as_str()
            .expect("the earthbent land is a declared target")
            .to_string();
        stack.targets.insert(
            target_id,
            TargetRef::Permanent {
                instance_id: "land".to_string(),
            },
        );
        execute_effects_at_resolution_start(
            &mut engine,
            &earthbend["effects"],
            &stack,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut Wanted::default(),
        )
        .expect("the earthbend resolves");
        let land = permanent(&engine, "land").expect("the land");
        assert_eq!(
            land.counters.get("+1/+1").copied().unwrap_or(0),
            counters,
            "cast: {was_cast}"
        );
    }
}

/// The mana abilities a permanent has, its own and those given to it.
fn mana_abilities(engine: &GameEngine, id: &str) -> usize {
    let holder = permanent(engine, id).expect("the permanent");
    let programs = engine.admitted_mana_programs(holder);
    programs.expect("the mana abilities are read").len()
}

#[test]
fn a_static_ability_gives_its_own_source_a_mana_ability() {
    // CR 113.3, 604.1: the ability is there while the top card is a land.
    let rules = parsed_rules(
        "Mul Daya Channelers",
        "Creature \u{2014} Elf Druid Shaman",
        "{1}{G}{G}",
        "Play with the top card of your library revealed.\nAs long as the top card of your library is a creature card, this creature gets +3/+3.\nAs long as the top card of your library is a land card, this creature has \"{T}: Add two mana of any one color.\"",
    );
    for (top, given) in [("Land", 1), ("Creature \u{2014} Bear", 0)] {
        let mut engine = test_engine(2);
        put_permanent(
            &mut engine,
            0,
            "channelers",
            "Creature \u{2014} Elf Druid Shaman",
            rules.clone(),
        );
        engine.state.players[0].library = vec![test_instance(
            "top",
            test_definition("top", top),
            "player-0",
        )];
        ready(&mut engine);
        assert_eq!(mana_abilities(&engine, "channelers"), given, "{top}");
    }
}

#[test]
fn a_static_ability_of_the_graveyard_gives_nothing_from_the_battlefield() {
    // CR 113.6b: it functions only in the zone it states.
    let rules = parsed_rules(
        "Riftstone Portal",
        "Land",
        "",
        "{T}: Add {C}.\nAs long as this card is in your graveyard, lands you control have \"{T}: Add {G} or {W}.\"",
    );
    for buried in [false, true] {
        let mut engine = test_engine(2);
        put_permanent(&mut engine, 0, "portal", "Land", rules.clone());
        put_permanent(&mut engine, 0, "land", "Land", Vec::new());
        if buried {
            let portal = engine.state.players[0].battlefield.remove(0);
            engine.state.players[0].graveyard.push(portal);
        }
        ready(&mut engine);
        assert_eq!(
            mana_abilities(&engine, "land"),
            usize::from(buried),
            "buried: {buried}"
        );
    }
}
