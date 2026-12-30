//! "Seven mana in any combination of colors": how much of each color, answered by what the mana pays for.

use crate::{Match, Printed, answer, asked, at, nothing};
use deepdeck_agent_v5::agent::value::TreeAgent;
use deepdeck_engine_runtime::engine::{
    DecisionProvider, EngineDecisionRequest, EngineError, GameState,
};
use serde_json::json;

const RITUAL: Printed = (
    "Seven Colors",
    "Sorcery",
    "{R}",
    "",
    "Add seven mana in any combination of colors.",
);
const GIANT: Printed = (
    "Tide Giant",
    "Creature — Giant",
    "{3}{U}{U}{U}{U}",
    "9/9",
    "",
);
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");

/// Casts the ritual, then gives the numbers the agent says.
struct Sharing<'a> {
    agent: &'a TreeAgent,
    said: Vec<(String, i32)>,
}

impl DecisionProvider for Sharing<'_> {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if request.player_id == "me" && !self.said.is_empty() {
            return Err(EngineError::new("the shares are said"));
        }
        let cast = request
            .options
            .iter()
            .position(|option| option.label.contains("Seven Colors"));
        Ok(cast.unwrap_or_else(|| {
            if request.options.len() == 1 {
                answer(self.agent, state, request)
            } else {
                nothing(request)
            }
        }))
    }

    fn choose_number(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        let taken = self.agent.make_decision(&asked(state, request));
        let number = taken.get("numberValue").num().expect("a number") as i32;
        self.said.push((request.id.clone(), number));
        Ok(number)
    }
}

/// How much blue the agent shares, with these cards in hand beside the ritual.
fn blue_shared(cards: &Match, agent: &TreeAgent, hand: &[&str]) -> i32 {
    let mut held = vec![at("Seven Colors", json!({}))];
    held.extend(hand.iter().map(|name| at(name, json!({}))));
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "hand": held,
             "library": vec![at("Mountain", json!({})); 10], "battlefield": [at("Mountain", json!({}))]},
            {"playerId": "opponent", "life": 20, "library": vec![at("Mountain", json!({})); 10]},
        ],
    });
    let mut engine = cards.engine(&there);
    let last = engine.state().turn_number + 1;
    let mut sharing = Sharing {
        agent,
        said: vec![],
    };
    let _ = engine.run_next_turn_dyn(&mut sharing, last);
    let blue = sharing.said.iter().find(|(id, _)| id.ends_with(":U"));
    blue.map_or(0, |(_, number)| *number)
}

/// Ten dearer cards, each paid for by its own share of the seven mana, come before the one that wins: its share is tried too.
#[test]
fn the_share_that_wins_is_found_behind_many_others() {
    const PAID: [&str; 10] = [
        "WWWWWWW", "BBBBBBB", "RRRRRRR", "GGGGGGG", "WWWWWWB", "WWWWWWR", "WWWWWWG", "BBBBBBR",
        "BBBBBBG", "RRRRRRG",
    ];
    fn kept(text: String) -> &'static str {
        Box::leak(text.into_boxed_str())
    }
    let idle: Vec<Printed> = PAID
        .iter()
        .map(|colours| -> Printed {
            let cost: String = colours.chars().map(|c| format!("{{{c}}}")).collect();
            let name = kept(format!("Idle {colours}"));
            (name, "Enchantment", kept(cost), "", "")
        })
        .collect();
    let giant = (
        "Blue Giant",
        "Creature — Giant",
        "{U}{U}{U}{U}{U}{U}",
        "9/9",
        "",
    );
    let mut mine = vec![RITUAL, giant, MOUNTAIN];
    mine.extend(&idle);
    let cards = Match::new(&mine, &[MOUNTAIN]);
    let agent = cards.agent_playing(500);
    let mut hand: Vec<&str> = idle.iter().map(|card| card.0).collect();
    hand.push("Blue Giant");
    let blue = blue_shared(&cards, &agent, &hand);
    let counters = agent.value_counters.borrow();
    assert!(
        blue >= 6,
        "{blue} {counters:?} {:?} {:?}",
        agent.explanation.borrow(),
        agent.value_errors.borrow()
    );
    // (the ways not tried are counted)
    assert!(
        format!("{counters:?}").contains("mana.untried"),
        "{counters:?}"
    );
}

#[test]
fn the_mana_shared_pays_for_the_card_in_hand() {
    let cards = Match::new(&[RITUAL, GIANT, MOUNTAIN], &[MOUNTAIN]);
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "hand": [at("Seven Colors", json!({})), at("Tide Giant", json!({}))],
             "library": vec![at("Mountain", json!({})); 10], "battlefield": [at("Mountain", json!({}))]},
            {"playerId": "opponent", "life": 20, "library": vec![at("Mountain", json!({})); 10]},
        ],
    });
    let agent = cards.agent();
    let mut engine = cards.engine(&there);
    let last = engine.state().turn_number + 1;
    let mut sharing = Sharing {
        agent: &agent,
        said: vec![],
    };
    let _ = engine.run_next_turn_dyn(&mut sharing, last);
    let blue = sharing.said.iter().find(|(id, _)| id.ends_with(":U"));
    assert!(
        blue.is_some_and(|(_, number)| *number >= 4),
        "{:?} {:?}",
        sharing.said,
        agent.value_errors.borrow()
    );
}
