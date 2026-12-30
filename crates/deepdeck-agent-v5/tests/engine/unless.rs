//! A spell of mine that is countered unless I pay: paid for when it is worth more than the mana.

use crate::{Match, Printed, answer, asked, at, nothing};
use deepdeck_engine_runtime::engine::DecisionKind;
use serde_json::{Value, json};
use std::cell::RefCell;

const GIANT: Printed = ("Hill Giant", "Creature — Giant", "{3}{R}", "3/3", "");
const DENIAL: Printed = (
    "Small Denial",
    "Instant",
    "{U}",
    "",
    "Counter target spell unless its controller pays {1}.",
);
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");

fn named(name: &str, n: usize) -> Vec<Value> {
    vec![at(name, json!({})); n]
}

/// The giant is cast with five lands, the denial answers it: what the agent says with a land left.
#[test]
fn the_last_land_saves_the_giant() {
    let cards = Match::new(&[GIANT, MOUNTAIN], &[DENIAL, ISLAND]);
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "hand": named("Hill Giant", 1), "battlefield": named("Mountain", 5),
         "library": named("Mountain", 12)},
        {"playerId": "opponent", "life": 20, "hand": named("Small Denial", 1), "battlefield": named("Island", 1),
         "library": named("Island", 12)},
    ]});
    let agent = cards.agent();
    let (cast, said) = (RefCell::new(false), RefCell::new(None));
    cards.play(&there, |state, request| {
        agent.remember_stack(&asked(state, request));
        let of = |word: &str| request.options.iter().position(|o| o.label.contains(word));
        if request.id.starts_with("costPayment:") {
            assert_eq!(request.player_id, "me");
            let taken = answer(&agent, state, request);
            *said.borrow_mut() = Some(request.options[taken].label.clone());
            return None;
        }
        if request.kind == DecisionKind::Priority {
            let mine = request.player_id == "me";
            if mine && !*cast.borrow() {
                *cast.borrow_mut() = true;
                return of("Hill Giant");
            }
            if !mine && !state.stack.is_empty() {
                return Some(of("Small Denial").unwrap_or_else(|| nothing(request)));
            }
        }
        Some(nothing(request))
    });
    let counters = agent.value_counters.borrow().clone();
    let said = said.take().expect("the payment is asked");
    assert!(
        said.contains("Pay"),
        "{said} {:?}",
        agent.explanation.borrow()
    );
    assert!(
        counters.keys().any(|k| *k == *"unless.weighed"),
        "{counters:?} {:?}",
        agent.value_errors.borrow()
    );
}
