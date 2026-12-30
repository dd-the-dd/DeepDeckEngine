//! Played from real Oracle text: a cast limited by the characteristics of
//! the spell it creates (CR 601.3e) or by the spell that triggered it (CR
//! 603.2), cards of a creature type chosen as the spell resolves (CR 608.2d)
//! and an activation stated of two exact counts (CR 602.5).
use super::lot1c_play_support::*;
use super::*;

const NIVIX: &str = "{T}: Add {C}.\n{2}{U}{R}, {T}: Exile the top card of your library. Until your next turn, you may cast it if it's an instant or sorcery spell.";
const RASHMI: &str = "Whenever you cast your first spell each turn, reveal the top card of your library. You may cast it without paying its mana cost if it's a spell with lesser mana value. If you don't cast it, put it into your hand.";
const POWERBALANCE: &str = "Whenever an opponent casts a spell, you may reveal the top card of your library. If you do, you may cast that card without paying its mana cost if the two spells have the same mana value.";
const SUMMONS: &str = "Choose a creature type. Reveal cards from the top of your library until you reveal X creature cards of the chosen type, where X is the number of creatures you control of that type. Put those cards onto the battlefield, then shuffle the rest of the revealed cards into your library.";
const ANCESTORS: &str = "Choose a creature type. Look at the top six cards of your library. You may reveal any number of cards of the chosen type from among them and put the revealed cards into your hand. Put the rest on the bottom of your library in a random order.";
const BIBLIOPLEX: &str = "{T}: Add {C}.\n{2}, {T}: Look at the top card of your library. If it's an instant or sorcery card, you may reveal it and put it into your hand. If you don't put the card into your hand, you may put it into your graveyard. Activate only if you have exactly zero or seven cards in hand.";

fn costing(id: &str, type_line: &str, mana_cost: &str, player: usize) -> CardInstance {
    let mut definition = test_definition(id, type_line);
    definition.mana_cost = mana_cost.to_string();
    card_of(definition, player)
}

/// Chooses Goblin when a creature type is asked, accepts every offer and
/// takes the largest selection.
struct GoblinCaller;

impl DecisionProvider for GoblinCaller {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let goblin = request.options.iter().position(|action| {
            action
                .decisions
                .values()
                .any(|value| value == &json!(["Goblin"]))
        });
        let offered = request.options.iter().any(|action| {
            action
                .decisions
                .values()
                .any(|value| value == &json!(["Decline"]))
        });
        match goblin {
            Some(index) => Ok(index),
            None if offered => Offers { accept: true }.choose(state, request),
            None => EmeritusDecisionProvider.choose(state, request),
        }
    }
}

#[test]
fn the_exiled_card_is_castable_later_only_as_an_instant_or_sorcery_spell() {
    for (type_line, castable) in [("Instant", true), ("Creature \u{2014} Bear", false)] {
        let mut engine = table(6);
        let nivix = compiled("nivix", "Land", "", None, NIVIX);
        engine.state.players[0].battlefield = vec![card_of(nivix, 0)];
        let top = if castable {
            card_of(
                compiled("top", type_line, "{1}", None, "You gain 1 life."),
                0,
            )
        } else {
            costing("top", type_line, "{1}", 0)
        };
        engine.state.players[0].library = vec![top];
        play(&mut engine, 0, "nivix", is_activation);
        assert_eq!(ids(&engine.state.players[0].exile), vec!["top"]);
        engine.state.priority_player = Some(0);
        assert_eq!(
            offers(&engine, 0, "top").iter().any(is_cast),
            castable,
            "{type_line}"
        );
        // The window ends as the next turn of its player begins.
        engine.state.turn_number += 2;
        assert!(offers(&engine, 0, "top").is_empty());
    }
}

#[test]
fn the_revealed_card_is_cast_only_below_the_triggering_spell() {
    // The triggering spell costs {3}.
    for (cost, cast) in [("{2}", true), ("{3}", false)] {
        let mut engine = table(3);
        let rashmi = compiled(
            "rashmi",
            "Legendary Creature \u{2014} Elf Druid",
            "{2}{G}{U}",
            Some(("2", "4")),
            RASHMI,
        );
        engine.state.players[0].battlefield = vec![card_of(rashmi, 0)];
        engine.state.players[0].hand = vec![costing("first", "Creature \u{2014} Bear", "{3}", 0)];
        engine.state.players[0].library = vec![costing("top", "Creature \u{2014} Bear", cost, 0)];
        let mut provider = Offers { accept: true };
        act(&mut engine, 0, "first", is_cast, &mut provider);
        settle(&mut engine, &mut provider);
        let player = &engine.state.players[0];
        assert_eq!(ids(&player.battlefield).contains(&"top"), cast, "{cost}");
        assert_eq!(ids(&player.hand).contains(&"top"), !cast, "{cost}");
        assert!(ids(&player.battlefield).contains(&"first"));
    }
}

#[test]
fn the_revealed_card_is_cast_only_with_the_mana_value_of_the_opposing_spell() {
    for (cost, cast) in [("{3}", true), ("{2}", false)] {
        let mut engine = table(3);
        let balance = compiled("balance", "Enchantment", "{R}{R}", None, POWERBALANCE);
        engine.state.players[1].battlefield = vec![card_of(balance, 1)];
        engine.state.players[1].library = vec![costing("top", "Creature \u{2014} Bear", cost, 1)];
        engine.state.players[0].hand = vec![costing("theirs", "Creature \u{2014} Bear", "{3}", 0)];
        let mut provider = Offers { accept: true };
        act(&mut engine, 0, "theirs", is_cast, &mut provider);
        settle(&mut engine, &mut provider);
        let player = &engine.state.players[1];
        assert_eq!(ids(&player.battlefield).contains(&"top"), cast, "{cost}");
        assert_eq!(player.library.is_empty(), cast, "it stays where it was");
    }
}

