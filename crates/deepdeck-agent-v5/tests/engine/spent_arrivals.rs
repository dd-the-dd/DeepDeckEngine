//! A creature that fetched a card as it entered fetches nothing more while it stays: the line that wants that card in the
//! graveyard waits for it.

use crate::swap_loop::{LENS, MOUNTAIN, PRESS, SWAPPER};
use crate::{Printed, compiled, read};
use deepdeck_agent_v5::deck::deck_lines::{DeckLines, Seen};
use deepdeck_net::{Ir, Map, Sym};

const SEEKER: Printed = (
    "Careful Seeker",
    "Creature — Goblin",
    "{R}",
    "1/1",
    "When this creature enters, you may search your library for an artifact card, put it into your graveyard, then shuffle.",
);

/// How likely the loop of the swapper is to be there next turn, with these cards in play and these in the graveyard.
fn loop_ready(play: &[Printed], graveyard: &[Printed]) -> f64 {
    let cards = [SEEKER, SWAPPER, LENS, PRESS, MOUNTAIN];
    let deck: Vec<Ir> = cards
        .iter()
        .map(|card| {
            let card = read(&compiled(*card));
            card.with("quantity", 4_i64).with("section", "main")
        })
        .collect();
    let lines = DeckLines::of_deck(&deck, 100, 60.0, &|| 0.0);
    let counts = |cards: &[Printed], n: i64| -> Map<Sym, i64> {
        cards.iter().map(|card| (Sym::new(card.0), n)).collect()
    };
    let seen = Seen {
        play: counts(play, 1),
        graveyard: counts(graveyard, 1),
        library: counts(&cards, 3),
        unseen: 50,
        mana: 3,
        ..Seen::default()
    };
    let loops = lines.lines.iter().enumerate();
    loops
        .filter(|(_, line)| line.family == *"loop")
        .map(|(i, _)| lines.assembled(i, &seen)[1])
        .reduce(f64::max)
        .expect("the loop is a line of the deck")
}

#[test]
fn a_creature_in_play_has_fetched_what_it_fetches_on_entering() {
    let there = [SWAPPER, LENS, SEEKER];
    assert_eq!(loop_ready(&there, &[PRESS]), 1.0);
    let missing = loop_ready(&there, &[]);
    assert!(missing > 0.0 && missing < 0.5, "{missing}");
}
