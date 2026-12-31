//! What the first pass of the race proves: a line is lost only once my blocks and what I can still cast in their turn are read.

use crate::{Match, Printed, asked, at};
use deepdeck_agent_v5::race::read::{Deck, Reader};
use deepdeck_agent_v5::race::search::decide;
use deepdeck_agent_v5::search::comparator::observed_marking;
use deepdeck_net::{Ir, Map, Marking, Sym};
use serde_json::{Value, json};

const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");
const JOLT: Printed = (
    "Quick Jolt",
    "Instant",
    "{R}",
    "",
    "Quick Jolt deals 3 damage to any target.",
);
const OGRE: Printed = ("Hill Brute", "Creature — Ogre", "{2}{R}", "3/3", "");
const WALL: Printed = ("Old Rampart", "Creature — Wall", "{2}", "0/4", "Defender");

/// The race read from my main phase: a creature of theirs attacks for all my life next turn.
fn read_at(cards: &Match, there: &[Value], hand: &[Value]) -> Ir {
    let net = cards.net();
    let library: Vec<Value> = vec![at("Mountain", json!({})); 12];
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 3, "battlefield": there, "hand": hand, "library": library.clone()},
        {"playerId": "opponent", "life": 20, "battlefield": [at("Hill Brute", json!({}))], "library": library.clone()},
    ]});
    let mut found: Option<Marking> = None;
    cards.play(&position, |state, request| {
        let raw = &asked(state, request).game.raw;
        found = Some(observed_marking(&net, raw, "me", None));
        None
    });
    let mut start = found.expect("a decision");
    start.set(Sym::new("lib:me:Mountain"), 12.0);
    let decks = cards.lists().map(|list| {
        let names = list.iter().map(|c| Sym::from(c.get("name").py_str()));
        Deck {
            counts: names.map(|n| (n, 20)).collect::<Map<Sym, i64>>(),
            cards: list,
            lines: None,
        }
    });
    let reader = Reader::new(net.clone(), "me".into(), [&decks[0], &decks[1]]);
    decide(&net, &reader, &start, 2, 40.0, 12_000)
}

/// The proven ceiling of each move, by what its name holds.
fn ceiling(read: &Ir, holds: &[&str]) -> Vec<f64> {
    let moves = read.get("moves").items().iter();
    let named = moves.filter(|m| {
        let name = m.get("move").text();
        holds.iter().all(|part| name.contains(part))
    });
    named
        .map(|m| m.get("sure").items()[1].num().expect("a number"))
        .collect()
}

#[test]
fn only_the_moves_that_leave_no_answer_are_proven_lost() {
    let cards = Match::new(&[MOUNTAIN, JOLT, WALL], &[MOUNTAIN, OGRE]);
    let hand = [at("Quick Jolt", json!({}))];
    let read = read_at(&cards, &[at("Mountain", json!({}))], &hand);
    let all = read.json(false);
    // at the creature now, or kept for its attack: I live
    assert_eq!(ceiling(&read, &["pass"]), [1.0], "{all}");
    assert_eq!(ceiling(&read, &["Hill Brute"]), [1.0], "{all}");
    // at its player: it attacks and I am dead
    let spent = ceiling(&read, &["Quick Jolt"]);
    assert_eq!(
        spent.iter().filter(|c| **c == 0.0).count(),
        spent.len() - 1,
        "{all}"
    );
    assert!(spent.len() > 1, "{all}");
}

#[test]
fn a_block_keeps_a_line_alive_and_nothing_at_all_loses_it() {
    let cards = Match::new(&[MOUNTAIN, JOLT, WALL], &[MOUNTAIN, OGRE]);
    // (a land to play, so that there is something to decide)
    let land = [at("Mountain", json!({}))];
    let blocked = read_at(&cards, &[at("Old Rampart", json!({}))], &land);
    assert_eq!(
        ceiling(&blocked, &["pass"]),
        [1.0],
        "{}",
        blocked.json(false)
    );
    let lost = read_at(&cards, &[at("Mountain", json!({}))], &land);
    let of = lost.get("sure").items().to_vec();
    assert_eq!(of[1].num(), Some(0.0), "{}", lost.json(false));
    // and it was closed by the first pass, nothing of the hidden hand dealt
    let first = lost.get("passes").items()[0].clone();
    assert_eq!(
        first.get("waiting").num(),
        Some(0.0),
        "{}",
        first.json(false)
    );
}
