//! A win of this turn, looked for to its end: what it is worth against an answer, and what looking for it costs.

use crate::{Match, Printed, answer, at, nothing};
use deepdeck_engine_runtime::engine::{ActionKind, DecisionKind};
use deepdeck_net::{Map, Sym};
use serde_json::{Value, json};
use std::cell::Cell;
use std::io::Write;
use std::time::Instant;

const RITUAL: Printed = ("Dark Ritual", "Instant", "{B}", "", "Add {B}{B}{B}.");
const DRAIN: Printed = (
    "Last Drain",
    "Sorcery",
    "{3}{B}{B}",
    "",
    "Each opponent loses 6 life.",
);
const NEST: Printed = (
    "Bone Nest",
    "Artifact",
    "{2}",
    "",
    "{2}{B}, {T}: Create a 0/8 black Wall creature token with defender.",
);
const READ: Printed = ("Read Bones", "Sorcery", "{1}{B}", "", "Draw two cards.");
const COUNTER: Printed = (
    "Counterspell",
    "Instant",
    "{U}{U}",
    "",
    "Counter target spell.",
);
const OGRE: Printed = ("Plain Ogre", "Creature — Ogre", "{3}{B}", "4/4", "");
const BEAR: Printed = ("Plain Bear", "Creature — Bear", "{1}{B}", "2/2", "");
const SHOCK: Printed = (
    "Shock",
    "Instant",
    "{B}",
    "",
    "Shock deals 2 damage to any target.",
);
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");

fn row(cards: &[(&str, usize)]) -> Vec<Value> {
    let each = |(name, n): &(&str, usize)| vec![at(name, json!({})); *n];
    cards.iter().flat_map(each).collect()
}

/// Three Swamps, a ritual and what takes the opponent's last six; or the Wall that stops the Ogre, which kills me next turn.
/// `held`: a Counterspell is in their hand, and they use it.
fn race(held: bool) -> (Match, Value) {
    let cards = Match::new(&[RITUAL, DRAIN, NEST, SWAMP], &[COUNTER, OGRE, ISLAND]);
    let hand: &[(&str, usize)] = if held { &[(COUNTER.0, 1)] } else { &[] };
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 4, "hand": row(&[(RITUAL.0, 1), (DRAIN.0, 1)]), "battlefield": row(&[(NEST.0, 1), (SWAMP.0, 3)]),
         "library": row(&[(SWAMP.0, 12)])},
        {"playerId": "opponent", "life": 6, "hand": row(hand), "battlefield": row(&[(OGRE.0, 1), (ISLAND.0, 2)]),
         "library": row(&[(ISLAND.0, 12)])}
    ]});
    (cards, there)
}

/// Who has won after their turn, and what I did: by these labels, one at a time, or as v5 plays.
fn played(held: bool, script: Option<&[&str]>) -> (Option<String>, Vec<String>) {
    let (cards, there) = race(held);
    let agent = cards.knowing_agent(); // (a card it has no reason to believe in cannot be feared)
    let mut did = vec![];
    let mut next = 0;
    let won = cards.outcome_in(&there, 2, |state, request| {
        let of = |kind: ActionKind| request.options.iter().position(|o| o.kind == kind);
        if request.player_id == "opponent" {
            let counter = request
                .options
                .iter()
                .position(|o| o.label.starts_with("Cast Counterspell"));
            let drained = state.stack.iter().any(|on| {
                serde_json::to_string(on)
                    .expect("plain data")
                    .contains(DRAIN.0)
            });
            return counter
                .filter(|_| drained)
                .or(of(ActionKind::DeclareAttacker))
                .unwrap_or_else(|| nothing(request));
        }
        let taken = match script {
            None => answer(&agent, state, request),
            Some(labels) => {
                let named = labels.get(next).and_then(|label| {
                    request.options.iter().position(|o| {
                        o.label.starts_with(label) && state.stack.is_empty()
                            || o.kind == ActionKind::DeclareBlocker
                    })
                });
                let named = named.or(of(ActionKind::DeclareBlocker));
                next += usize::from(named.is_some() && request.kind == DecisionKind::Priority);
                named.unwrap_or_else(|| nothing(request))
            }
        };
        let label = &request.options[taken].label;
        if taken != nothing(request) {
            did.push(format!("{label} {:?}", agent.explanation.borrow()));
        }
        taken
    });
    (won, did)
}

const GOES: [&str; 2] = ["Cast Dark Ritual", "Cast Last Drain"];
const STAYS: [&str; 1] = ["Activate Bone Nest"];

/// The Engine: against the Counterspell, going for it loses and the Wall holds; without it, going wins.
#[test]
fn the_engine_tells_when_to_go() {
    let (won, did) = played(true, Some(&GOES));
    assert_eq!(won.as_deref(), Some("opponent"), "{did:?}");
    let (won, did) = played(true, Some(&STAYS));
    assert_eq!(won, None, "{did:?}");
    let (won, did) = played(false, Some(&GOES));
    assert_eq!(won.as_deref(), Some("me"), "{did:?}");
}

#[test]
fn a_win_they_can_counter_is_not_gone_for() {
    let (won, did) = played(true, None);
    assert_eq!(won, None, "{did:#?}");
}

#[test]
fn a_win_nothing_stops_is_taken() {
    let (won, did) = played(false, None);
    assert_eq!(won.as_deref(), Some("me"), "{did:#?}");
}

