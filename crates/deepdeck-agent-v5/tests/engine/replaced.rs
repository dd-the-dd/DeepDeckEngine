//! Which replacement applies first to life gained, and to damage dealt to me: answered by what each order comes to.

use crate::{Match, Printed, answer, at, nothing};
use deepdeck_engine_runtime::engine::DecisionKind;
use serde_json::json;

const ANGEL: Printed = (
    "Angel of Vitality",
    "Creature — Angel",
    "{2}{W}",
    "2/2",
    "Flying\nIf you would gain life, you gain that much life plus 1 instead.\nAngel of Vitality gets +2/+2 as long as you have 25 or more life.",
);
const REFLECTION: Printed = (
    "Boon Reflection",
    "Enchantment",
    "{4}{W}",
    "",
    "If you would gain life, you gain twice that much life instead.",
);
const BLESSING: Printed = (
    "Chaplain's Blessing",
    "Sorcery",
    "{W}",
    "",
    "You gain 5 life.",
);
const PLAINS: Printed = ("Plains", "Basic Land — Plains", "", "", "{T}: Add {W}.");
const TORBRAN: Printed = (
    "Torbran, Thane of Red Fell",
    "Legendary Creature — Dwarf Noble",
    "{1}{R}{R}{R}",
    "2/4",
    "If a red source you control would deal damage to an opponent or a permanent an opponent controls, it deals that much damage plus 2 instead.",
);
const FURNACE: Printed = (
    "Furnace of Rath",
    "Enchantment",
    "{1}{R}{R}{R}",
    "",
    "If a source would deal damage to a permanent or player, it deals double that damage to that permanent or player instead.",
);
const PIKER: Printed = (
    "Goblin Piker",
    "Creature — Goblin Warrior",
    "{1}{R}",
    "2/1",
    "",
);

#[test]
fn life_gained_is_replaced_in_the_order_that_gains_the_most() {
    let cards = Match::new(&[ANGEL, REFLECTION, BLESSING, PLAINS], &[PIKER]);
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 10, "hand": [at("Chaplain's Blessing", json!({}))],
             "library": vec![at("Plains", json!({})); 10], "battlefield": [
                at("Angel of Vitality", json!({})),
                at("Boon Reflection", json!({})),
                at("Plains", json!({})),
            ]},
            {"playerId": "opponent", "life": 20, "library": vec![at("Goblin Piker", json!({})); 10]},
        ],
    });
    let agent = cards.agent();
    let mut told = None;
    cards.play(&there, |state, request| {
        if request.player_id != "me" {
            return Some(nothing(request));
        }
        if request.kind == DecisionKind::ReplacementChoice {
            let taken = answer(&agent, state, request);
            told = Some(request.options[taken].label.clone());
            return None;
        }
        let cast = request
            .options
            .iter()
            .position(|o| o.label.contains("Chaplain's Blessing"));
        Some(cast.unwrap_or_else(|| nothing(request)))
    });
    // (5 + 1) * 2 = 12, not 5 * 2 + 1 = 11
    assert_eq!(told.as_deref(), Some("Apply Angel of Vitality"));
    let counters = agent.value_counters.borrow().clone();
    assert!(
        counters.keys().any(|k| *k == *"replaced.weighed"),
        "{counters:?} {:?}",
        agent.value_errors.borrow()
    );
}

/// What I answer when a Goblin of 2 power hits me through Torbran and the Furnace.
fn hit_at(life: i64) -> Option<String> {
    let cards = Match::new(&[PLAINS], &[TORBRAN, FURNACE, PIKER]);
    let there = json!({
        "turnNumber": 6, "activePlayerId": "opponent", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": life, "library": vec![at("Plains", json!({})); 10]},
            {"playerId": "opponent", "life": 20, "library": vec![at("Goblin Piker", json!({})); 10], "battlefield": [
                at("Torbran, Thane of Red Fell", json!({})),
                at("Furnace of Rath", json!({})),
                at("Goblin Piker", json!({})),
            ]},
        ],
    });
    let agent = cards.agent();
    let (mut told, mut attacks) = (None, false);
    cards.play(&there, |state, request| {
        if request.player_id == "me" && request.kind == DecisionKind::ReplacementChoice {
            let taken = answer(&agent, state, request);
            told = Some(request.options[taken].label.clone());
            return None;
        }
        let attack = request
            .options
            .iter()
            .position(|o| !attacks && o.label == "Attack with Goblin Piker");
        attacks |= attack.is_some();
        Some(attack.unwrap_or_else(|| nothing(request)))
    });
    told
}

#[test]
fn damage_to_me_is_replaced_in_the_order_that_deals_the_least() {
    // 2 * 2 + 2 = 6, not (2 + 2) * 2 = 8
    assert_eq!(hit_at(20).as_deref(), Some("Apply Furnace of Rath"));
    assert_eq!(hit_at(8).as_deref(), Some("Apply Furnace of Rath"));
}
