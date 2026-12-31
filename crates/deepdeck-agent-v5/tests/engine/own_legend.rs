//! "Return target legendary creature to its owner's hand" beside a legendary token of mine: it attacks, and is not returned.

use crate::{Match, Printed, answer, at, nothing};
use serde_json::{Value, json};

const HALL: Printed = (
    "Quiet Hall",
    "Legendary Land",
    "",
    "",
    "{T}: Add {W}.\n{T}: Return target legendary creature to its owner's hand.",
);
const CALL: Printed = (
    "Old Call",
    "Sorcery",
    "{5}{B}",
    "",
    "Create Old Hunger, a legendary 6/6 black Avatar creature token with flying.",
);
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");

#[test]
fn my_legendary_token_attacks_and_is_not_returned() {
    let cards = Match::new(&[HALL, CALL, SWAMP], &[SWAMP]);
    let library: Vec<Value> = vec![at("Swamp", json!({})); 12];
    let token = json!({"isToken": true, "definition": {
        "id": "Old Hunger", "name": "Old Hunger", "typeLine": "Token Legendary Creature — Avatar", "manaCost": "",
        "power": "6", "toughness": "6", "colors": ["B"],
        "rules": [{"kind": "keywordAbility", "keyword": "flying"}]}});
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": [at("Quiet Hall", json!({})), token], "library": library.clone()},
        {"playerId": "opponent", "life": 6, "library": library},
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
