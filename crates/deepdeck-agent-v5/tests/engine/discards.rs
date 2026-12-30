//! At the end of the turn the Engine asks for the cards over seven: a reanimator puts its creature in the graveyard.

use crate::{Match, Printed, answer, at, nothing};
use deepdeck_engine_runtime::engine::DecisionKind;
use serde_json::{Value, json};

const REANIMATE: Printed = (
    "Reanimate",
    "Sorcery",
    "{B}",
    "",
    "Put target creature card from a graveyard onto the battlefield under your control. You lose life equal to its mana value.",
);
const DEMON: Printed = (
    "Old Demon",
    "Creature — Demon",
    "{8}{B}{B}",
    "7/7",
    "Flying",
);
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");

#[test]
fn the_creature_to_reanimate_is_discarded() {
    let cards = Match::new(&[REANIMATE, DEMON, SWAMP], &[SWAMP]);
    let named = |names: &[&str]| -> Vec<Value> { names.iter().map(|n| at(n, json!({}))).collect() };
    let mut hand = named(&["Reanimate", "Old Demon"]);
    hand.extend(named(&["Swamp"; 7]));
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "postcombatMain",
        "players": [
            {"playerId": "me", "life": 20, "hand": hand, "battlefield": named(&["Swamp"]), "library": named(&["Swamp"; 12])},
            {"playerId": "opponent", "life": 20, "library": named(&["Swamp"; 12])},
        ],
    });
    let agent = cards.agent();
    let mut gone: Vec<String> = vec![];
    cards.play(&there, |state, request| {
        if request.kind != DecisionKind::Discard {
            return Some(nothing(request));
        }
        let taken = answer(&agent, state, request);
        gone.push(request.options[taken].label.clone());
        Some(taken)
    });
    gone.sort();
    assert_eq!(gone, ["Discard Old Demon", "Discard Swamp"]);
}
