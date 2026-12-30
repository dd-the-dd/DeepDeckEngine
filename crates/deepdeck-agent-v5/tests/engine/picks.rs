//! What a spell takes from the library is chosen by the agent, whoever cast it: here the script did.

use crate::{Match, Printed, asked, at, nothing, read};
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_engine_runtime::engine::{
    DecisionKind, DecisionProvider, EngineDecisionRequest, EngineError, GameState,
};
use serde_json::{Value, json};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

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

pub struct Caster {
    agent: TreeAgent,
    spell: &'static str,
    cast: bool,
    pub taken: Vec<String>,
    /// The time of the last answer.
    spent: Duration,
    /// The agent's clock when it is the test's own, and the longest answer by it.
    pub clock: Option<Rc<Cell<f64>>>,
    pub longest: f64,
}

impl Caster {
    pub fn new(agent: TreeAgent, spell: &'static str) -> Self {
        Self {
            agent,
            spell,
            cast: false,
            taken: vec![],
            spent: Duration::ZERO,
            clock: None,
            longest: 0.0,
        }
    }

    /// The turn of a position, once the spell is cast; the counters of the agent.
    pub fn plays(&mut self, cards: &Match, there: &Value) -> String {
        let mut engine = cards.engine(there);
        let last = engine.state().turn_number + 1;
        let ended = engine.run_next_turn_dyn(self, last);
        assert!(ended.is_ok(), "the game stopped: {:?}", ended.err());
        self.taken.sort();
        format!("{:?}", self.agent.value_counters.borrow())
    }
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
            let call = |o: &str| o.contains(self.spell);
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
        let choice = read(&request.choice);
        let ids = |key: &str| -> Vec<String> {
            choice
                .get(key)
                .items()
                .iter()
                .map(|id| id.py_str())
                .collect()
        };
        let order = choice.kind() == "cardOrder";
        if order && ids("cardInstanceIds").len() < 7 {
            return Ok(ids("cardInstanceIds"));
        }
        if request.player_id != "me" {
            let mut some = ids("candidateCardInstanceIds");
            some.truncate(choice.get("minimum").num().map_or(1, |n| n as usize));
            return Ok(some);
        }
        // (the first answer makes the net, the second is timed)
        self.agent.make_decision(&asked(state, request));
        let began = Instant::now();
        let now = |clock: &Option<Rc<Cell<f64>>>| clock.as_ref().map_or(0.0, |clock| clock.get());
        let came = now(&self.clock);
        let answer = self.agent.make_decision(&asked(state, request));
        self.spent = began.elapsed();
        self.longest = self.longest.max(now(&self.clock) - came);
        let ids: Vec<String> = answer
            .get("cardInstanceIds")
            .items()
            .iter()
            .map(|id| id.py_str())
            .collect();
        let mine = &state.players[0];
        self.taken.extend(ids.iter().map(|id| {
            let mut there = mine.library.iter().chain(&mine.hand);
            let card = there.find(|c| c.instance_id == *id);
            card.expect("a card of mine").definition.name.clone()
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
    let mut caster = Caster::new(cards.agent(), "Call of the Wild Ones");
    let counters = caster.plays(&cards, &there);
    assert_eq!(caster.taken, ["Great Wurm"]);
    assert!(counters.contains("picks.weighed"), "{counters}");
}

const DOOMSDAY: Printed = (
    "Doomsday",
    "Sorcery",
    "{B}{B}{B}",
    "",
    "Search your library and graveyard for five cards and exile the rest. Put the chosen cards on top of your library in any order. You lose half your life, rounded up.",
);
const INTUITION: Printed = (
    "Intuition",
    "Instant",
    "{2}{U}",
    "",
    "Search your library for three cards and reveal them. Target opponent chooses one. Put that card into your hand and the rest into your graveyard. Then shuffle.",
);
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");

/// Five of thirty-five different cards make 324 632 sets.
#[test]
fn five_cards_of_a_library_are_chosen_in_time() {
    let bears: Vec<Printed> = (0..33)
        .map(|i| -> Printed {
            let name: &'static str = Box::leak(format!("Bear Number {i}").into_boxed_str());
            (name, "Creature — Bear", "{1}{B}", "2/2", "")
        })
        .collect();
    let mut mine = vec![DOOMSDAY, SWAMP, WURM];
    mine.extend(&bears);
    let cards = Match::new(&mine, &[FOREST]);
    let mut library = vec![at("Swamp", json!({})), at("Great Wurm", json!({}))];
    library.extend(bears.iter().map(|bear| at(bear.0, json!({}))));
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "hand": [at("Doomsday", json!({}))],
             "battlefield": vec![at("Swamp", json!({})); 3], "library": library},
            {"playerId": "opponent", "life": 20, "library": vec![at("Forest", json!({})); 12]},
        ],
    });
    let mut caster = Caster::new(cards.timed_agent(2.0), "Doomsday");
    let counters = caster.plays(&cards, &there);
    println!("{:?} in {:?}: {counters}", caster.taken, caster.spent);
    assert_eq!(caster.taken.len(), 5);
    assert!(counters.contains("picks.sets"), "{counters}");
    assert!(!counters.contains("picks.unread"), "{counters}");
    assert!(caster.spent < Duration::from_secs(4), "{:?}", caster.spent);
}