/// What the first decision of this position counted.
fn told(cards: &Match, there: &Value) -> Map<Sym, i64> {
    let agent = cards.agent();
    cards.play(there, |state, request| {
        if request.kind != DecisionKind::Priority || request.player_id != "me" {
            return Some(nothing(request));
        }
        answer(&agent, state, request);
        None
    });
    let told = agent.value_counters.borrow();
    told.clone()
}

/// The search is left out only where nothing wins this turn: not where a line does, nor where a card drawn may.
#[test]
fn a_win_within_reach_is_never_left_out() {
    let left_out = Sym::new("win.out_of_reach");
    let found = ["win.found", "sure.won"].map(Sym::new);
    let (cards, mut there) = race(false);
    let counted = told(&cards, &there);
    assert!(found.iter().any(|k| counted.contains_key(k)), "{counted:?}");
    assert!(!counted.contains_key(&left_out), "{counted:?}");
    // two more life, and nothing I hold takes them
    there["players"][1]["life"] = json!(8);
    let counted = told(&cards, &there);
    assert!(counted.contains_key(&left_out), "{counted:?}");

    let cards = Match::new(&[READ, DRAIN, SHOCK, RITUAL, SWAMP], &[OGRE, SWAMP]);
    let drawing = |life: i64, library: &[(&str, usize)]| {
        json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
            {"playerId": "me", "life": 9, "hand": row(&[(READ.0, 1), (SHOCK.0, 1)]), "battlefield": row(&[(SWAMP.0, 7)]), "library": row(library)},
            {"playerId": "opponent", "life": life, "battlefield": row(&[(OGRE.0, 1)]), "library": row(&[(SWAMP.0, 12)])}
        ]})
    };
    let counted = told(&cards, &drawing(8, &[(SWAMP.0, 6), (DRAIN.0, 6)]));
    assert!(!counted.contains_key(&left_out), "{counted:?}");
    // (my library is what my deck has left, twenty of each card: all its Shocks deal forty)
    let cards = Match::new(&[READ, SHOCK, SWAMP], &[OGRE, SWAMP]);
    let counted = told(&cards, &drawing(100, &[(SWAMP.0, 12)]));
    assert!(counted.contains_key(&left_out), "{counted:?}");
}

/// What it costs where there is nothing to find, told in the test's output: the same decision with and without it, in turn.
/// With eight life left, what the last hand draws could win: nothing is proven there, and the lines are read.
#[test]
fn what_looking_for_a_win_costs() {
    let table = |hand: &[(&str, usize)], lands: usize, life: i64| {
        let library = |other: &str| row(&[(SWAMP.0, 6), (other, 6)]);
        json!({"turnNumber": 7, "activePlayerId": "me", "step": "precombatMain", "players": [
            {"playerId": "me", "life": 14, "hand": row(hand), "battlefield": row(&[(BEAR.0, 1), (SWAMP.0, lands)]), "library": library(SHOCK.0)},
            {"playerId": "opponent", "life": life, "battlefield": row(&[(OGRE.0, 1), (SWAMP.0, 4)]), "library": library(OGRE.0)}
        ]})
    };
    let seven = |last: &'static str| {
        [
            (SWAMP.0, 1),
            (BEAR.0, 2),
            (SHOCK.0, 2),
            (last, 1),
            (RITUAL.0, 1),
        ]
    };
    let hands = [
        ("two cards", 2, table(&[(SWAMP.0, 1), (BEAR.0, 1)], 3, 14)),
        (
            "five cards",
            2,
            table(&[(SWAMP.0, 1), (BEAR.0, 2), (SHOCK.0, 2)], 4, 14),
        ),
        ("seven cards", 2, table(&seven(OGRE.0), 6, 14)),
        ("seven cards that draw", 2, table(&seven(READ.0), 6, 8)),
    ];
    let cards = Match::new(&[BEAR, SHOCK, OGRE, RITUAL, READ, SWAMP], &[OGRE, SWAMP]);
    let playouts = Sym::new("tree.playouts");
    for (hand, times, there) in &hands {
        let mut played = [vec![], vec![]];
        for i in 0..2 * times {
            let seeks = (i + i / 2) % 2 == 1; // (without, with, with, without: what slows down with time weighs on both)
            for (work, agent) in [("counted", cards.agent()), ("2 s", cards.timed_agent(2.0))] {
                if work == "counted" && i > 1 {
                    continue; // (the same each time)
                }
                agent.seeks.set(seeks);
                let took = Cell::new(0.0);
                cards.play(there, |state, request| {
                    if request.kind != DecisionKind::Priority || request.player_id != "me" {
                        return Some(nothing(request));
                    }
                    let began = Instant::now();
                    answer(&agent, state, request);
                    took.set(began.elapsed().as_secs_f64());
                    None
                });
                let told = agent.value_counters.borrow();
                let _ = writeln!(
                    std::io::stderr(),
                    "SEEK {hand}, seeks {seeks}, {work}: {:.3} s, {told:?}",
                    took.get()
                );
                assert!(took.get() > 0.0);
                if work != "counted" {
                    assert!(took.get() <= 2.0, "{hand}: {took:?} s");
                    played[usize::from(seeks)].push(told.get(&playouts).copied().unwrap_or(0));
                }
            }
        }
        let [without, with] = &played;
        let _ = writeln!(
            std::io::stderr(),
            "SEEK {hand}, playouts in 2 s: without {without:?}, with {with:?}"
        );
    }
}
