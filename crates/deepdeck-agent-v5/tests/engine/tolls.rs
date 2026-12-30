//! "Sacrifice it unless you sacrifice any number of creatures with total power 12 or greater": when the creature is played, and
//! what is given up for it.

use crate::{Match, Printed, answer, asked, at, nothing};
use deepdeck_engine_runtime::engine::{ActionKind, DecisionKind};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const DREADNOUGHT: Printed = (
    "Phyrexian Dreadnought",
    "Artifact Creature — Phyrexian Dreadnought",
    "{1}",
    "12/12",
    "Trample\nWhen this creature enters, sacrifice it unless you sacrifice any number of creatures with total power 12 or greater.",
);
const ORB: Printed = (
    "Torpor Orb",
    "Artifact",
    "{2}",
    "",
    "Creatures entering don't cause abilities to trigger.",
);
const WALL: Printed = (
    "Old Wall",
    "Creature — Wall",
    "{6}",
    "12/1",
    "This creature can't attack or block.",
);
const TITAN: Printed = ("Titan", "Creature — Giant", "{9}", "14/14", "Trample");
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");

fn named(names: &[&str]) -> Vec<Value> {
    names.iter().map(|n| at(n, json!({}))).collect()
}

fn position(board: &[&str]) -> Value {
    json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "hand": named(&["Phyrexian Dreadnought"]), "battlefield": named(board), "library": named(&["Mountain"; 12])},
            {"playerId": "opponent", "life": 20, "library": named(&["Mountain"; 12])},
        ],
    })
}

/// Whether Dreadnought is played this turn from this board.
fn played(board: &[&str]) -> bool {
    let cards = Match::new(&[DREADNOUGHT, ORB, WALL, TITAN, MOUNTAIN], &[MOUNTAIN]);
    let agent = cards.agent();
    let mut cast = false;
    cards.play(&position(board), |state, request| {
        if cast || request.kind != DecisionKind::Priority || request.player_id != "me" {
            return (!cast).then(|| nothing(request));
        }
        let taken = answer(&agent, state, request);
        cast = request.options[taken].kind == ActionKind::CastSpell;
        Some(taken)
    });
    cast
}

/// What is given up for Dreadnought, once it is played.
fn paid(board: &[&str]) -> Vec<String> {
    let cards = Match::new(&[DREADNOUGHT, ORB, WALL, TITAN, MOUNTAIN], &[MOUNTAIN]);
    let agent = cards.agent();
    let (mut cast, mut answered, mut gone) = (false, false, vec![]);
    // (up to my next turn, when I am asked again)
    cards.play_turns(&position(board), 3, |state, request| {
        if request.kind == DecisionKind::ResolutionChoice {
            answered = true;
            return Some(answer(&agent, state, request));
        }
        if answered {
            let there = &state.players[0].graveyard;
            gone = there.iter().map(|c| c.definition.name.clone()).collect();
            return None;
        }
        if cast {
            return Some(nothing(request));
        }
        cast = true;
        let options = &request.options;
        options.iter().position(|o| o.kind == ActionKind::CastSpell)
    });
    gone
}

#[test]
fn it_is_not_played_to_be_sacrificed() {
    assert!(!played(&["Mountain"]));
}

#[test]
fn it_is_played_when_its_trigger_is_stopped() {
    assert!(played(&["Mountain", "Torpor Orb"]));
}

#[test]
fn what_is_worth_less_is_given_up() {
    assert_eq!(paid(&["Mountain", "Old Wall"]), ["Old Wall"]);
    assert_eq!(paid(&["Mountain", "Titan"]), ["Phyrexian Dreadnought"]);
}

