//! A move made a second time in a turn: the Engine asks how many more times it may be made, and the agent must not stop it.

use crate::{Match, Printed, asked, at, nothing};
use deepdeck_engine_runtime::engine::{
    DecisionKind, DecisionProvider, EngineDecisionRequest, EngineError, GameState,
};
use serde_json::json;

const ALUREN: Printed = (
    "Aluren",
    "Enchantment",
    "{2}{G}{G}",
    "",
    "Any player may cast creature spells with mana value 3 or less without paying their mana costs and as though they had flash.",
);
const ACERERAK: Printed = (
    "Acererak the Archlich",
    "Legendary Creature — Zombie Wizard",
    "{2}{B}",
    "5/5",
    "When Acererak enters, if you haven't completed Tomb of Annihilation, return Acererak to its owner's hand and venture into the dungeon.\nWhenever Acererak attacks, for each opponent, you create a 2/2 black Zombie creature token unless that player sacrifices a creature.",
);
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");

/// Casts Acererak whenever it can and goes down to the Dark Pool; the number asked for is the agent's.
struct Again<'a> {
    cards: &'a Match,
    casts: usize,
    numbers: Vec<i32>,
}

impl DecisionProvider for Again<'_> {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let find = |word: &str| request.options.iter().position(|o| o.label.contains(word));
        if request.player_id != "me" {
            return Ok(nothing(request));
        }
        if request.kind != DecisionKind::Priority {
            let rooms = ["Lost Mine of Phandelver", "Mine Tunnels", "Dark Pool"];
            return Ok(rooms
                .iter()
                .find_map(|room| find(room))
                .unwrap_or_else(|| nothing(request)));
        }
        match find("Acererak").filter(|_| state.stack.is_empty() && self.casts < 8) {
            Some(cast) => {
                self.casts += 1;
                Ok(cast)
            }
            None => Ok(nothing(request)),
        }
    }

    fn choose_number(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        let said = self
            .cards
            .agent()
            .make_decision(&asked(state, request))
            .get("numberValue")
            .num()
            .expect("a number") as i32;
        self.numbers.push(said);
        Ok(said)
    }
}

#[test]
fn acererak_is_cast_again_until_the_dark_pool() {
    let cards = Match::new(&[ALUREN, ACERERAK, SWAMP], &[SWAMP]);
    let library = vec![at("Swamp", json!({})); 12];
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": [at("Acererak the Archlich", json!({}))],
         "battlefield": [at("Aluren", json!({}))], "library": library.clone()},
        {"playerId": "opponent", "life": 1, "library": library}
    ]});
    let mut engine = cards.engine(&there);
    let last = engine.state().turn_number + 1;
    let mut again = Again {
        cards: &cards,
        casts: 0,
        numbers: vec![],
    };
    let ended = engine.run_next_turn_dyn(&mut again, last);
    assert!(ended.is_ok(), "the game stopped: {:?}", ended.err());
    assert_eq!(again.numbers.first(), Some(&100));
    // the dungeon, the Mine Tunnels, the Dark Pool: a third cast takes the last point
    assert!(again.casts >= 3, "{} casts", again.casts);
    assert!(engine.state().players[1].life <= 0, "{} casts", again.casts);
}
