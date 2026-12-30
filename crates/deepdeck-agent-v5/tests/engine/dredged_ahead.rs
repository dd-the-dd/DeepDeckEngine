//! A draw of a turn to come may be replaced too: what the graveyard brings back next turn counts in what is played now.

use crate::{Match, Printed, answer, asked, at, nothing};
use deepdeck_agent_v5::search::turn_tree::{Ordre, Partie};
use deepdeck_engine_runtime::engine::DecisionKind;
use deepdeck_net::{Marking, Sym};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::io::Write;
use std::rc::Rc;
use std::time::Instant;

const THUG: Printed = (
    "Small Thug",
    "Creature — Zombie",
    "{B}",
    "3/1",
    "Haste\nDredge 2 (If you would draw a card, you may mill two cards instead. If you do, return this card from your graveyard to your hand.)",
);
/// Only as a sorcery: whether to keep an ability that any window can use is another question, not asked here.
const IDOL: Printed = (
    "Bone Idol",
    "Artifact",
    "{2}",
    "",
    "{B}, {T}, Exile two cards from your graveyard: Bone Idol deals 2 damage to any target. Activate only as a sorcery.",
);
const TOLL: Printed = (
    "Slow Toll",
    "Enchantment",
    "{2}{B}",
    "",
    "At the beginning of your upkeep, each opponent loses 2 life.",
);
const SHOCK: Printed = (
    "Shock",
    "Instant",
    "{B}",
    "",
    "Shock deals 2 damage to any target.",
);
const GIANT: Printed = ("Hill Giant", "Creature — Giant", "{3}{B}", "3/3", "");
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");

fn row(cards: &[(&str, usize)]) -> Vec<Value> {
    let each = |(name, n): &(&str, usize)| vec![at(name, json!({})); *n];
    cards.iter().flat_map(each).collect()
}

fn position(mine: Value, theirs: Value) -> Value {
    json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [mine, theirs]})
}

/// I lose in two turns of theirs, and draw lands only. The Idol now takes two of their three life, and the Thug with it; kept
/// in the graveyard, the Thug comes back next turn and takes the three.
fn last_turns() -> (Match, Value) {
    let cards = Match::new(&[THUG, IDOL, SWAMP], &[TOLL, SWAMP]);
    let there = position(
        json!({"playerId": "me", "life": 3, "hand": row(&[("Swamp", 1)]), "battlefield": row(&[("Bone Idol", 1), ("Swamp", 1)]),
            "graveyard": row(&[("Small Thug", 1), ("Swamp", 1)]), "library": row(&[("Swamp", 12)])}),
        json!({"playerId": "opponent", "life": 3, "battlefield": row(&[("Slow Toll", 1)]), "library": row(&[("Swamp", 12)])}),
    );
    (cards, there)
}

/// Who wins, and what I did; `draws`: each of my draws is a card of the library, whatever the agent would answer.
fn winner(draws: bool) -> (Option<String>, String) {
    let (cards, there) = last_turns();
    let agent = cards.agent();
    let did = RefCell::new(vec![]);
    let won = cards.outcome_in(&there, 4, |state, request| {
        if request.player_id != "me" {
            return nothing(request);
        }
        let replaced = request.kind == DecisionKind::ReplacementChoice;
        let taken = if replaced && draws {
            let mut labels = request.options.iter().map(|o| o.label.as_str());
            labels.position(|l| l == "Draw a card").expect("a draw")
        } else {
            answer(&agent, state, request)
        };
        let label = &request.options[taken].label;
        let why = agent.explanation.borrow();
        did.borrow_mut()
            .push(format!("{}: {label} {why:?}", state.turn_number));
        taken
    });
    (won, did.take().join("; "))
}

#[test]
fn what_comes_back_next_turn_is_kept_and_wins() {
    let (won, did) = winner(false);
    assert_eq!(won.as_deref(), Some("me"), "{did}");
}

#[test]
fn the_same_game_is_lost_by_drawing() {
    let (won, did) = winner(true);
    assert_eq!(won.as_deref(), Some("opponent"), "{did}");
}