/// Fourteen different creatures of power 1 to 3, tapped, and Dreadnought: thousands of sets reach twelve. The answer comes in
/// its two seconds, and is one of the Engine's.
#[test]
fn many_different_creatures_are_weighed_in_time() {
    let bears: Vec<Printed> = (0..14)
        .map(|i| -> Printed {
            let name: &'static str = Box::leak(format!("Bear Number {i}").into_boxed_str());
            let size = ["1/1", "2/2", "3/3"][i % 3];
            (name, "Creature — Bear", "{1}{R}", size, "")
        })
        .collect();
    let mut mine = vec![DREADNOUGHT, MOUNTAIN];
    mine.extend(&bears);
    let cards = Match::new(&mine, &[MOUNTAIN]);
    let agent = cards.timed_agent(2.0);
    let mut board = vec![at("Mountain", json!({}))];
    board.extend(bears.iter().map(|bear| at(bear.0, json!({"tapped": true}))));
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "postcombatMain",
        "players": [
            {"playerId": "me", "life": 20, "hand": named(&["Phyrexian Dreadnought"]), "battlefield": board, "library": named(&["Mountain"; 12])},
            {"playerId": "opponent", "life": 20, "library": named(&["Mountain"; 12])},
        ],
    });
    let (mut spent, mut seen) = (vec![], false);
    cards.play(&there, |state, request| {
        let mut timed = || {
            // (the first answer makes the net, the second is timed)
            answer(&agent, state, request);
            let began = Instant::now();
            let taken = answer(&agent, state, request);
            spent.push(began.elapsed());
            taken
        };
        if request.kind == DecisionKind::ResolutionChoice {
            // (too many sets to list: one option asks for the set, once it is taken)
            assert_eq!(request.options.len(), 2);
            let index = timed();
            let taken = &request.options[index];
            let creature = state.players[0]
                .battlefield
                .iter()
                .find(|c| c.definition.name == "Phyrexian Dreadnought");
            let creature = &creature.expect("it entered").instance_id;
            if let Some((_, given)) = &*agent.to_give.borrow() {
                // (it pays for itself, and goes as when nothing is given up)
                assert!(
                    !given.iter().any(|id| *id == *creature.as_str()),
                    "{given:?}"
                );
            }
            assert!(
                taken.kind == ActionKind::DeclinePayment || agent.to_give.borrow().is_some(),
                "nothing is to be given up"
            );
            let said = format!("{:?}", agent.explanation.borrow());
            assert!(said.contains("give up Bear"), "{said}");
            assert!(
                !said.contains("+ Phyrexian") && !said.contains("up Phyrexian"),
                "{said}"
            );
            seen = true;
            return None;
        }
        timed(); // (to cast it or not: a payment is read in each line that does)
        let options = &request.options;
        options.iter().position(|o| o.kind == ActionKind::CastSpell)
    });
    let counters = format!("{:?}", agent.value_counters.borrow());
    let said = agent.explanation.borrow().clone();
    println!("{spent:?} {counters} {said:?}");
    assert!(seen && counters.contains("toll.weighed"), "{counters}");
    assert!(!counters.contains("toll.unread"), "{counters}");
    let most = spent.iter().max().expect("two answers");
    assert!(*most < Duration::from_secs(4), "{spent:?}");
}

/// Thirteen walls that do nothing, each enough by itself: too many sets to list. The one weighed is the one given up, when the
/// Engine asks for it.
#[test]
fn the_set_weighed_answers_the_question_that_follows() {
    let walls: Vec<Printed> = (0..13)
        .map(|i| -> Printed {
            let name: &'static str = Box::leak(format!("Wall Number {i}").into_boxed_str());
            (name, WALL.1, WALL.2, WALL.3, WALL.4)
        })
        .collect();
    let mut mine = vec![DREADNOUGHT, MOUNTAIN];
    mine.extend(&walls);
    let cards = Match::new(&mine, &[MOUNTAIN]);
    let agent = cards.agent();
    let mut board = vec!["Mountain"];
    board.extend(walls.iter().map(|wall| wall.0));
    let (mut cast, mut given) = (false, None);
    cards.play_turns(&position(&board), 1, |state, request| {
        if request.kind != DecisionKind::ResolutionChoice {
            if cast {
                return Some(nothing(request));
            }
            cast = true;
            let options = &request.options;
            return options.iter().position(|o| o.kind == ActionKind::CastSpell);
        }
        if request.choice.is_none() {
            return Some(answer(&agent, state, request));
        }
        let ids = agent.make_decision(&asked(state, request));
        let ids = ids.get("cardInstanceIds").items().iter();
        let names = ids.map(|id| {
            let mut there = state.players[0].battlefield.iter();
            let card = there.find(|c| c.instance_id == id.py_str());
            card.expect("a permanent of mine").definition.name.clone()
        });
        given = Some(names.collect::<Vec<_>>());
        None
    });
    let given =
        given.unwrap_or_else(|| panic!("nothing is given: {:?}", agent.explanation.borrow()));
    assert!(
        matches!(&given[..], [wall] if wall.starts_with("Wall")),
        "{given:?}"
    );
    let counters = format!("{:?}", agent.value_counters.borrow());
    assert!(counters.contains("given.planned"), "{counters}");
}
