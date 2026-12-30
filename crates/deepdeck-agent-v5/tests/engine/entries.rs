//! A land that enters untapped for 2 life: paid for when the mana is needed now, not when it is not.

use crate::{Match, Printed, answer, at, nothing};
use deepdeck_engine_runtime::engine::DecisionKind;
use serde_json::{Value, json};

const VENT: Printed = (
    "Steam Vents",
    "Land — Island Mountain",
    "",
    "",
    "({T}: Add {U} or {R}.)\nAs this land enters, you may pay 2 life. If you don't, it enters tapped.",
);
const BOLT: Printed = (
    "Lightning Bolt",
    "Instant",
    "{R}",
    "",
    "Lightning Bolt deals 3 damage to any target.",
);
const GIANT: Printed = ("Hill Giant", "Creature — Giant", "{3}{R}", "3/3", "");

/// What the agent says as the land the script plays enters.
fn said(hand: &str, theirs: i64) -> String {
    let cards = Match::new(&[VENT, BOLT, GIANT], &[VENT]);
    let named = |names: &[&str]| -> Vec<Value> { names.iter().map(|n| at(n, json!({}))).collect() };
    let there = json!({"turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 6, "hand": named(&["Steam Vents", hand]), "library": named(&["Hill Giant"; 12])},
        {"playerId": "opponent", "life": theirs, "library": named(&["Steam Vents"; 12])},
    ]});
    let agent = cards.agent();
    let mut out = None;
    let mut seen: Vec<String> = vec![];
    cards.play(&there, |state, request| {
        let labels: Vec<&str> = request.options.iter().map(|o| o.label.as_str()).collect();
        seen.push(format!("{} {}: {labels:?}", request.player_id, request.id));
        if request.player_id != "me" {
            return Some(nothing(request));
        }
        if request.kind == DecisionKind::Priority {
            let land = request
                .options
                .iter()
                .position(|o| o.label.contains("Steam Vents"));
            return Some(land.unwrap_or_else(|| nothing(request)));
        }
        if !request.id.contains("optionalLifePayment") {
            return Some(nothing(request));
        }
        let taken = answer(&agent, state, request);
        out = Some(request.options[taken].label.clone());
        None
    });
    let counters = agent.value_counters.borrow().clone();
    assert!(
        counters.keys().any(|k| *k == *"entry.weighed"),
        "{counters:?} {:?} {seen:#?}",
        agent.value_errors.borrow()
    );
    out.expect("it is asked")
}

#[test]
fn life_is_paid_for_the_mana_that_wins() {
    let said = said("Lightning Bolt", 3);
    assert!(said.contains("Pay"), "{said}");
}

#[test]
fn life_is_not_paid_for_mana_nothing_needs() {
    let said = said("Hill Giant", 20);
    assert!(!said.contains("Pay"), "{said}");
}