/// The opponent leaves me the worst of the three: three of the best card is the choice.
#[test]
fn the_opponent_chooses_among_the_cards_found() {
    let cards = Match::new(&[INTUITION, ELF, WURM, FOREST, ISLAND], &[FOREST]);
    let named = |names: &[&str]| -> Vec<Value> { names.iter().map(|n| at(n, json!({}))).collect() };
    let mut library = named(&["Forest"; 6]);
    library.extend(named(&["Small Elf"; 4]));
    library.extend(named(&["Great Wurm"; 4]));
    let mut lands = named(&["Forest"; 8]);
    lands.extend(named(&["Island"; 3]));
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "hand": named(&["Intuition"]), "battlefield": lands, "library": library},
            {"playerId": "opponent", "life": 20, "library": named(&["Forest"; 12])},
        ],
    });
    let mut caster = Caster::new(cards.agent(), "Intuition");
    let counters = caster.plays(&cards, &there);
    assert!(counters.contains("picks.sets"), "{counters}");
    assert_eq!(caster.taken, ["Great Wurm"; 3], "{counters}");
}

const VISION: Printed = (
    "Long Vision",
    "Sorcery",
    "{B}",
    "",
    "Look at the top seven cards of your library, then put them back in any order.",
);

/// Seven cards have 5040 orders; the Engine lists two of them.
#[test]
fn seven_cards_are_put_back_in_order_in_time() {
    let bears: Vec<Printed> = (0..6)
        .map(|i| -> Printed {
            let name: &'static str = Box::leak(format!("Bear Number {i}").into_boxed_str());
            (name, "Creature — Bear", "{1}{B}", "2/2", "")
        })
        .collect();
    let mut mine = vec![VISION, SWAMP, WURM];
    mine.extend(&bears);
    let cards = Match::new(&mine, &[FOREST]);
    let mut library = vec![at("Great Wurm", json!({}))];
    library.extend(bears.iter().map(|bear| at(bear.0, json!({}))));
    library.extend(vec![at("Swamp", json!({})); 8]);
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "hand": [at("Long Vision", json!({}))],
             "battlefield": vec![at("Swamp", json!({})); 3], "library": library},
            {"playerId": "opponent", "life": 20, "library": vec![at("Forest", json!({})); 12]},
        ],
    });
    let mut caster = Caster::new(cards.timed_agent(2.0), "Long Vision");
    let counters = caster.plays(&cards, &there);
    println!("{:?} in {:?}: {counters}", caster.taken, caster.spent);
    assert_eq!(caster.taken.len(), 7);
    assert!(counters.contains("look.weighed"), "{counters}");
    assert!(caster.spent < Duration::from_secs(4), "{:?}", caster.spent);
}
