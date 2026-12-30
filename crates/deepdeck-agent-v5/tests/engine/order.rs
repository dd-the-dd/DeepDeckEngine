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

const HEALER: Printed = (
    "Small Healer",
    "Creature — Cleric",
    "{1}{G}",
    "1/1",
    "At the beginning of your end step, you gain 1 life.",
);
const DOCTOR: Printed = (
    "Great Doctor",
    "Creature — Cleric",
    "{2}{G}",
    "1/1",
    "At the beginning of your end step, you gain 2 life.",
);
const STING: Printed = (
    "Small Sting",
    "Creature — Insect",
    "{1}{G}",
    "1/1",
    "At the beginning of your end step, each opponent loses 1 life.",
);
const VENOM: Printed = (
    "Great Venom",
    "Creature — Insect",
    "{2}{G}",
    "1/1",
    "At the beginning of your end step, each opponent loses 2 life.",
);
const SCHOLAR: Printed = (
    "Old Scholar",
    "Creature — Human",
    "{3}{G}",
    "1/1",
    "At the beginning of your end step, draw two cards.",
);

/// Seven triggers have 5040 orders: they are looked at for as long as there is time, not all of them.
#[test]
fn seven_triggers_are_put_in_order_in_time() {
    let mine = [
        HERALD, BURDEN, HEALER, DOCTOR, STING, VENOM, SCHOLAR, WURM, FOREST,
    ];
    let cards = Match::new(&mine, &[FOREST]);
    let mut there: Vec<_> = mine[..7].iter().map(|card| at(card.0, json!({}))).collect();
    there.extend(vec![at("Forest", json!({})); 4]);
    let position = json!({"turnNumber": 5, "activePlayerId": "me", "step": "postcombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": there, "library": vec![at("Great Wurm", json!({})); 12]},
        {"playerId": "opponent", "life": 20, "library": vec![at("Forest", json!({})); 12]}
    ]});
    let agent = cards.timed_agent(2.0);
    let mut spent = None;
    cards.play(&position, |state, request| {
        if !request.id.starts_with("triggerOrder:") {
            return Some(nothing(request));
        }
        assert_eq!(request.options.len(), 7);
        let began = std::time::Instant::now();
        answer(&agent, state, request);
        spent = Some(began.elapsed().as_secs_f64());
        None
    });
    let spent = spent.expect("the order was asked");
    let counters = agent.value_counters.borrow().clone();
    assert!(
        counters.keys().any(|k| *k == *"order.weighed"),
        "{counters:?} {:?}",
        agent.value_errors.borrow()
    );
    assert!(spent < 4.0, "{spent} s {:?}", agent.explanation.borrow());
}