/// The same game in the search: what my next draw is worth each way, and how the turns end when I play nothing now.
#[test]
fn the_search_sees_that_keeping_it_wins() {
    let (cards, there) = last_turns();
    let agent = cards.agent();
    let found = RefCell::new(None);
    cards.play(&there, |state, request| {
        if request.kind != DecisionKind::Priority || request.player_id != "me" {
            return Some(nothing(request));
        }
        answer(&agent, state, request);
        let decision = asked(state, request).bare();
        let seat = agent.seat(&decision).expect("a net");
        let tree = agent.turn_tree(&seat, &decision);
        let (me, thug) = (Sym::new("me"), Sym::new("Small Thug"));
        let swamps = vec![Sym::new("Swamp"); 12];
        let orders: Ordre = [me, Sym::new("opponent")]
            .into_iter()
            .map(|player| (player, swamps.clone()))
            .collect();
        let root = Rc::new(seat.marking.clone());
        let mut told = String::new();
        for keeps in [false, true] {
            let (search, start) = (tree.clone(), root.clone());
            let deal = (Marking::default(), orders.clone());
            let opens = Rc::new(move || search.melange(&start, &deal));
            let game = Partie::new(&tree, root.clone(), opens, 4, keeps);
            while game.avance() {}
            let ends = game.bouts.borrow();
            told += &format!("keeps {keeps}: {:?} {ends:?}\n", game.valeurs());
            if !keeps {
                continue;
            }
            if let Some(end) = ends.get(1) {
                let mut m = end.clone();
                m.add("drawReq:me".into(), 1.0);
                for card in [None, Some(thug)] {
                    let left = tree.pige_ou_drague(&m, me, card, &mut orders.clone());
                    let worth = left.map(|left| tree.note(&root, &left, me));
                    told += &format!("next draw, {card:?}: {worth:?}\n");
                }
            }
            let won = ends.last().and_then(|end| tree.e.result(end, me));
            *found.borrow_mut() = Some((won, format!("{told}{:?}", tree.c.borrow())));
        }
        None
    });
    let (won, told) = found.take().expect("I have priority");
    assert_eq!(won, Some(1.0), "{told}");
}

/// The same position with these cards in my library, in an order I do not know.
fn unknown_order(seen: &Marking, library: &[&str]) -> Marking {
    let told = ["lib:me:", "top:me:", "known:me", "libSeen:me", "topGone:me"];
    let mut m: Marking = seen
        .iter()
        .filter(|(p, _)| !told.iter().any(|start| p.starts_with(start)))
        .collect();
    m.set("lib:me".into(), library.len() as f64);
    for card in library {
        m.add(Sym::from(format!("lib:me:{card}")), 1.0);
    }
    m
}

/// What a draw of mine leaves in the search of the turns, from this library and against these creatures: the position, and how
/// many cards are left in order.
fn foreseen(library: &[&str], creatures: usize) -> (Marking, usize, String) {
    let cards = Match::new(&[THUG, SHOCK, GIANT, SWAMP], &[GIANT, SWAMP]);
    let agent = cards.agent();
    let mine: Vec<(&str, usize)> = library.iter().map(|card| (*card, 1)).collect();
    let there = position(
        json!({"playerId": "me", "life": 20, "hand": row(&[("Swamp", 1)]), "battlefield": row(&[("Swamp", 1)]), "graveyard": row(&[("Small Thug", 1)]), "library": row(&mine)}),
        json!({"playerId": "opponent", "life": 2, "battlefield": row(&[("Hill Giant", creatures)]), "library": row(&[("Swamp", 12)])}),
    );
    let found = RefCell::new(None);
    cards.play(&there, |state, request| {
        if request.kind != DecisionKind::Priority || request.player_id != "me" {
            return Some(nothing(request));
        }
        answer(&agent, state, request);
        let decision = asked(state, request).bare();
        let seat = agent.seat(&decision).expect("a net");
        let tree = agent.turn_tree(&seat, &decision);
        let mut orders = Ordre::default();
        orders.insert(
            Sym::new("me"),
            library.iter().map(|card| Sym::new(card)).collect(),
        );
        orders.insert(Sym::new("opponent"), vec![Sym::new("Swamp"); 12]);
        let root = unknown_order(&seat.marking, library);
        *tree.root.borrow_mut() = Rc::new(root.clone());
        let (mut m, mut order) = tree.melange(&root, &(Marking::default(), orders));
        m.add("drawReq:me".into(), 1.0);
        let me = Sym::new("me");
        let worth = |card: Option<&str>| {
            let left = tree.pige_ou_drague(&m, me, card.map(Sym::new), &mut order.clone());
            left.map(|left| tree.note(&root, &left, me))
        };
        let told = format!(
            "a draw {:?}, the Thug {:?}",
            worth(None),
            worth(Some("Small Thug"))
        );
        let m = tree.pioche(m, &mut order);
        *found.borrow_mut() = Some((m, order[&me].len(), told));
        None
    });
    found.take().expect("I have priority")
}

