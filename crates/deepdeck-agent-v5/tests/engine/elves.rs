//! Craterhoof Behemoth paid with Heritage Druid's Elves: the net sees the mana, the agent wins with it, the Engine plays it.

use crate::{Match, Printed, answer, at, nothing};
use deepdeck_engine_runtime::engine::ActionKind;
use serde_json::{Value, json};

const DRUID: Printed = (
    "Heritage Druid",
    "Creature — Elf Druid",
    "{G}",
    "1/1",
    "Tap three untapped Elves you control: Add {G}{G}{G}.",
);
const ELF: Printed = ("Other Elf", "Creature — Elf Warrior", "{G}", "1/1", "");
const BEHEMOTH: Printed = (
    "Craterhoof Behemoth",
    "Creature — Beast",
    "{5}{G}{G}{G}",
    "5/5",
    "Haste\nWhen this creature enters, creatures you control gain trample and get +X/+X until end of turn, where X is the number of creatures you control.",
);
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");

/// Two lands and seven Elves make the eight mana with one Elf left; the Behemoth and it then deal 14 and 10. Nothing else
/// wins this turn, and the opponent's attack does on the next one.
#[test]
fn the_elves_pay_for_the_behemoth_on_the_turn_it_wins() {
    let ready = || json!({});
    wins(at("Heritage Druid", ready()), 6, ready, 2, 20);
}

/// The Druid and two Elves that arrived this turn pay with five lands (CR 302.6); the Behemoth alone deals 9.
#[test]
fn elves_that_arrived_this_turn_pay_too() {
    let arrived = || json!({"enteredThisTurn": true});
    wins(at("Heritage Druid", arrived()), 2, arrived, 5, 9);
}

/// I win with the Behemoth, from this Druid, that many other Elves and Forests, against that much life.
#[track_caller]
fn wins(druid: Value, elves: usize, state: fn() -> Value, forests: usize, life: i64) {
    let ogre: Printed = ("Ogre", "Creature — Ogre", "{2}", "9/9", "Trample");
    let cards = Match::new(&[DRUID, ELF, BEHEMOTH, FOREST], &[ogre, FOREST]);
    let agent = cards.agent();
    let mut board = vec![druid];
    board.extend((0..elves).map(|_| at("Other Elf", state())));
    board.extend((0..forests).map(|_| at("Forest", json!({}))));
    let library = |n| -> Vec<Value> { (0..n).map(|_| at("Forest", json!({}))).collect() };
    let there = json!({
        "turnNumber": 7, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 3, "hand": [at("Craterhoof Behemoth", json!({}))],
             "battlefield": board, "library": library(12)},
            {"playerId": "opponent", "life": life, "battlefield": [at("Ogre", json!({"tapped": true}))],
             "library": library(12)},
        ],
    });
    let mut said = vec![];
    let winner = cards.outcome(&there, |state, request| {
        if request.player_id != "me" {
            return nothing(request);
        }
        let taken = answer(&agent, state, request);
        let option = &request.options[taken];
        if option.kind != ActionKind::PassPriority {
            said.push(option.label.clone());
        }
        taken
    });
    assert_eq!(
        winner.as_deref(),
        Some("me"),
        "{said:?} {:?}",
        agent.explanation.borrow()
    );
}
