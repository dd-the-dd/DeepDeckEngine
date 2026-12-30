//! Triggers put on the stack together: the agent chooses the order worth the most, whatever order they came in.

use crate::{Match, Printed, answer, at, nothing};
use serde_json::json;

const HERALD: Printed = (
    "Kind Herald",
    "Creature — Bird",
    "{1}{G}",
    "1/1",
    "At the beginning of your end step, draw a card.",
);
const BURDEN: Printed = (
    "Heavy Burden",
    "Creature — Beast",
    "{1}{G}",
    "1/1",
    "At the beginning of your end step, discard a card.",
);
const WURM: Printed = ("Great Wurm", "Creature — Wurm", "{3}{G}", "6/6", "");
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");

#[test]
fn an_empty_hand_is_discarded_before_the_card_is_drawn() {
    let cards = Match::new(&[HERALD, BURDEN, WURM, FOREST], &[FOREST]);
    for board in [
        ["Kind Herald", "Heavy Burden"],
        ["Heavy Burden", "Kind Herald"],
    ] {
        let mut there: Vec<_> = board.iter().map(|name| at(name, json!({}))).collect();
        there.extend(vec![at("Forest", json!({})); 4]);
        let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "postcombatMain", "players": [
            {"playerId": "me", "life": 20, "battlefield": there, "library": vec![at("Great Wurm", json!({})); 12]},
            {"playerId": "opponent", "life": 20, "library": vec![at("Forest", json!({})); 12]}
        ]});
        let agent = cards.agent();
        let mut first = None;
        cards.play(&position, |state, request| {
            if !request.id.starts_with("triggerOrder:") {
                return Some(nothing(request));
            }
            assert_eq!(
                state.stack.len(),
                2,
                "both are seen while they are put in order"
            );
            let taken = answer(&agent, state, request);
            first = Some(request.options[taken].label.clone());
            None
        });
        let first = first.expect("the order was asked");
        assert!(first.contains("Heavy Burden"), "{first}");
        let counters = agent.value_counters.borrow().clone();
        assert!(
            counters.keys().any(|k| *k == *"order.weighed"),
            "{counters:?}"
        );
    }
}
