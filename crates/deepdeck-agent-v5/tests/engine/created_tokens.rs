//! "Target player creates X tokens": the agent makes them for itself, with all the mana that pays for more of them.

use crate::{Match, Printed, Script, answer, at, nothing};
use deepdeck_engine_runtime::engine::{EngineDecisionRequest, GameState};
use serde_json::{Value, json};

const CALL: Printed = (
    "Open Call",
    "Sorcery",
    "{X}{G}",
    "",
    "Target player creates X 1/1 green Elf creature tokens.",
);
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");

#[test]
fn it_makes_as_many_as_it_can_pay_for_and_keeps_them() {
    let cards = Match::new(&[CALL, FOREST], &[FOREST]);
    let library: Vec<Value> = vec![at("Forest", json!({})); 12];
    let mine: Vec<Value> = vec![at("Forest", json!({})); 4];
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": [at("Open Call", json!({}))], "battlefield": mine, "library": library.clone(),
         "landsPlayedThisTurn": 1},
        {"playerId": "opponent", "life": 20, "library": library},
    ]});
    let agent = cards.agent();
    let mut done = vec![];
    let mut game = cards.engine(&there);
    let last = game.state().turn_number + 1;
    let mut script = Script {
        pick: |state: &GameState, request: &EngineDecisionRequest| {
            if request.player_id != "me" {
                return Some(nothing(request));
            }
            let taken = answer(&agent, state, request);
            done.push(request.options[taken].label.clone());
            Some(taken)
        },
        over: false,
    };
    let ended = game.run_next_turn_dyn(&mut script, last);
    assert!(ended.is_ok(), "the game stopped: {:?}", ended.err());
    let elves = [0, 1].map(|side: usize| {
        let there = game.state().players[side].battlefield.iter();
        there.filter(|c| c.definition.name.contains("Elf")).count()
    });
    assert_eq!(elves, [3, 0], "{done:#?}");
}
