//! What a spell takes from the library is chosen by the agent, whoever cast it: here the script did.

use crate::{Match, Printed, asked, at, nothing};
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_engine_runtime::engine::{
    DecisionKind, DecisionProvider, EngineDecisionRequest, EngineError, GameState,
};
use serde_json::{Value, json};

const ORDER: Printed = (
    "Call of the Wild Ones",
    "Sorcery",
    "{G}",
    "",
    "Search your library for a creature card, put it onto the battlefield, then shuffle.",
);
const ELF: Printed = ("Small Elf", "Creature — Elf", "{G}", "1/1", "");
const WURM: Printed = (
    "Great Wurm",
    "Creature — Wurm",
    "{6}{G}{G}",
    "8/8",
    "Trample",
);
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");

struct Caster {
    agent: TreeAgent,
    cast: bool,
    taken: Vec<String>,
}

impl DecisionProvider for Caster {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        // (the agent sees the stack at each question, as in a match)
        self.agent.remember_stack(&asked(state, request));
        if request.kind == DecisionKind::Priority && request.player_id == "me" && !self.cast {
            let call = |o: &str| o.contains("Call of the Wild Ones");
            if let Some(cast) = request.options.iter().position(|o| call(&o.label)) {
                self.cast = true;
                return Ok(cast);
            }
        }
        Ok(nothing(request))
    }

    fn choose_card_instance_ids(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<Vec<String>, EngineError> {
        let answer = self.agent.make_decision(&asked(state, request));
        let ids: Vec<String> = answer
            .get("cardInstanceIds")
            .items()
            .iter()
            .map(|id| id.py_str())
            .collect();
        let library = &state.players[0].library;
        self.taken.extend(ids.iter().map(|id| {
            let card = library.iter().find(|c| c.instance_id == *id);
            card.expect("a card of the library").definition.name.clone()
        }));
        Ok(ids)
    }
}

#[test]
fn the_greatest_creature_is_fetched() {
    let cards = Match::new(&[ORDER, ELF, WURM, FOREST], &[FOREST]);
    let named = |names: &[&str]| -> Vec<Value> { names.iter().map(|n| at(n, json!({}))).collect() };
    let library = named(&[
        "Forest",
        "Small Elf",
        "Forest",
        "Great Wurm",
        "Small Elf",
        "Forest",
    ]);
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "hand": named(&["Call of the Wild Ones"]), "battlefield": named(&["Forest"]),
             "library": library},
            {"playerId": "opponent", "life": 20, "library": named(&["Forest"; 12])},
        ],
    });
    let mut engine = cards.engine(&there);
    let last = engine.state().turn_number + 1;
    let mut caster = Caster {
        agent: cards.agent(),
        cast: false,
        taken: vec![],
    };
    let ended = engine.run_next_turn_dyn(&mut caster, last);
    assert!(ended.is_ok(), "the game stopped: {:?}", ended.err());
    assert_eq!(caster.taken, ["Great Wurm"]);
    let counters = caster.agent.value_counters.borrow().clone();
    assert!(
        counters.keys().any(|k| *k == *"picks.weighed"),
        "{counters:?}"
    );
}
