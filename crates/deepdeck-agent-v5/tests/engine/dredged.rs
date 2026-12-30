//! A draw that a card of the graveyard may replace: the agent dredges when that is worth more than a card of its library.

use crate::{Match, Printed, answer, asked, at, nothing};
use deepdeck_agent_v5::search::turn_tree::Ordre;
use deepdeck_engine_runtime::engine::DecisionKind;
use deepdeck_net::{Marking, Sym};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

const THUG: Printed = (
    "Small Thug",
    "Creature — Zombie",
    "{B}",
    "2/1",
    "Haste\nDredge 2 (If you would draw a card, you may mill two cards instead. If you do, return this card from your graveyard to your hand.)",
);
const SHOCK: Printed = (
    "Shock",
    "Instant",
    "{B}",
    "",
    "Shock deals 2 damage to any target.",
);
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");

fn row(name: &str, n: usize) -> Vec<Value> {
    vec![at(name, json!({})); n]
}

/// My upkeep: the Thug is in my graveyard, one Swamp in play.
fn position(library: &str, their_life: i32) -> Value {
    json!({"turnNumber": 5, "activePlayerId": "me", "step": "upkeep", "players": [
        {"playerId": "me", "life": 20, "hand": [], "battlefield": row("Swamp", 1), "graveyard": row("Small Thug", 1), "library": row(library, 12)},
        {"playerId": "opponent", "life": their_life, "battlefield": [], "library": row("Swamp", 12)},
    ]})
}

/// What the agent answers to its draw, and its counters.
fn drawn(library: &str, their_life: i32) -> (String, String) {
    let cards = Match::new(&[THUG, SHOCK, SWAMP], &[SWAMP]);
    let agent = cards.agent();
    let said = RefCell::new(None);
    cards.play(&position(library, their_life), |state, request| {
        if request.kind != DecisionKind::ReplacementChoice {
            return Some(nothing(request));
        }
        let taken = answer(&agent, state, request);
        *said.borrow_mut() = Some(request.options[taken].label.clone());
        None
    });
    let told = format!("{:?}", agent.value_counters.borrow());
    (said.take().expect("the draw is asked"), told)
}

#[test]
fn the_card_that_wins_comes_back_instead_of_a_land() {
    let (said, told) = drawn("Swamp", 2);
    assert!(said.starts_with("Dredge Small Thug"), "{said} {told}");
    assert!(told.contains("draws.weighed"), "{said} {told}");
    assert!(!told.contains("draws.unread"), "{said} {told}");
}

/// Each card of the library deals the last two damage; the blocker stops the Thug.
#[test]
fn the_card_that_wins_is_drawn() {
    let cards = Match::new(&[THUG, SHOCK, SWAMP], &[SWAMP, THUG]);
    let agent = cards.agent();
    let mut there = position("Shock", 2);
    there["players"][1]["battlefield"] = json!(row("Small Thug", 2));
    let said = RefCell::new(None);
    cards.play(&there, |state, request| {
        if request.kind != DecisionKind::ReplacementChoice {
            return Some(nothing(request));
        }
        let taken = answer(&agent, state, request);
        *said.borrow_mut() = Some(request.options[taken].label.clone());
        None
    });
    let said = said.take().expect("the draw is asked");
    let told = format!("{:?}", agent.value_counters.borrow());
    assert_eq!(said, "Draw a card", "{told}");
    assert!(!told.contains("draws.unread"), "{told}");
}

/// The same position with these twelve cards in my library, in an order I do not know.
fn unknown_order(seen: &Marking, library: &str) -> Marking {
    let told = ["lib:me:", "top:me:", "known:me", "libSeen:me", "topGone:me"];
    let mut m: Marking = seen
        .iter()
        .filter(|(p, _)| !told.iter().any(|start| p.starts_with(start)))
        .collect();
    m.set("lib:me".into(), 12.0);
    m.set(Sym::from(format!("lib:me:{library}")), 12.0);
    m
}

/// What a draw of mine leaves in the search of the turns, from this library: the position, and how many cards are left in order.
fn foreseen(library: &'static str) -> (Marking, usize) {
    let cards = Match::new(&[THUG, SHOCK, SWAMP], &[SWAMP]);
    let agent = cards.agent();
    let found = RefCell::new(None);
    cards.play(&position(library, 2), |state, request| {
        if request.kind != DecisionKind::Priority || request.player_id != "me" {
            return Some(nothing(request));
        }
        answer(&agent, state, request);
        let decision = asked(state, request).bare();
        let seat = agent.seat(&decision).expect("a net");
        let tree = agent.turn_tree(&seat, &decision);
        let orders: Ordre = [("me", library), ("opponent", "Swamp")]
            .into_iter()
            .map(|(q, card)| (Sym::new(q), vec![Sym::new(card); 12]))
            .collect();
        let root = unknown_order(&seat.marking, library);
        *tree.root.borrow_mut() = Rc::new(root.clone());
        let (mut m, mut order) = tree.melange(&root, &(Marking::default(), orders));
        m.add("drawReq:me".into(), 1.0);
        let m = tree.pioche(m, &mut order);
        *found.borrow_mut() = Some((m, order[&Sym::new("me")].len()));
        None
    });
    found.take().expect("I have priority")
}

#[test]
fn a_draw_to_come_is_replaced_in_the_search_too() {
    let (m, left) = foreseen("Swamp");
    assert_eq!(m.at("hand:me:Small Thug".into()), 1.0, "{m:?}");
    assert_eq!(m.at("gy:me:Swamp".into()), 2.0, "{m:?}");
    assert_eq!(m.at("lib:me:Swamp".into()), 10.0, "{m:?}");
    assert_eq!(left, 10);
}

#[test]
fn a_draw_worth_more_is_not_replaced_in_the_search() {
    let (m, left) = foreseen("Shock");
    assert_eq!(m.at("hand:me:Shock".into()), 1.0, "{m:?}");
    assert_eq!(m.at("gy:me:Small Thug".into()), 1.0, "{m:?}");
    assert_eq!(left, 11);
}