#[test]
fn a_draw_to_come_is_replaced_in_the_search_too() {
    let (m, left, told) = foreseen(&["Swamp", "Hill Giant"].repeat(6), 0);
    assert_eq!(m.at("hand:me:Small Thug".into()), 1.0, "{told} {m:?}");
    // (the two cards on top, by their names)
    assert_eq!(m.at("gy:me:Swamp".into()), 1.0, "{told} {m:?}");
    assert_eq!(m.at("gy:me:Hill Giant".into()), 1.0, "{told} {m:?}");
    assert_eq!(m.at("lib:me".into()), 10.0, "{m:?}");
    assert_eq!(left, 10, "{told}");
}

/// A creature of theirs stops the Thug; the card drawn wins.
#[test]
fn a_draw_worth_more_is_not_replaced_in_the_search() {
    let (m, left, told) = foreseen(&["Shock"; 12], 1);
    assert_eq!(m.at("hand:me:Shock".into()), 1.0, "{told} {m:?}");
    assert_eq!(m.at("gy:me:Small Thug".into()), 1.0, "{told} {m:?}");
    assert_eq!(left, 11, "{told}");
}

/// What a decision costs, told in the test's output: every draw to come a plain one or not, in turn, the same work timed, then
/// two seconds. A deck with no dredge has the same work to do.
#[test]
fn what_a_decision_costs() {
    let half = |first: &str, second: &str| row(&[(first, 6), (second, 6)]);
    let decks = [
        ("with no dredge", "Hill Giant"),
        ("that dredges", "Small Thug"),
    ];
    for (deck, card) in decks {
        let printed = if card == GIANT.0 { GIANT } else { THUG };
        let cards = Match::new(&[printed, SHOCK, SWAMP], &[GIANT, SWAMP]);
        let there = position(
            json!({"playerId": "me", "life": 14, "hand": row(&[("Shock", 1), (card, 1)]), "battlefield": row(&[("Swamp", 4)]),
                "graveyard": row(&[(card, 2), ("Shock", 2)]), "library": half("Swamp", "Shock")}),
            json!({"playerId": "opponent", "life": 14, "battlefield": row(&[("Hill Giant", 1), ("Swamp", 4)]), "library": half("Swamp", "Hill Giant")}),
        );
        let mut same = vec![];
        for ahead in [false, true, true, false] {
            for (work, agent) in [("counted", cards.agent()), ("2 s", cards.timed_agent(2.0))] {
                let took = Cell::new(0.0);
                cards.play(&there, |state, request| {
                    if request.kind != DecisionKind::Priority || request.player_id != "me" {
                        return Some(nothing(request));
                    }
                    let decision = asked(state, request).bare();
                    let seat = agent.seat(&decision).expect("a net");
                    agent.turn_tree(&seat, &decision).remplace.set(ahead);
                    let began = Instant::now();
                    answer(&agent, state, request);
                    took.set(began.elapsed().as_secs_f64());
                    None
                });
                let told = agent.value_counters.borrow();
                let _ = writeln!(
                    std::io::stderr(),
                    "COST deck {deck}, dredges ahead {ahead}, {work}: {:.3} s, {told:?}",
                    took.get()
                );
                assert!(took.get() > 0.0);
                if work == "counted" {
                    let counts = ["tree.playouts", "turn.searched"].map(Sym::new);
                    same.push(counts.map(|k| told.get(&k).copied()));
                } else {
                    assert!(took.get() <= 2.0, "{deck}: {took:?} s");
                }
            }
        }
        if card == GIANT.0 {
            assert!(same.iter().all(|counts| *counts == same[0]), "{same:?}");
        }
    }
}
