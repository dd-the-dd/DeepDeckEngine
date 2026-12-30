//! A counterspell is a spell: the other player may counter it in its turn. What v5 expects of its own must count it.

use crate::{Match, Printed, answer, at, nothing};
use deepdeck_engine_runtime::engine::DecisionKind;
use serde_json::{Value, json};

const COLOSSUS: Printed = ("Cheap Colossus", "Creature — Giant", "{R}", "9/9", "");
const COUNTERSPELL: Printed = (
    "Counterspell",
    "Instant",
    "{U}{U}",
    "",
    "Counter target spell.",
);
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");

fn many(name: &str, count: usize) -> Vec<Value> {
    vec![at(name, json!({})); count]
}

/// I cast a 9/9, the opponent counters it with two of its `islands`, and I hold a Counterspell: what v5 expects of
/// countering, and of letting the 9/9 be countered. The opponent has nothing but counterspells in its hand and its library.
fn expected(islands: usize) -> (f64, f64) {
    let cards = Match::new(
        &[COUNTERSPELL, COLOSSUS, MOUNTAIN, ISLAND],
        &[COUNTERSPELL, ISLAND],
    );
    let mut lands = many("Mountain", 1);
    lands.extend(many("Island", 2));
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": [at("Counterspell", json!({})), at("Cheap Colossus", json!({}))],
         "battlefield": lands, "library": many("Mountain", 12)},
        {"playerId": "opponent", "life": 20, "hand": many("Counterspell", 3),
         "battlefield": many("Island", islands), "library": many("Counterspell", 12)}
    ]});
    let agent = cards.agent();
    let (mut cast, mut stopped) = (false, false);
    let mut told: Option<Value> = None;
    cards.outcome(&there, |state, request| {
        let named = |what: &str| request.options.iter().position(|o| o.label.contains(what));
        let priority = request.kind == DecisionKind::Priority;
        if request.player_id != "me" {
            if priority && !stopped && state.stack.len() == 1 {
                stopped = true;
                return named("Counterspell").expect("it can counter");
            }
            return nothing(request);
        }
        if !cast && priority {
            cast = true;
            return named("Cheap Colossus").expect("the creature can be cast");
        }
        if stopped && told.is_none() && state.stack.len() == 2 {
            answer(&agent, state, request);
            let said = agent.last_decision_explanation().json(false);
            println!("{said}");
            told = Some(serde_json::from_str(&said).expect("an explanation is JSON"));
        }
        nothing(request)
    });
    let told = told.expect("v5 was asked");
    let moves = told["netPlan"]["tree"]["moves"]
        .as_array()
        .expect("the moves are weighed");
    let worth = |begins: &str| {
        let of = moves
            .iter()
            .find(|m| m[0].as_str().is_some_and(|n| n.starts_with(begins)));
        of.expect("this move is weighed")[1]
            .as_f64()
            .expect("a number")
    };
    (worth("Counter it with"), worth("Let "))
}

/// With two lands left it counters mine for sure, and the 9/9 is lost all the same; with none, the 9/9 resolves.
#[test]
fn my_counterspell_may_be_countered() {
    let (sure, lost) = expected(2);
    assert!(
        sure > lost + 0.1,
        "nobody can answer: {sure} against {lost}"
    );
    let (doubtful, lost) = expected(4);
    assert!(
        doubtful < lost + 0.05,
        "it is countered in its turn: {doubtful} against {lost}"
    );
}
