//! Carpet of Flowers: the mana it adds at my two main phases, in the Engine and in the net.

use crate::{Match, Printed, at, nothing, read};
use deepdeck_engine_runtime::engine::{DecisionKind, GameState};
use deepdeck_net::build::reader::marking_from_decision;
use deepdeck_net::build::turn::set_phase;
use deepdeck_net::zones::{engine_step, phase_place};
use deepdeck_net::{Ir, Live, Marking, ir, sym};
use serde_json::{Value, json};

const CARPET: Printed = (
    "Carpet of Flowers",
    "Enchantment",
    "{G}",
    "",
    "At the beginning of each of your main phases, if you haven't added mana with this ability this turn, you may add X mana of any one color, where X is the number of Islands target opponent controls.",
);
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
/// What keeps me asked: without a choice to make, the Engine passes for me.
const ORB: Printed = (
    "Zuran Orb",
    "Artifact",
    "{0}",
    "",
    "Sacrifice a land: You gain 2 life.",
);
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");

/// The position as I see it, whoever acts.
fn seen(net: &Live, state: &GameState) -> Marking {
    marking_from_decision(
        net.net(),
        &ir!({"playerId": "me", "observation": read(state)}),
        None,
    )
}

/// The moves of a player with priority, against the answers to what waits.
const PLAYED: [&str; 7] = [
    "cast", "land", "activate", "mana", "attack", "block", "pass",
];

/// The position once all that waits is answered, green mana chosen.
fn resolved(net: &Live, m: &Marking) -> Marking {
    let mut m = net.settle(m);
    for _ in 0..20 {
        let ways: Vec<_> = net
            .enabled_transitions(&m)
            .into_iter()
            .filter(|t| !PLAYED.iter().any(|kind| t.is(kind)))
            .collect();
        let Some(t) = ways.iter().find(|t| t.id.contains(":G")).or(ways.first()) else {
            return m;
        };
        m = net.settle(&net.fire(&m, t));
    }
    panic!("it never ends");
}

fn green(m: &Marking) -> f64 {
    m.at("mana:me:G".into())
}

/// My two main phases with a Carpet, from the draw step: the green mana in each (the Engine's, the net's), and
/// how often the ability triggered.
fn carpets(mine: Value, islands: usize) -> ([(f64, f64); 2], usize) {
    let cards = Match::new(&[CARPET, FOREST, ORB], &[ISLAND, SWAMP]);
    let net = cards.net();
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "draw",
        "players": [
            {"playerId": "me", "life": 20, "battlefield": mine, "library": vec![at("Forest", json!({})); 12]},
            {"playerId": "opponent", "life": 20, "battlefield": vec![at("Island", json!({})); islands],
             "library": vec![at("Swamp", json!({})); 12]},
        ],
    });
    let mut stacked: Vec<String> = vec![];
    let mut boards: Vec<(f64, f64)> = vec![];
    let mut m: Option<Marking> = None;
    cards.play(&there, |state, request| {
        if request.kind != DecisionKind::Priority {
            let green = request
                .options
                .iter()
                .position(|o| o.label.contains("Perform") || o.label.contains("{G}"));
            return Some(green.unwrap_or_else(|| nothing(request)));
        }
        for held in &state.stack {
            let id = read(held).get("id").py_str();
            if !stacked.contains(&id) {
                stacked.push(id);
            }
        }
        if request.player_id != "me" || !state.stack.is_empty() {
            return Some(nothing(request));
        }
        let step = engine_step(read(&state.step).text()).expect("a step");
        let Some(before) = m.take() else {
            m = Some(seen(&net, state));
            return Some(nothing(request));
        };
        if !step.starts_with("main") {
            m = Some(before);
            return Some(nothing(request));
        }
        let mut after = before;
        for _ in 0..12 {
            if after.at(phase_place("me", step)) > 0.0 {
                break;
            }
            let pass = net
                .enabled_transitions(&after)
                .into_iter()
                .find(|t| t.is("pass"))
                .expect("a pass");
            after = resolved(&net, &net.fire(&after, &pass));
        }
        let engine = seen(&net, state);
        let done = sym!("fired:me:Carpet of Flowers:0");
        assert_eq!(engine.at(done), after.at(done), "{step}");
        boards.push((green(&engine), green(&after)));
        m = Some(after);
        (boards.len() < 2).then(|| nothing(request))
    });
    (boards.try_into().expect("two main phases"), stacked.len())
}

/// The mana of `carpets`, the same in the net as in the Engine.
fn carpet_mana(copies: usize, islands: usize) -> ([f64; 2], usize) {
    let mut mine = vec![at("Carpet of Flowers", json!({})); copies];
    mine.extend([at("Zuran Orb", json!({})), at("Forest", json!({}))]);
    let mine = json!(mine);
    let (boards, triggered) = carpets(mine, islands);
    let mana = boards.map(|(engine, net)| {
        assert_eq!(engine, net);
        engine
    });
    (mana, triggered)
}

#[test]
fn a_carpet_gives_three_mana_once_a_turn() {
    assert_eq!(carpet_mana(1, 3), ([3.0, 0.0], 1));
}

#[test]
fn a_carpet_that_gave_nothing_triggers_again() {
    assert_eq!(carpet_mana(1, 0), ([0.0, 0.0], 2));
}

#[test]
fn each_carpet_gives_its_own() {
    assert_eq!(carpet_mana(2, 3), ([6.0, 0.0], 2));
}

/// The same phases in the net alone: the green mana of each, and whether a trigger waited in the second.
fn carpet_in_the_net(copies: u32, islands: u32) -> ([f64; 2], bool) {
    let cards = Match::new(&[CARPET, FOREST], &[ISLAND, SWAMP]);
    let net = cards.net();
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "hand": [at("Forest", json!({}))],
             "battlefield": vec![at("Carpet of Flowers", json!({})); copies as usize],
             "library": vec![at("Forest", json!({})); 12]},
            {"playerId": "opponent", "life": 20, "battlefield": vec![at("Island", json!({})); islands as usize],
             "library": vec![at("Swamp", json!({})); 12]},
        ],
    });
    let mut m = Marking::default();
    cards.play(&there, |state, _| {
        m = seen(&net, state);
        None
    });
    set_phase(&mut m, &net.players, "me".into(), "draw".into());
    let mut waited = false;
    let mana = ["main1", "main2"].map(|step| {
        for _ in 0..12 {
            let ways = net.enabled_transitions(&m);
            let pass = ways.iter().find(|t| t.is("pass")).expect("a pass");
            m = net.fire(&m, pass);
            waited = m.at("trig:me:Carpet of Flowers:0".into()) > 0.0;
            m = resolved(&net, &m);
            if m.at(phase_place("me", step)) > 0.0 {
                return green(&m);
            }
        }
        panic!("no {step}")
    });
    (mana, waited)
}

#[test]
fn a_carpet_adds_mana_in_one_main_phase() {
    assert_eq!(carpet_in_the_net(1, 3), ([3.0, 0.0], false));
    assert_eq!(carpet_in_the_net(2, 3), ([6.0, 0.0], false));
}

#[test]
fn a_carpet_that_added_none_may_again() {
    assert_eq!(carpet_in_the_net(1, 0), ([0.0, 0.0], true));
}