#[test]
fn as_many_creatures_of_the_chosen_type_are_revealed_as_are_controlled() {
    let mut engine = table(7);
    let summons = compiled("summons", "Instant", "{5}{G}{G}", None, SUMMONS);
    engine.state.players[0].hand = vec![card_of(summons, 0)];
    engine.state.players[0].battlefield = vanilla("camp", "Creature \u{2014} Goblin", 0, 2);
    // From the top: a bear, a goblin, a goblin sorcery, a goblin, a goblin.
    engine.state.players[0].library = vec![
        costing("goblin-c", "Creature \u{2014} Goblin", "{1}", 0),
        costing("goblin-b", "Creature \u{2014} Goblin", "{1}", 0),
        costing("rite", "Kindred Sorcery \u{2014} Goblin", "{1}", 0),
        costing("goblin-a", "Creature \u{2014} Goblin", "{1}", 0),
        costing("bear", "Creature \u{2014} Bear", "{1}", 0),
    ];
    act(&mut engine, 0, "summons", is_cast, &mut GoblinCaller);
    settle(&mut engine, &mut GoblinCaller);
    let player = &engine.state.players[0];
    assert_eq!(
        ids(&player.battlefield),
        vec!["camp-0", "camp-1", "goblin-a", "goblin-b"]
    );
    assert_eq!(ids(&player.library), vec!["bear", "goblin-c", "rite"]);
}

#[test]
fn every_card_of_the_chosen_type_among_the_six_goes_to_the_hand() {
    let mut engine = table(3);
    let ancestors = compiled("ancestors", "Instant", "{2}{G}", None, ANCESTORS);
    engine.state.players[0].hand = vec![card_of(ancestors, 0)];
    engine.state.players[0].library = vanilla("deep", "Creature \u{2014} Goblin", 0, 1);
    engine.state.players[0]
        .library
        .extend(vanilla("bear", "Creature \u{2014} Bear", 0, 4));
    engine.state.players[0]
        .library
        .extend(vanilla("goblin", "Creature \u{2014} Goblin", 0, 2));
    act(&mut engine, 0, "ancestors", is_cast, &mut GoblinCaller);
    settle(&mut engine, &mut GoblinCaller);
    let player = &engine.state.players[0];
    assert_eq!(ids(&player.hand), vec!["goblin-0", "goblin-1"]);
    assert_eq!(player.library.len(), 5);
    assert_eq!(player.library[4].instance_id, "deep-0", "the rest is below");
}

#[test]
fn the_ability_is_activated_with_none_or_seven_cards_in_hand() {
    for held in [0, 1, 6, 7, 8] {
        let mut engine = table(2);
        let biblioplex = compiled("biblioplex", "Land", "", None, BIBLIOPLEX);
        engine.state.players[0].battlefield = vec![card_of(biblioplex, 0)];
        engine.state.players[0].hand = vanilla("held", "Artifact", 0, held);
        engine.state.players[0].library = vec![costing("top", "Instant", "{1}", 0)];
        admit(&mut engine);
        let offered = offers(&engine, 0, "biblioplex").iter().any(is_activation);
        assert_eq!(offered, [0, 7].contains(&held), "{held}");
        if held == 0 {
            let mut provider = Offers { accept: true };
            act(&mut engine, 0, "biblioplex", is_activation, &mut provider);
            settle(&mut engine, &mut provider);
            assert_eq!(ids(&engine.state.players[0].hand), vec!["top"]);
        }
    }
}

/// The number of matching cards that ends the reveal is stated after the
/// query (CR 107.1), here by the sacrifice of the same resolution.
#[test]
fn as_many_zombies_enter_as_were_sacrificed() {
    let mut engine = table(2);
    let laboratory = compiled(
        "laboratory",
        "Sorcery",
        "{X}{U}{U}",
        None,
        "Sacrifice X Zombies, then reveal cards from the top of your library until you reveal a number of Zombie creature cards equal to the number of Zombies sacrificed this way. Put those cards onto the battlefield and the rest on the bottom of your library in a random order.",
    );
    let zombie = "Creature \u{2014} Zombie";
    engine.state.players[0].battlefield = vanilla("old", zombie, 0, 2);
    let mut library = vanilla("deep", zombie, 0, 1);
    library.extend(vanilla("new", zombie, 0, 2));
    library.extend(vanilla("relic", "Artifact", 0, 1));
    engine.state.players[0].library = library;
    engine.state.players[0].hand = vec![card_of(laboratory, 0)];
    play(&mut engine, 0, "laboratory", |action| {
        is_cast(action) && action.decisions.get("xValue") == Some(&json!(2))
    });
    let player = &engine.state.players[0];
    assert_eq!(ids(&player.battlefield), vec!["new-0", "new-1"]);
    assert_eq!(ids(&player.library), vec!["deep-0", "relic-0"]);
    assert_eq!(player.library[1].instance_id, "deep-0", "relic goes below");
}
