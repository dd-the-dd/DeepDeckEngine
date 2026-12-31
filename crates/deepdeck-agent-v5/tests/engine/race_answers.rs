//! What the first pass of the race proves: a line is lost only once my blocks and what I can still cast in their turn are read.

use crate::{Match, Printed, asked, at};
use deepdeck_agent_v5::race::game::weigh;
use deepdeck_agent_v5::race::read::{Deck, Reader};
use deepdeck_agent_v5::race::search::decide;
use deepdeck_agent_v5::search::comparator::observed_marking;
use deepdeck_net::{Ir, Live, Map, Marking, Sym, sym};
use serde_json::{Value, json};
use std::rc::Rc;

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

/// My decision at this position of the Engine, my library named, and what reads it.
fn asked_at(
    cards: &Match,
    position: &Value,
    library: &[(&str, f64)],
) -> (Rc<Live>, Reader, Marking) {
    let net = cards.net();
    let mut found: Option<Marking> = None;
    cards.play(position, |state, request| {
        let raw = &asked(state, request).game.raw;
        found = Some(observed_marking(&net, raw, "me", None));
        None
    });
    let mut start = found.expect("a decision");
    for (name, n) in library {
        start.set(sym!("lib:me:{name}"), *n);
    }
    let decks = cards.lists().map(|list| {
        let names = list.iter().map(|c| Sym::from(c.get("name").py_str()));
        Deck {
            counts: names.map(|n| (n, 20)).collect::<Map<Sym, i64>>(),
            cards: list,
            lines: None,
        }
    });
    let reader = Reader::new(net.clone(), "me".into(), [&decks[0], &decks[1]]);
    (net, reader, start)
}

/// The race read from my main phase: a creature of theirs attacks for all my life next turn.
fn read_at(cards: &Match, there: &[Value], hand: &[Value]) -> Ir {
    let library: Vec<Value> = vec![at("Mountain", json!({})); 12];
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 3, "battlefield": there, "hand": hand, "library": library.clone()},
        {"playerId": "opponent", "life": 20, "battlefield": [at("Hill Brute", json!({}))], "library": library.clone()},
    ]});
    let (net, reader, start) = asked_at(cards, &position, &[("Mountain", 12.0)]);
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
    // and the first pass was enough
    let first = lost.get("passes").items()[0].clone();
    let closed = ceiling(&first, &[""]);
    assert!(
        !closed.is_empty() && closed.iter().all(|c| *c == 0.0),
        "{}",
        first.json(false)
    );
}

/// Moonshadow's text, a land that goes to the graveyard for next to nothing, and damage at any time.
const SHADE: Printed = (
    "Paling Shade",
    "Creature — Elemental",
    "{B}",
    "7/7",
    "This creature enters with six -1/-1 counters on it.\nWhenever one or more permanent cards are put into your graveyard from anywhere while this creature has a -1/-1 counter on it, remove a -1/-1 counter from this creature.",
);
const QUARRY: Printed = (
    "Spent Quarry",
    "Land",
    "",
    "",
    "{T}, Sacrifice this land: You gain 1 life.",
);
const DART: Printed = (
    "Iron Dart",
    "Instant",
    "{R}",
    "",
    "Iron Dart deals 3 damage to target creature.",
);
const HAWK: Printed = (
    "Cinder Hawk",
    "Creature — Bird",
    "{R}{R}",
    "3/1",
    "Flying, haste",
);

#[test]
fn an_answer_they_do_not_see_is_worth_more_kept_until_they_have_spent() {
    // the Shade is a 3/3 and one land away from being a 4/4: the Dart now fails, for they answer it with that land. Kept, it
    // kills the Shade once the land is spent, before it has grown. They spend it because I seldom hold the Dart; when they see
    // it they wait, and I need a Hawk
    let cards = Match::new(&[MOUNTAIN, DART, HAWK], &[MOUNTAIN, SHADE, QUARRY]);
    let mine: Vec<Value> = [("Cinder Hawk", 6), ("Mountain", 3), ("Iron Dart", 1)]
        .iter()
        .flat_map(|(name, n)| vec![at(name, json!({})); *n])
        .collect();
    let theirs = vec![at("Mountain", json!({})); 12];
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 4, "hand": [at("Iron Dart", json!({}))], "library": mine,
         "battlefield": [at("Mountain", json!({})), at("Mountain", json!({})), at("Cinder Hawk", json!({}))]},
        {"playerId": "opponent", "life": 9, "library": theirs,
         "battlefield": [at("Paling Shade", json!({"counters": {"-1/-1": 4}})), at("Spent Quarry", json!({}))]},
    ]});
    let library = [("Cinder Hawk", 6.0), ("Mountain", 3.0), ("Iron Dart", 1.0)];
    let (net, reader, start) = asked_at(&cards, &position, &library);
    let read = |alone| weigh(&net, &reader, &start, 2, 40.0, 8_000, alone);
    let (kept, seen) = (read(false), read(true));
    let value = |of: &Ir, part: &str| {
        let moves = of.get("moves").items().iter();
        let mut named = moves.filter(|m| m.get("move").text().contains(part));
        named
            .next()
            .and_then(|m| m.get("value").num())
            .expect("the move")
    };
    let all = format!("{}\n{}", kept.json(false), seen.json(false));
    assert!(
        value(&kept, "pass") > value(&kept, "Paling Shade") + 0.2,
        "{all}"
    );
    assert!(value(&kept, "pass") > value(&seen, "pass") + 0.1, "{all}");
}
