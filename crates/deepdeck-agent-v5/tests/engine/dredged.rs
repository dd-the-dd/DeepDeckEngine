//! A draw that a card of the graveyard may replace: the agent dredges when that is worth more than a card of its library.

use crate::{Match, Printed, answer, at, nothing};
use deepdeck_engine_runtime::engine::DecisionKind;
use serde_json::{Value, json};
use std::cell::RefCell;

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
