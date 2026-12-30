//! "You may sacrifice any number of creatures" with too many creatures to list the sets: the agent answers with a set.

use crate::{Match, Printed, asked, at, nothing};
use deepdeck_engine_runtime::engine::{ActionKind, DecisionKind};
use serde_json::{Value, json};

const DEVOURER: Printed = (
    "Great Devourer",
    "Creature — Fungus",
    "{G}",
    "4/4",
    "Devour 2 (As this creature enters, you may sacrifice any number of creatures. It enters with twice that many +1/+1 counters on it.)",
);
const TITAN: Printed = ("Titan", "Creature — Giant", "{9}", "14/14", "Trample");
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");

#[test]
fn what_is_worth_less_than_its_counters_is_given_up() {
    let walls: Vec<Printed> = (0..13)
        .map(|i| -> Printed {
            let name: &'static str = Box::leak(format!("Wall Number {i}").into_boxed_str());
            let text = "This creature can't attack or block.";
            (name, "Creature — Wall", "{G}", "0/1", text)
        })
        .collect();
    let mut mine = vec![DEVOURER, TITAN, FOREST];
    mine.extend(&walls);
    let cards = Match::new(&mine, &[FOREST]);
    let agent = cards.agent();
    let mut board = vec![at("Forest", json!({})), at("Titan", json!({}))];
    board.extend(walls.iter().map(|wall| at(wall.0, json!({}))));
    let library = |n| -> Vec<Value> { (0..n).map(|_| at("Forest", json!({}))).collect() };
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "hand": [at("Great Devourer", json!({}))], "battlefield": board, "library": library(12)},
            {"playerId": "opponent", "life": 40, "library": library(12)},
        ],
    });
    // (forty: the Titan and what it grew to take it on the next turn, neither does without the other)
    let (mut cast, mut given) = (false, None);
    cards.play(&there, |state, request| {
        if request.kind == DecisionKind::ReplacementChoice {
            assert!(request.options.len() <= 64, "{}", request.options.len());
            let ids = agent.make_decision(&asked(state, request));
            let ids = ids.get("cardInstanceIds").items().iter();
            let names = ids.map(|id| {
                let mut there = state.players[0].battlefield.iter();
                let card = there.find(|c| c.instance_id == id.py_str());
                card.expect("a creature of mine").definition.name.clone()
            });
            given = Some(names.collect::<Vec<_>>());
            return None;
        }
        if cast {
            return Some(nothing(request));
        }
        cast = true;
        let options = &request.options;
        options.iter().position(|o| o.kind == ActionKind::CastSpell)
    });
    let counters = format!("{:?}", agent.value_counters.borrow());
    let given = given.expect("it is asked");
    assert!(
        counters.contains("given.weighed"),
        "{counters} {:?}",
        agent.value_errors.borrow()
    );
    assert!(
        !given.is_empty() && !given.contains(&"Titan".to_string()),
        "{given:?} {:?}",
        agent.explanation.borrow()
    );
}
