//! A free creature that comes back to the hand and takes a life each time: it is cast until the opponent has none left.

use crate::{Match, Printed, answer, at, nothing};
use deepdeck_engine_runtime::engine::DecisionKind;
use serde_json::json;
use std::cell::{Cell, RefCell};

const ECHO: Printed = (
    "Hollow Echo",
    "Creature — Spirit",
    "{0}",
    "1/1",
    "When Hollow Echo enters, each opponent loses 1 life and you return Hollow Echo to its owner's hand.",
);
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");

#[test]
fn what_comes_back_is_cast_until_it_wins() {
    let cards = Match::new(&[ECHO, SWAMP], &[SWAMP]);
    let spare = vec![at("Swamp", json!({})); 12];
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": [at("Hollow Echo", json!({}))], "library": spare.clone()},
        {"playerId": "opponent", "life": 9, "library": spare},
    ]});
    let agent = cards.agent();
    let (casts, lowest) = (Cell::new(0), Cell::new(9));
    let first = RefCell::new(None);
    cards.play(&there, |state, request| {
        lowest.set(lowest.get().min(state.players[1].life));
        if request.player_id != "me" || request.kind != DecisionKind::Priority {
            return Some(nothing(request));
        }
        let taken = answer(&agent, state, request);
        let why = agent.explanation.borrow().clone();
        first.borrow_mut().get_or_insert(why);
        if request.options[taken].label.contains("Hollow Echo") {
            casts.set(casts.get() + 1);
        }
        // (the last one is on the stack)
        (casts.get() < 9).then_some(taken)
    });
    let counters = agent.value_counters.borrow().clone();
    assert!(
        counters.keys().any(|k| *k == *"repeat.found"),
        "{counters:?}"
    );
    assert_eq!((casts.get(), lowest.get()), (9, 1), "{:?}", first.borrow());
}
