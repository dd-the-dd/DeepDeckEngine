//! "If this artifact would enter, you may discard a land card instead": the card the line gives up is given up when the Engine
//! asks, and a card never planned for is weighed.

use crate::{Match, Printed, answer, at, nothing};
use deepdeck_engine_runtime::engine::DecisionKind;
use serde_json::{Value, json};

const PRISM: Printed = (
    "Bright Prism",
    "Artifact",
    "{0}",
    "",
    "If this artifact would enter, you may discard a land card instead. If you do, put this artifact onto the battlefield. If you don't, put it into its owner's graveyard.\n{T}: Add one mana of any color.",
);
const BOLT: Printed = (
    "Small Spark",
    "Instant",
    "{R}",
    "",
    "Small Spark deals 3 damage to any target.",
);
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");

/// The agent plays the whole turn, or answers only what the artifact asks once the script cast it.
fn played(hand: &[&str], theirs: i64, whole: bool) -> (Option<String>, Vec<String>) {
    let cards = Match::new(&[PRISM, BOLT, MOUNTAIN, SWAMP], &[SWAMP]);
    let named = |names: &[&str]| -> Vec<Value> { names.iter().map(|n| at(n, json!({}))).collect() };
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "landsPlayedThisTurn": 1, "hand": named(hand), "library": named(&["Swamp"; 12])},
        {"playerId": "opponent", "life": theirs, "library": named(&["Swamp"; 12])},
    ]});
    let agent = cards.agent();
    let mut asked = None;
    let mut said: Vec<String> = vec![];
    cards.play(&there, |state, request| {
        if request.player_id != "me" {
            return Some(nothing(request));
        }
        let entering = request.id.contains("entryReplacement");
        if !whole && !entering {
            let cast = request
                .options
                .iter()
                .position(|o| o.label.contains("Bright Prism"));
            let cast = cast.filter(|_| request.kind == DecisionKind::Priority);
            return Some(cast.unwrap_or_else(|| nothing(request)));
        }
        let taken = answer(&agent, state, request);
        said.push(format!(
            "{}: {:?}",
            request.options[taken].label,
            agent.explanation.borrow()
        ));
        if entering {
            asked = Some(request.options[taken].label.clone());
            return None;
        }
        Some(taken)
    });
    (asked, said)
}

/// One mana short of the last three damage: the line that wins gives up the land.
#[test]
fn the_card_the_line_gives_up_is_given_up() {
    let (asked, said) = played(&["Bright Prism", "Small Spark", "Swamp"], 3, true);
    assert_eq!(asked.as_deref(), Some("Discard Swamp"), "{said:#?}");
}

#[test]
fn a_card_no_line_planned_is_weighed() {
    let (asked, said) = played(&["Bright Prism", "Small Spark", "Swamp"], 3, false);
    assert_eq!(asked.as_deref(), Some("Discard Swamp"), "{said:#?}");
}
