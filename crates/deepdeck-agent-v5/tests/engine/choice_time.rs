//! What is asked as a card resolves has the time of a decision, whatever is weighed to answer it, and is answered by the best of
//! what was weighed when the time ends.

use crate::picks::Caster;
use crate::{Match, Printed, at};
use deepdeck_agent_v5::agent::value::TreeAgent;
use serde_json::{Value, json};
use std::cell::Cell;
use std::rc::Rc;

const SECONDS: f64 = 2.0;
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");
const ORDER: Printed = (
    "Call of the Wild Ones",
    "Sorcery",
    "{G}",
    "",
    "Search your library for a creature card, put it onto the battlefield, then shuffle.",
);
const WURM: Printed = (
    "Great Wurm",
    "Creature — Wurm",
    "{6}{G}{G}",
    "8/8",
    "Trample",
);
const LOOT: Printed = (
    "Long Thought",
    "Sorcery",
    "{G}",
    "",
    "Draw two cards, then discard two cards.",
);

fn bears() -> Vec<Printed> {
    (0..12)
        .map(|i| -> Printed {
            let name: &'static str = Box::leak(format!("Bear Number {i}").into_boxed_str());
            (name, "Creature — Bear", "{1}{G}", "2/2", "")
        })
        .collect()
}

#[test]
fn all_that_is_weighed_for_a_question_shares_its_time() {
    let cards = Match::new(&[FOREST], &[FOREST]);
    let clock = Rc::new(Cell::new(100.0));
    let agent = cards.clocked_agent(SECONDS, clock.clone(), 0.0);
    agent.comes();
    assert!(!agent.late());
    clock.set(101.5);
    agent.begins(); // (a first reading failed: a second one begins)
    assert!(!agent.late());
    clock.set(101.9);
    agent.begins();
    assert!(agent.late());
    clock.set(107.0);
    agent.comes(); // (the next question)
    assert!(!agent.late());
}

/// What the spell takes, the seconds its answers took by the agent's clock, and the counters.
fn taken(
    spell: Printed,
    library: &[&str],
    hand: &[&str],
    agent: impl Fn(&Match, Rc<Cell<f64>>) -> TreeAgent,
) -> (Vec<String>, f64, String) {
    let bears = bears();
    let mut mine = vec![spell, WURM, FOREST];
    mine.extend(&bears);
    let cards = Match::new(&mine, &[FOREST]);
    let row = |names: &[&str]| -> Vec<Value> { names.iter().map(|n| at(n, json!({}))).collect() };
    let mut held = row(&[spell.0]);
    held.extend(row(hand));
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "hand": held, "battlefield": row(&["Forest"; 2]), "library": row(library)},
            {"playerId": "opponent", "life": 20, "library": row(&["Forest"; 12])},
        ],
    });
    let clock = Rc::new(Cell::new(0.0));
    let mut caster = Caster::new(agent(&cards, clock.clone()), spell.0);
    caster.clock = Some(clock);
    let counters = caster.plays(&cards, &there);
    (caster.taken.clone(), caster.longest, counters)
}

#[test]
fn a_card_is_searched_for_within_the_time() {
    let mut library = vec!["Forest"; 6];
    let bears = bears();
    library.extend(bears.iter().map(|bear| bear.0));
    library.push("Great Wurm");
    // (a clock ten times slower, then one that leaves no time after the first look)
    for step in [0.0001, 0.001, 0.01, 0.1] {
        let (taken, longest, counters) = taken(ORDER, &library, &[], slow(step));
        println!("BENCH search, step {step}: {taken:?} in {longest:.3} s");
        assert_eq!(taken, ["Great Wurm"], "step {step}: {counters}");
        assert!(
            longest <= SECONDS + 10.0 * step,
            "step {step}: {longest} s, {counters}"
        );
    }
}

#[test]
fn cards_are_discarded_within_the_time() {
    let bears = bears();
    let hand: Vec<&str> = bears[..5].iter().map(|bear| bear.0).collect();
    for step in [0.001, 0.05] {
        let (_, longest, counters) = taken(LOOT, &["Forest"; 8], &hand, slow(step));
        println!("BENCH discard, step {step}: {longest:.3} s, {counters}");
        assert!(counters.contains("discard.weighed"), "{counters}");
        assert!(
            longest <= SECONDS + 10.0 * step,
            "step {step}: {longest} s, {counters}"
        );
    }
}

/// An agent whose clock goes on by `step` each time it is read.
fn slow(step: f64) -> impl Fn(&Match, Rc<Cell<f64>>) -> TreeAgent {
    move |cards, clock| cards.clocked_agent(SECONDS, clock, step)
}

/// The time spent waiting for a net is taken from the search.
#[test]
fn a_net_that_does_not_come_is_waited_for_within_the_time() {
    let bears = bears();
    let mut library = vec!["Forest"; 6];
    library.extend(bears.iter().map(|bear| bear.0));
    library.push("Great Wurm");
    let hand: Vec<&str> = bears[..5].iter().map(|bear| bear.0).collect();
    for (spell, library, hand) in [(ORDER, library, vec![]), (LOOT, vec!["Forest"; 8], hand)] {
        let (cards, longest, counters) = taken(spell, &library, &hand, |cards, clock| {
            cards.waiting_agent(SECONDS, clock, 0.001)
        });
        println!(
            "BENCH net late, {}: {cards:?} in {longest:.3} s, {counters}",
            spell.0
        );
        assert!(longest <= SECONDS, "{longest} s, {counters}");
        if spell.0 == ORDER.0 {
            assert_eq!(cards, ["Great Wurm"], "{counters}");
        }
    }
}
