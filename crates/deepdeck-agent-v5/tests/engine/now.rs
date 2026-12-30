//! A win that can be made now is made now, not later in the turn: the other player may answer before.

use crate::{Match, Printed, answer, at, nothing};
use deepdeck_engine_runtime::engine::DecisionKind;
use serde_json::json;

const BOLT: Printed = (
    "Lightning Bolt",
    "Instant",
    "{R}",
    "",
    "Lightning Bolt deals 3 damage to any target.",
);
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");

#[test]
fn the_last_points_are_taken_at_the_first_chance() {
    let cards = Match::new(&[BOLT, MOUNTAIN], &[MOUNTAIN]);
    let library = vec![at("Mountain", json!({})); 12];
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": [at("Lightning Bolt", json!({}))],
         "battlefield": [at("Mountain", json!({}))], "library": library.clone()},
        {"playerId": "opponent", "life": 3, "library": library}
    ]});
    let agent = cards.agent();
    let mut first = None;
    cards.play(&there, |state, request| {
        if request.player_id != "me" || request.kind != DecisionKind::Priority {
            return Some(nothing(request));
        }
        let taken = answer(&agent, state, request);
        let why = agent.explanation.borrow().clone();
        first = Some((request.options[taken].label.clone(), why));
        None
    });
    let (first, why) = first.expect("a move");
    // (its mana first, or the spell itself)
    assert!(
        !first.to_lowercase().starts_with("pass"),
        "{first}: {why:?}"
    );
}
