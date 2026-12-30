//! The copies of a storm spell: each asks for its target, and does what the net has it do.

use crate::{Match, Printed, answer, asked, at, nothing};
use deepdeck_engine_runtime::engine::DecisionKind;
use serde_json::json;

const TENDRILS: Printed = (
    "Tendrils of Agony",
    "Sorcery",
    "{2}{B}{B}",
    "",
    "Target player loses 2 life and you gain 2 life.\nStorm (When you cast this spell, copy it for each spell cast before it this turn. You may choose new targets for the copies.)",
);
const MEMNITE: Printed = ("Memnite", "Artifact Creature — Construct", "{0}", "1/1", "");
// (never cast: a player with nothing to play is asked nothing, and the end would not be seen)
const ORNITHOPTER: Printed = (
    "Ornithopter",
    "Artifact Creature — Thopter",
    "{0}",
    "0/2",
    "Flying",
);
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");

#[test]
fn each_copy_keeps_the_target_of_the_spell() {
    let cards = Match::new(&[TENDRILS, MEMNITE, ORNITHOPTER, SWAMP], &[SWAMP]);
    let library = vec![at("Swamp", json!({})); 12];
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20,
         "hand": [at("Memnite", json!({})), at("Memnite", json!({})), at("Tendrils of Agony", json!({})),
                  at("Ornithopter", json!({}))],
         "battlefield": vec![at("Swamp", json!({})); 4], "library": library.clone()},
        {"playerId": "opponent", "life": 20, "library": library}
    ]});
    let agent = cards.agent();
    let (mut copies, mut lives) = (0, (0, 0));
    cards.play(&there, |state, request| {
        lives = (state.players[0].life, state.players[1].life);
        if request.player_id != "me" {
            return Some(nothing(request));
        }
        if request.kind != DecisionKind::Priority {
            let copy = request.id.contains("chooseOption:");
            copies += usize::from(copy);
            return Some(if copy {
                answer(&agent, state, request)
            } else {
                nothing(request)
            });
        }
        if !state.stack.is_empty() {
            return Some(nothing(request));
        }
        let offered = asked(state, request).actions();
        let cast = |name: &str, aim: &str| {
            offered.iter().position(|a| {
                a.label().as_str().contains(&format!("Cast {name}"))
                    && a.targets().json(true).contains(aim)
            })
        };
        Some(
            cast("Memnite", "")
                .or_else(|| cast("Tendrils", "opponent"))
                .unwrap_or_else(|| nothing(request)),
        )
    });
    assert_eq!(copies, 2, "one question a copy");
    assert_eq!(lives, (26, 14));
}
