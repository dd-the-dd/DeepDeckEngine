//! "You may sacrifice a creature. When you do, ...": the net makes it in two moves, and the agent answers the Engine for the
//! whole ability: which creature goes, then what is destroyed.

use crate::{Match, Printed, answer, asked, at, nothing};
use serde_json::{Value, json};

const SPEAKER: Printed = (
    "Hive Speaker",
    "Legendary Planeswalker — Speaker",
    "{1}{B}{G}",
    "3",
    "−2: You may sacrifice a creature. When you do, destroy target creature or planeswalker.",
);
const RAT: Printed = ("Rat", "Creature — Rat", "{B}", "1/1", "");
const ELK: Printed = ("Elk", "Creature — Elk", "{3}{G}", "5/5", "");
const WALL: Printed = ("Wall", "Creature — Wall", "{1}{G}", "0/2", "");
const GIANT: Printed = ("Giant", "Creature — Giant", "{6}{G}", "9/9", "Trample");
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");

fn named(names: &[&str]) -> Vec<Value> {
    names.iter().map(|n| at(n, json!({}))).collect()
}

/// The Giant wins next turn: only the ability stops it, at the price of the Rat.
#[test]
fn a_creature_is_given_up_then_the_right_one_destroyed() {
    let cards = Match::new(&[SPEAKER, RAT, ELK, SWAMP], &[GIANT, WALL, SWAMP]);
    let mut mine = named(&["Rat", "Elk"]);
    mine.push(at("Hive Speaker", json!({"counters": {"loyalty": 3}})));
    let there = json!({
    "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 2, "battlefield": mine, "library": named(&["Swamp"; 12])},
        {"playerId": "opponent", "life": 20, "battlefield": named(&["Giant", "Wall"]), "library": named(&["Swamp"; 12])},
    ]});
    let agent = cards.agent();
    let (mut said, mut left) = (vec![], None);
    cards.play_turns(&there, 2, |state, request| {
        agent.remember_stack(&asked(state, request));
        if state.active_player != 0 {
            let names = |player: usize| -> Vec<String> {
                let cards = &state.players[player].battlefield;
                cards.iter().map(|c| c.definition.name.clone()).collect()
            };
            left = Some([names(0), names(1)]);
            return None;
        }
        if request.player_id != "me" {
            return Some(nothing(request));
        }
        let taken = answer(&agent, state, request);
        said.push(format!("{}: {}", request.id, request.options[taken].label));
        Some(taken)
    });
    let [mine, theirs] = left.expect("the turn of the other player begins");
    let there = |cards: &[String], card: &str| cards.iter().any(|c| c == card);
    let why = format!("{mine:?} {theirs:?} {said:#?}");
    assert!(!there(&theirs, "Giant") && there(&theirs, "Wall"), "{why}");
    assert!(!there(&mine, "Rat") && there(&mine, "Elk"), "{why}");
}
