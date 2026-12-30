//! Real Oracle text -> IR -> engine: which permanents have a mana ability a
//! static ability gives, when its source gives it to itself (CR 113.3, 604.1)
//! or gives it from the graveyard (CR 113.6b).
use super::parsed_card_support::{parsed_rules, permanent, put_permanent};
use super::*;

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
