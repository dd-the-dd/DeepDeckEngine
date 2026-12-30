//! "You may ..." asked as a choice of options: valued both ways, and what is asked meanwhile follows the way chosen.

use crate::{Match, Printed, asked, at, nothing};
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_engine_runtime::engine::{
    DecisionKind, DecisionProvider, EngineDecisionRequest, EngineError, GameState,
};
use serde_json::{Value, json};

const MOX: Printed = (
    "Chrome Mox",
    "Artifact",
    "{0}",
    "",
    "Imprint — When this artifact enters, you may exile a nonartifact, nonland card from your hand.\n{T}: Add one mana of any of the exiled card's colors.",
);
const BOLT: Printed = (
    "Lightning Bolt",
    "Instant",
    "{R}",
    "",
    "Lightning Bolt deals 3 damage to any target.",
);
const GIANT: Printed = ("Hill Giant", "Creature — Giant", "{3}{R}", "3/3", "");
const EXPLORER: Printed = (
    "Veteran Explorer",
    "Creature — Human Soldier Scout",
    "{G}",
    "1/1",
    "When this creature dies, each player may search their library for up to two basic land cards, put them onto the battlefield, then shuffle.",
);
const ALTAR: Printed = (
    "Small Altar",
    "Artifact",
    "{2}",
    "",
    "Sacrifice a creature: You gain 1 life.",
);
const BEAST: Printed = ("Quick Beast", "Creature — Beast", "{2}{G}", "4/2", "Haste");
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");

/// The agent answers my questions but the plays, which the script makes: the first option with this word, then nothing.
struct Scripted {
    agent: TreeAgent,
    play: &'static str,
    said: Vec<String>,
    /// The reason of the last cards taken.
    why: String,
}

impl Scripted {
    fn answers(&mut self, state: &GameState, request: &EngineDecisionRequest) -> String {
        let answer = self.agent.make_decision(&asked(state, request));
        answer.get("actionId").py_str()
    }
}

impl DecisionProvider for Scripted {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.agent.remember_stack(&asked(state, request));
        if request.player_id != "me" {
            return Ok(nothing(request));
        }
        if request.kind == DecisionKind::Priority {
            let play = |o: &str| !self.play.is_empty() && o.contains(self.play);
            let at = request.options.iter().position(|o| play(&o.label));
            if at.is_some() {
                self.play = "";
            }
            return Ok(at.unwrap_or_else(|| nothing(request)));
        }
        if !request.options.iter().any(|o| o.label.contains("Decline")) {
            return Ok(nothing(request));
        }
        let id = self.answers(state, request);
        let at = request.options.iter().position(|o| o.id == id);
        let at = at.unwrap_or_else(|| panic!("{id} is no option"));
        self.said.push(request.options[at].label.clone());
        Ok(at)
    }

    fn choose_card_instance_ids(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<Vec<String>, EngineError> {
        if request.player_id != "me" {
            return Ok(vec![]);
        }
        let answer = self.agent.make_decision(&asked(state, request));
        self.why = format!("{:?}", self.agent.explanation.borrow());
        let given = answer.get("cardInstanceIds").items();
        let ids: Vec<String> = given.iter().map(|id| id.py_str()).collect();
        let seat = &state.players[0];
        for card in seat.hand.iter().chain(&seat.library) {
            if ids.contains(&card.instance_id) {
                self.said.push(card.definition.name.clone());
            }
        }
        Ok(ids)
    }
}

fn named(names: &[&str]) -> Vec<Value> {
    names.iter().map(|n| at(n, json!({}))).collect()
}

/// What the agent said, and what it counted.
fn said(cards: &Match, there: &Value, play: &'static str) -> (Vec<String>, Vec<String>) {
    let mut engine = cards.engine(there);
    let last = engine.state().turn_number + 1;
    let mut script = Scripted {
        agent: cards.agent(),
        play,
        said: vec![],
        why: String::new(),
    };
    let ended = engine.run_next_turn_dyn(&mut script, last);
    assert!(ended.is_ok(), "the game stopped: {:?}", ended.err());
    let counters = script.agent.value_counters.borrow().clone();
    let mut counted: Vec<String> = counters.keys().map(ToString::to_string).collect();
    counted.push(script.why);
    (script.said, counted)
}

/// Two cards in hand and no land: the one that cannot be cast pays for the one that wins.
#[test]
fn the_mox_exiles_the_card_that_is_not_needed() {
    let cards = Match::new(&[MOX, BOLT, GIANT, FOREST], &[FOREST]);
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "hand": named(&["Chrome Mox", "Lightning Bolt", "Hill Giant"]),
             "library": named(&["Forest"; 12])},
            {"playerId": "opponent", "life": 3, "library": named(&["Forest"; 12])},
        ],
    });
    let (said, counted) = said(&cards, &there, "Chrome Mox");
    assert!(
        said.iter().any(|s| s.contains("Perform")),
        "{said:?} {counted:?}"
    );
    assert!(
        said.iter().any(|s| s == "Hill Giant"),
        "{said:?} {counted:?}"
    );
    assert!(
        counted.iter().any(|k| k == "optional.weighed"),
        "{counted:?}"
    );
}

/// A land more casts the creature that wins; with one or two, the game is won all the same.
#[test]
fn the_lands_of_a_dead_explorer_are_taken() {
    let cards = Match::new(&[EXPLORER, ALTAR, BEAST, FOREST], &[FOREST]);
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "hand": named(&["Quick Beast"]),
             "battlefield": named(&["Veteran Explorer", "Small Altar", "Forest"]),
             "library": named(&["Forest"; 12])},
            {"playerId": "opponent", "life": 4, "library": named(&["Forest"; 12])},
        ],
    });
    let (said, counted) = said(&cards, &there, "Small Altar");
    assert!(
        said.iter().any(|s| s.contains("Perform")),
        "{said:?} {counted:?}"
    );
    let lands = said.iter().filter(|s| *s == "Forest").count();
    assert!(lands >= 1, "{said:?} {counted:?}");
}
