//! Played from real Oracle text: a permission of a chosen player about an
//! already declared target (CR 608.2c, 608.2d), a free cast limited by an
//! amount counted as it is offered (CR 608.2g, 608.2h) and the cards each
//! player exiled put back together (CR 101.4, 110.2a).
use super::lot1c_play_support::*;
use super::*;

const VALLEY: &str = "{T}: Add {C}.\n{2}, {T}, Tap an untapped creature you control: Create a Food token.\n{3}, {T}: Choose target permanent you control. Draw a card, then another player of your choice may gain control of that permanent. Activate only as a sorcery.";
const REVELATIONS: &str = "Exile cards from the top of your library until you exile a nonland card. You may cast that card without paying its mana cost if the spell's mana value is less than the number of Mountains you control. If you don't cast that card this way, put it into your hand.";
const LIVING_DEATH: &str = "Each player exiles all creature cards from their graveyard, then sacrifices all creatures they control, then puts all cards they exiled this way onto the battlefield.";

#[test]
fn another_player_may_take_the_permanent_chosen_before_the_draw() {
    for accept in [true, false] {
        let mut engine = table(3);
        let valley = compiled("valley", "Land", "", None, VALLEY);
        engine.state.players[0].battlefield = vec![card_of(valley, 0)];
        engine.state.players[0]
            .battlefield
            .extend(vanilla("gift", "Artifact", 0, 1));
        let library = engine.state.players[0].library.len();
        let mut provider = Offers { accept };
        act(
            &mut engine,
            0,
            "valley",
            |action| {
                is_activation(action)
                    && action
                        .targets
                        .values()
                        .any(|target| matches!(target, TargetRef::Permanent { instance_id } if instance_id == "gift-0"))
            },
            &mut provider,
        );
        settle(&mut engine, &mut provider);
        assert_eq!(engine.state.players[0].library.len(), library - 1);
        let holder = usize::from(accept);
        assert!(ids(&engine.state.players[holder].battlefield).contains(&"gift-0"));
        assert!(ids(&engine.state.players[0].battlefield).contains(&"valley"));
    }
}

#[test]
fn the_exiled_card_is_cast_only_below_the_number_of_mountains() {
    // (Mountains, accept the offer, cast expected): the card costs {2}.
    for (mountains, accept, cast) in [(3, true, true), (3, false, false), (2, true, false)] {
        let mut engine = table(3);
        let revelations = compiled("revelations", "Instant", "{2}{R}", None, REVELATIONS);
        let mut found = test_definition("found", "Creature \u{2014} Bear");
        found.mana_cost = "{2}".to_string();
        engine.state.players[0].hand = vec![card_of(revelations, 0)];
        engine.state.players[0].battlefield =
            vanilla("mountain", "Basic Land \u{2014} Mountain", 0, mountains);
        engine.state.players[0].library = vec![card_of(found, 0)];
        engine.state.players[0]
            .library
            .extend(vanilla("land", "Land", 0, 1));
        let mut provider = Offers { accept };
        act(&mut engine, 0, "revelations", is_cast, &mut provider);
        settle(&mut engine, &mut provider);
        let player = &engine.state.players[0];
        assert_eq!(ids(&player.battlefield).contains(&"found"), cast);
        assert_eq!(ids(&player.hand).contains(&"found"), !cast);
        assert_eq!(ids(&player.exile), vec!["land-0"]);
    }
}

#[test]
fn each_player_swaps_creatures_with_the_creature_cards_of_their_graveyard() {
    let mut engine = table(5);
    let death = compiled("death", "Sorcery", "{3}{B}{B}", None, LIVING_DEATH);
    engine.state.players[0].hand = vec![card_of(death, 0)];
    for (player, prefix) in [(0, "mine"), (1, "theirs")] {
        let state = &mut engine.state.players[player];
        state.battlefield = vanilla(&format!("{prefix}-alive"), "Creature", player, 1);
        state.graveyard = vanilla(&format!("{prefix}-dead"), "Creature", player, 2);
        state
            .graveyard
            .extend(vanilla(&format!("{prefix}-relic"), "Artifact", player, 1));
    }
    play(&mut engine, 0, "death", is_cast);
    let mine = &engine.state.players[0];
    assert_eq!(ids(&mine.battlefield), vec!["mine-dead-0", "mine-dead-1"]);
    assert_eq!(
        ids(&mine.graveyard),
        vec!["death", "mine-alive-0", "mine-relic-0"]
    );
    let theirs = &engine.state.players[1];
    assert_eq!(
        ids(&theirs.battlefield),
        vec!["theirs-dead-0", "theirs-dead-1"]
    );
    assert_eq!(
        ids(&theirs.graveyard),
        vec!["theirs-alive-0", "theirs-relic-0"]
    );
    assert!(mine.exile.is_empty() && theirs.exile.is_empty());
}
