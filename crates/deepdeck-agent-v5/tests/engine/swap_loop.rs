//! A swap that untaps its own source, and damage each time the other card enters: repeated until the opponent is dead, each
//! target and each "tap or untap" answered on the way.

use crate::{Match, Printed, answer, at, nothing};
use serde_json::{Value, json};

const LENS: Printed = (
    "Sly Lens",
    "Artifact",
    "{1}",
    "",
    "When this artifact enters or leaves the battlefield, you may tap or untap target creature.",
);
const PRESS: Printed = (
    "Spark Press",
    "Artifact",
    "{2}",
    "",
    "When this artifact enters, it deals 2 damage to any target.",
);
const SWAPPER: Printed = (
    "Scrap Swapper",
    "Creature — Goblin Artificer",
    "{R}",
    "1/1",
    "{T}: Choose target artifact a player controls and target artifact card in that player's graveyard. If both targets are still legal as this ability resolves, that player simultaneously sacrifices the artifact and returns the artifact card to the battlefield.",
);
const WALL: Printed = ("Plain Wall", "Creature — Wall", "{2}", "0/7", "Defender");
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");

#[test]
fn the_swap_is_repeated_until_the_opponent_is_dead() {
    let cards = Match::new(&[LENS, PRESS, SWAPPER, MOUNTAIN], &[WALL, MOUNTAIN]);
    let library: Vec<Value> = vec![at("Mountain", json!({})); 12];
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": [at("Scrap Swapper", json!({})), at("Sly Lens", json!({}))],
         "graveyard": [at("Spark Press", json!({}))], "library": library.clone()},
        {"playerId": "opponent", "life": 9, "battlefield": [at("Plain Wall", json!({}))], "library": library},
    ]});
    let agent = cards.agent();
    let mut done: Vec<String> = vec![];
    let won = cards.outcome(&there, |state, request| {
        if request.player_id != "me" {
            return nothing(request);
        }
        let taken = answer(&agent, state, request);
        done.push(request.options[taken].label.clone());
        taken
    });
    assert_eq!(won.as_deref(), Some("me"), "{done:#?}");
}
