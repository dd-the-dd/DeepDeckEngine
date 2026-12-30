//! My commander: cast from the command zone, put back there or not by what it is worth, and an attack that wins by the 21
//! combat damage alone.

use crate::{Match, Printed, answer, at, nothing};
use deepdeck_engine_runtime::engine::{ActionKind, CommanderDamage, DecisionKind};
use serde_json::json;

const FIST: Printed = (
    "Jerrard of the Closed Fist",
    "Legendary Creature — Human Knight",
    "{3}{R}{G}{G}",
    "6/5",
    "",
);
const HOUND: Printed = (
    "Isamaru, Hound of Konda",
    "Legendary Creature — Dog",
    "{W}",
    "2/2",
    "",
);
const WURM: Printed = ("Craw Wurm", "Creature — Wurm", "{4}{G}{G}", "6/4", "");
const MURDER: Printed = (
    "Murder",
    "Instant",
    "{1}{B}{B}",
    "",
    "Destroy target creature.",
);
const PLAINS: Printed = ("Plains", "Basic Land — Plains", "", "", "{T}: Add {W}.");
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");

#[test]
fn v5_casts_its_commander_from_the_command_zone() {
    let cards = Match::led(HOUND, &[PLAINS], &[SWAMP]);
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 40, "library": vec![at("Plains", json!({})); 10],
             "command": [at(HOUND.0, json!({}))],
             "battlefield": [at("Plains", json!({})), at("Plains", json!({}))]},
            {"playerId": "opponent", "life": 40, "library": vec![at("Swamp", json!({})); 10]},
        ],
    });
    let agent = cards.agent();
    let mut played = false;
    cards.play(&there, |state, request| {
        if request.player_id != "me" {
            return Some(nothing(request));
        }
        let taken = answer(&agent, state, request);
        let option = &request.options[taken];
        played |= option.kind == ActionKind::CastSpell
            && option.decisions.get("castSourceZone") == Some(&json!("commandZone"));
        Some(taken)
    });
    assert!(played, "the commander stayed in the command zone");
}

#[test]
fn v5_puts_a_dead_commander_back_in_the_command_zone() {
    let cards = Match::led(HOUND, &[PLAINS], &[MURDER, SWAMP]);
    let there = json!({
        "turnNumber": 6, "activePlayerId": "opponent", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 40, "library": vec![at("Plains", json!({})); 10],
             "battlefield": [at(HOUND.0, json!({})), at("Plains", json!({})), at("Plains", json!({}))]},
            {"playerId": "opponent", "life": 40, "library": vec![at("Swamp", json!({})); 10],
             "hand": [at("Murder", json!({}))],
             "battlefield": [at("Swamp", json!({})), at("Swamp", json!({})), at("Swamp", json!({}))]},
        ],
    });
    let agent = cards.agent();
    let mut put_back = None;
    cards.play(&there, |state, request| {
        if request.player_id != "me" {
            let murder = request
                .options
                .iter()
                .position(|o| o.kind == ActionKind::CastSpell);
            return Some(murder.unwrap_or_else(|| nothing(request)));
        }
        if request.kind != DecisionKind::ReplacementChoice {
            return Some(nothing(request));
        }
        let taken = answer(&agent, state, request);
        put_back = Some(request.options[taken].kind == ActionKind::MoveCommanderToCommandZone);
        None
    });
    assert_eq!(put_back, Some(true));
}

/// Whether v5 attacks with its only blocker, a commander that has dealt `dealt` already, while the attack back would kill it.
fn attacks_after(dealt: i32) -> bool {
    let cards = Match::led(FIST, &[PLAINS], &[WURM, SWAMP]);
    let there = json!({
        "turnNumber": 9, "activePlayerId": "me", "step": "beginningOfCombat",
        "players": [
            {"playerId": "me", "life": 5, "library": vec![at("Plains", json!({})); 10],
             "battlefield": [at(FIST.0, json!({})), at("Plains", json!({}))]},
            {"playerId": "opponent", "life": 40, "library": vec![at("Swamp", json!({})); 10],
             "battlefield": [at("Craw Wurm", json!({"tapped": true})), at("Swamp", json!({}))]},
        ],
    });
    let agent = cards.agent();
    let mut attacked = None;
    cards.play(&there, |state, request| {
        if request.player_id != "me" || request.kind != DecisionKind::Attackers {
            return Some(nothing(request));
        }
        let mut state = state.clone();
        let chief = state.commanders[0].clone();
        state.players[1].commander_damage.push(CommanderDamage {
            commander_id: chief.card_instance_id,
            commander_name: chief.name,
            owner_id: "me".into(),
            controller_id: "me".into(),
            amount: dealt,
        });
        let taken = answer(&agent, &state, request);
        attacked = Some(request.options[taken].attacker_id.is_some());
        None
    });
    attacked.expect("my attackers")
}

#[test]
fn v5_attacks_for_the_twenty_first_damage() {
    assert!(attacks_after(15), "six more make 21");
    assert!(!attacks_after(14), "six more make 20");
}
