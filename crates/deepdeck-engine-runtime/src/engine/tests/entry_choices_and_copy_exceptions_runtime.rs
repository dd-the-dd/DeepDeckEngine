//! Real Oracle text -> IR -> engine behavior of choices read by the same
//! entry (CR 614.12), counters an entry adds (CR 614.1c, 122.6), and copies
//! whose exceptions add counters, colors or an ability that names the copy
//! (CR 707.9b, 707.9d, 105.3).
use super::parsed_card_support::{Wanted, parsed_rules, permanent, put_permanent, stack_for};
use super::*;

fn wanted(values: &[&'static str]) -> Wanted {
    Wanted {
        values: values.to_vec(),
        requests: 0,
    }
}

fn enter(
    engine: &mut GameEngine,
    id: &str,
    type_line: &str,
    rules: Vec<Value>,
    choices: &[&'static str],
) -> CardInstance {
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let mut definition = test_definition(id, type_line);
    definition.rules = rules;
    let mut card = test_instance(id, definition, "player-0");
    engine
        .apply_enter_replacements(&mut card, &mut wanted(choices))
        .expect("the entry replacement applies");
    card
}

#[test]
fn the_entry_counts_the_creatures_of_the_type_it_chooses() {
    let rules = parsed_rules(
        "Banner of Kinship",
        "Artifact",
        "{5}",
        "As this artifact enters, choose a creature type. This artifact enters with a fellowship counter on it for each creature you control of the chosen type.\nCreatures you control of the chosen type get +1/+1 for each fellowship counter on this artifact.",
    );
    let mut engine = test_engine(2);
    for (player, id, type_line) in [
        (0, "elf-1", "Creature - Elf"),
        (0, "elf-2", "Creature - Elf Druid"),
        (0, "bear", "Creature - Bear"),
        (1, "their-elf", "Creature - Elf"),
    ] {
        put_permanent(&mut engine, player, id, type_line, Vec::new());
    }
    let banner = enter(&mut engine, "banner", "Artifact", rules, &["Elf"]);
    assert_eq!(banner.counters.get("fellowship"), Some(&2));
    engine.state.players[0].battlefield.push(banner);
    for (id, bonus) in [("elf-1", 2), ("bear", 0), ("their-elf", 0)] {
        let card = permanent(&engine, id).expect("on the battlefield").clone();
        assert_eq!(engine.static_power_toughness_bonus(&card), (bonus, bonus));
    }
}

#[test]
fn the_chosen_card_type_leaves_out_the_excluded_types_and_is_read_as_one() {
    let rules = parsed_rules(
        "Stenn, Paranoid Partisan",
        "Legendary Creature \u{2014} Human Wizard",
        "{W}{U}",
        "As Stenn enters, choose a card type other than creature or land.\nSpells you cast of the chosen type cost {1} less to cast.",
    );
    let options = rules[0]["decisions"][0]["options"]
        .as_array()
        .expect("the offered card types")
        .clone();
    assert!(options.contains(&json!("Instant")));
    assert!(!options.contains(&json!("Creature")) && !options.contains(&json!("Land")));
    let mut engine = test_engine(2);
    let stenn = enter(
        &mut engine,
        "stenn",
        "Legendary Creature - Human",
        rules,
        &["Instant"],
    );
    let reduction = stenn.definition.rules[1].to_string();
    assert!(
        reduction.contains("\"cardTypeContains\"") && reduction.contains("\"Instant\""),
        "{reduction}"
    );
    assert!(!reduction.contains("chosenCardType"), "{reduction}");
}

#[test]
fn the_added_counters_are_one_more_than_the_other_creatures() {
    let rules = parsed_rules(
        "Sheriff of Safe Passage",
        "Creature \u{2014} Human Knight",
        "{2}{W}",
        "This creature enters with a +1/+1 counter on it plus an additional +1/+1 counter on it for each other creature you control.",
    );
    for others in 0..3 {
        let mut engine = test_engine(2);
        for index in 0..others {
            put_permanent(
                &mut engine,
                0,
                &format!("bear-{index}"),
                "Creature - Bear",
                Vec::new(),
            );
        }
        let sheriff = enter(
            &mut engine,
            "sheriff",
            "Creature - Human",
            rules.clone(),
            &[],
        );
        assert_eq!(sheriff.counters.get("+1/+1"), Some(&(others + 1)));
    }
}

#[test]
fn the_copy_enters_with_the_counter_of_its_card_type() {
    let rules = parsed_rules(
        "Spark Double",
        "Creature \u{2014} Illusion",
        "{3}{U}",
        "You may have this creature enter as a copy of a creature or planeswalker you control, except it enters with an additional +1/+1 counter on it if it's a creature, it enters with an additional loyalty counter on it if it's a planeswalker, and it isn't legendary.",
    );
    let mut engine = test_engine(2);
    put_permanent(
        &mut engine,
        0,
        "hero",
        "Legendary Creature - Elf",
        Vec::new(),
    );
    put_permanent(
        &mut engine,
        0,
        "walker",
        "Legendary Planeswalker - Koth",
        vec![json!({ "startingLoyalty": { "kind": "integer", "value": 3 } })],
    );
    for (copied, kind, count, other) in [
        ("hero", "+1/+1", 1, "loyalty"),
        ("walker", "loyalty", 4, "+1/+1"),
    ] {
        let double = enter(
            &mut engine,
            "double",
            "Creature - Illusion",
            rules.clone(),
            &[copied],
        );
        assert_eq!(double.definition.name, copied);
        assert_eq!(double.counters.get(kind), Some(&count), "{copied}");
        assert_eq!(double.counters.get(other), None, "{copied}");
        assert!(!double.definition.type_line.contains("Legendary"));
    }
}

#[test]
fn the_ability_a_copy_gains_names_the_copy_itself() {
    let rules = parsed_rules(
        "Sakashima the Impostor",
        "Legendary Creature \u{2014} Human Rogue",
        "{2}{U}{U}",
        "You may have Sakashima the Impostor enter as a copy of any creature on the battlefield, except its name is Sakashima the Impostor, it's legendary in addition to its other types, and it has \"{2}{U}{U}: Return Sakashima the Impostor to its owner's hand at the beginning of the next end step.\"",
    );
    let mut engine = test_engine(2);
    put_permanent(&mut engine, 1, "ox", "Creature - Ox", Vec::new());
    let copy = enter(
        &mut engine,
        "sakashima",
        "Legendary Creature - Human Rogue",
        rules,
        &["ox"],
    );
    assert_eq!(copy.definition.name, "Sakashima the Impostor");
    assert!(copy.definition.type_line.contains("Legendary"));
    assert!(copy.definition.type_line.contains("Ox"));
    let gained = copy
        .definition
        .rules
        .iter()
        .find(|rule| value_kind(rule) == Some("activatedAbility"))
        .expect("the gained ability");
    assert!(rule_is_executable(gained), "{gained:#}");
}

/// The token the activated ability of `oracle` makes of a green creature.
fn copied_token(name: &str, type_line: &str, cost: &str, oracle: &str) -> CardInstance {
    let rules = parsed_rules(name, type_line, cost, oracle);
    let copy = rules
        .iter()
        .find(|rule| {
            value_kind(rule) == Some("activatedAbility")
                && rule["effects"].to_string().contains("createTokens")
        })
        .expect("the copying ability")
        .clone();
    let mut engine = test_engine(2);
    // The mana cost is one of the copied values: it belongs to the card.
    let mut bear = test_definition("bear", "Creature - Bear");
    bear.mana_cost = "{G}".to_string();
    let bear = test_instance("bear", bear, "player-0");
    engine.state.players[0].battlefield.push(bear);
    put_permanent(&mut engine, 0, "source", type_line, rules);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    let source = permanent(&engine, "source").expect("the source").clone();
    let mut stack = stack_for(source, "activatedAbility");
    let target_id = copy["declaration"]["decisions"][0]["id"]
        .as_str()
        .expect("one declared target")
        .to_string();
    stack.targets.insert(
        target_id,
        TargetRef::Permanent {
            instance_id: "bear".to_string(),
        },
    );
    execute_effects_at_resolution_start(
        &mut engine,
        &copy["effects"],
        &stack,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut Wanted::default(),
    )
    .expect("the copy is created");
    engine.state.players[0]
        .battlefield
        .iter()
        .find(|card| card.definition.is_token)
        .expect("the token")
        .clone()
}

#[test]
fn the_copied_token_enters_with_the_additional_counter() {
    let token = copied_token(
        "Littjara Mirrorlake",
        "Land",
        "",
        "This land enters tapped.\n{T}: Add {U}.\n{2}{G}{G}{U}, {T}, Sacrifice this land: Create a token that's a copy of target creature you control, except it enters with an additional +1/+1 counter on it. Activate only as a sorcery.",
    );
    assert_eq!(token.definition.name, "bear");
    assert_eq!(token.counters.get("+1/+1"), Some(&1));
}

#[test]
fn the_copied_token_keeps_its_colors_and_types_beside_the_added_ones() {
    let token = copied_token(
        "The Jolly Balloon Man",
        "Legendary Creature \u{2014} Human Clown",
        "{1}{R}{W}",
        "Haste\n{1}, {T}: Create a token that's a copy of another target creature you control, except it's a 1/1 red Balloon creature in addition to its other colors and types and it has flying and haste. Sacrifice it at the beginning of the next end step. Activate only as a sorcery.",
    );
    assert_eq!(
        card_color_symbols(&token.definition),
        ["G", "R"].map(str::to_string).into_iter().collect()
    );
    assert!(token.definition.type_line.contains("Bear"));
    assert!(token.definition.type_line.contains("Balloon"));
    assert_eq!(token.definition.power.as_deref(), Some("1"));
    assert_eq!(token.definition.toughness.as_deref(), Some("1"));
    for keyword in ["flying", "haste"] {
        assert!(has_keyword(&token.definition, keyword), "{keyword}");
    }
}

#[test]
fn only_a_spell_of_the_chosen_type_is_cast_from_the_library() {
    let rules = parsed_rules(
        "Realmwalker",
        "Creature \u{2014} Shapeshifter",
        "{2}{G}",
        "Changeling (This card is every creature type.)\nAs this creature enters, choose a creature type.\nYou may look at the top card of your library any time.\nYou may cast creature spells of the chosen type from the top of your library.",
    );
    for (top, type_line, castable) in [
        ("elf", "Creature - Elf", true),
        ("bear", "Creature - Bear", false),
    ] {
        let mut engine = test_engine(2);
        engine.state.active_player = 0;
        engine.state.step = GameStep::PrecombatMain;
        let walker = enter(
            &mut engine,
            "walker",
            "Creature - Shapeshifter",
            rules.clone(),
            &["Elf"],
        );
        engine.state.players[0].battlefield.push(walker);
        engine.state.players[0].library.push(test_instance(
            top,
            test_definition(top, type_line),
            "player-0",
        ));
        engine
            .admit_explicit_test_fixture_objects()
            .expect("fixture objects are admitted");
        let offered = engine.legal_priority_actions(0).into_iter().any(|action| {
            action.kind == ActionKind::CastSpell && action.card_instance_id.as_deref() == Some(top)
        });
        assert_eq!(offered, castable, "{top}");
    }
}
