//! An ability that costs me a life and takes them one: worth little once, it wins when it is made until they have none left.

use crate::{Match, Printed, answer, at, nothing};
use deepdeck_engine_runtime::engine::DecisionKind;
use serde_json::json;

const PACT: Printed = (
    "Even Trade",
    "Enchantment",
    "{2}{B}",
    "",
    "Pay 1 life: Each opponent loses 1 life.",
);
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");

/// The move taken first at nine life for them, and whether a win by repetition was found.
fn first(mine: i64) -> (String, bool, String) {
    let cards = Match::new(&[PACT, SWAMP], &[SWAMP]);
    let spare = vec![at("Swamp", json!({})); 12];
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": mine, "battlefield": [at("Even Trade", json!({}))], "library": spare.clone()},
        {"playerId": "opponent", "life": 9, "library": spare},
    ]});
    let agent = cards.agent();
    let mut said = None;
    cards.play(&there, |state, request| {
        if request.player_id != "me" || request.kind != DecisionKind::Priority {
            return Some(nothing(request));
        }
        let taken = answer(&agent, state, request);
        said = Some(request.options[taken].label.clone());
        None
    });
    let counters = agent.value_counters.borrow().clone();
    let found = counters.keys().any(|k| *k == *"repeat.found");
    let why = format!("{:?} {counters:?}", agent.explanation.borrow());
    (said.expect("a move"), found, why)
}

#[test]
fn what_repeats_until_it_wins_is_played() {
    let (said, found, why) = first(20);
    assert!(found, "{said}: {why}");
    assert!(!said.to_lowercase().starts_with("pass"), "{said}: {why}");
}

#[test]
fn what_would_kill_me_first_is_no_win() {
    let (said, found, why) = first(4);
    assert!(!found, "{said}: {why}");
}

/// With a land in hand, which may be played on the way: the whole turn, until they have lost.
#[test]
fn a_land_played_on_the_way_does_not_end_it() {
    let cards = Match::new(&[PACT, SWAMP], &[SWAMP]);
    let spare = vec![at("Swamp", json!({})); 12];
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": [at("Swamp", json!({}))], "battlefield": [at("Even Trade", json!({}))],
         "library": spare.clone()},
        {"playerId": "opponent", "life": 9, "library": spare},
    ]});
    let agent = cards.agent();
    let mut done: Vec<String> = vec![];
    let won = cards.outcome(&there, |state, request| {
        if request.player_id != "me"
            || request.kind != DecisionKind::Priority
            || !state.stack.is_empty()
        {
            return nothing(request);
        }
        let taken = answer(&agent, state, request);
        done.push(request.options[taken].label.clone());
        taken
    });
    assert_eq!(won.as_deref(), Some("me"), "{done:?}");
}
