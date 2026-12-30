//! An ability whose cost exiles cards from the graveyard: the search lists it as the Engine offers it, and the agent plays it,
//! exiling the cards it can spare.

use crate::{Match, Printed, answer, at, nothing, read};
use deepdeck_agent_v5::search::mover::{Mover, move_id};
use deepdeck_engine_runtime::engine::{
    DecisionKind, EngineDecisionRequest, GameState, LegalAction, TargetRef,
};
use deepdeck_net::build::reader::marking_from_decision;
use deepdeck_net::{Sym, ir};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const LAVAMANCER: Printed = (
    "Grim Lavamancer",
    "Creature — Human Wizard",
    "{R}",
    "1/1",
    "{R}, {T}, Exile two cards from your graveyard: Grim Lavamancer deals 2 damage to any target.",
);
const FIREBOLT: Printed = (
    "Firebolt",
    "Sorcery",
    "{R}",
    "",
    "Firebolt deals 2 damage to any target.\nFlashback {4}{R}",
);
const GIANT: Printed = ("Hill Giant", "Creature — Giant", "{3}{R}", "3/3", "");
const MOUNTAIN: Printed = (
    "Mountain",
    "Basic Land — Mountain",
    "",
    "",
    "({T}: Add {R}.)",
);

fn row(names: &[&str]) -> Vec<Value> {
    names.iter().map(|name| at(name, json!({}))).collect()
}

fn cards() -> Match {
    Match::new(&[LAVAMANCER, FIREBOLT, MOUNTAIN], &[GIANT, MOUNTAIN])
}

/// (a land in hand: the Engine asks what I do even when the ability cannot be paid)
fn position(lands: usize, graveyard: &[&str], life: i32) -> Value {
    let mut mine = row(&["Grim Lavamancer"]);
    mine.extend(row(&vec!["Mountain"; lands]));
    json!({"turnNumber": 7, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 16, "battlefield": mine, "hand": row(&["Mountain"]), "graveyard": row(graveyard), "library": row(&["Mountain"; 6])},
        {"playerId": "opponent", "life": life, "battlefield": row(&["Hill Giant"]), "library": row(&["Mountain"; 6])},
    ]})
}

fn is_lavamancer(state: &GameState, option: &LegalAction) -> bool {
    let cards = state.players[0].battlefield.iter();
    let mut own = cards.filter(|card| card.definition.name == LAVAMANCER.0);
    option.label.starts_with("Activate")
        && own.any(|card| option.card_instance_id.as_deref() == Some(&card.instance_id))
}

/// An activation: what it is aimed at, and how many Firebolts are left in the graveyard once it is paid.
type Way = (String, usize);

/// The activations the Engine offers, but those aimed at a creature of mine (the net has none of these).
fn offered(state: &GameState, request: &EngineDecisionRequest) -> BTreeSet<Way> {
    let [me, opponent] = &state.players[..] else {
        panic!("two players")
    };
    let bolts = |id: Option<&str>| {
        let there = me
            .graveyard
            .iter()
            .filter(|c| c.definition.name == FIREBOLT.0);
        there
            .filter(|c| id.is_none_or(|id| c.instance_id == id))
            .count()
    };
    let mut out = BTreeSet::new();
    for option in request.options.iter().filter(|o| is_lavamancer(state, o)) {
        let (mut aim, mut left) = (None, bolts(None));
        for target in option.targets.values() {
            match target {
                TargetRef::Player { player_id } => aim = Some(player_id.clone()),
                TargetRef::Permanent { instance_id } => {
                    let mut theirs = opponent.battlefield.iter();
                    aim = theirs
                        .find(|c| c.instance_id == *instance_id)
                        .map(|c| c.definition.name.clone());
                }
                TargetRef::Card { instance_id } => left -= bolts(Some(instance_id)),
                _ => {}
            }
        }
        out.extend(aim.map(|aim| (aim, left)));
    }
    out
}

/// The same in the search's own list of moves, each card its cost asks for chosen in every way.
fn listed(cards: &Match, state: &GameState) -> BTreeSet<Way> {
    let net = cards.net();
    let decision = ir!({"playerId": "me", "observation": read(state)});
    let marking = net.settle(&marking_from_decision(&net, &decision, None));
    let mover = Mover::new(net.clone(), Sym::new("me"), None, true, false, None);
    let mut out = BTreeSet::new();
    for (steps, after) in mover.moves(&marking, None, true, None, true, true) {
        let t = net.transitions.need(move_id(&net, &steps));
        if !t.is("activate") || !t.id.contains(LAVAMANCER.0) {
            continue;
        }
        let aim = [t.told("target"), t.told("targetPlayer")]
            .into_iter()
            .find(|told| told.truthy())
            .expect("an aim");
        let mut open = vec![after];
        while let Some(m) = open.pop() {
            if m.at(Sym::new("delveReq:me")) > 0.0 {
                let asked = net.transitions.values().filter(|t| t.is("delve"));
                open.extend(asked.filter_map(|t| Some(net.settle(&net.try_fire(&m, t)?))));
                continue;
            }
            assert_eq!(m.at(Sym::new("exile:me")), 2.0, "{}", t.id);
            let left = m.at(Sym::new("gy:me:Firebolt")) as usize;
            out.insert((aim.py_str().to_string(), left));
        }
    }
    out
}

#[test]
fn an_exile_from_the_graveyard_is_listed_as_the_engine_offers_it() {
    let cards = cards();
    for graveyard in [
        &["Mountain"][..], // (one short)
        &["Mountain", "Mountain"],
        &["Mountain", "Firebolt", "Mountain"],
        &["Firebolt", "Firebolt", "Mountain"],
    ] {
        let mut seen = None;
        cards.play(&position(1, graveyard, 20), |state, request| {
            if request.player_id == "me" && request.kind == DecisionKind::Priority {
                seen = Some((offered(state, request), listed(&cards, state)));
                return None;
            }
            Some(nothing(request))
        });
        let (engine, net) = seen.expect("a priority of mine");
        assert_eq!(engine.is_empty(), graveyard.len() < 2, "{engine:?}");
        assert_eq!(net, engine, "{graveyard:?}");
    }
}

#[test]
fn a_win_paid_with_the_cards_to_spare_is_played() {
    // (Firebolt comes back for the last two damage: it is not one of the two cards to exile)
    let cards = cards();
    let agent = cards.agent();
    let mut done = vec![];
    let there = position(6, &["Firebolt", "Mountain", "Mountain"], 4);
    let winner = cards.outcome(&there, |state, request| {
        if request.player_id != "me" {
            return nothing(request);
        }
        let taken = answer(&agent, state, request);
        done.push(format!(
            "{:?} {:?} {} | {:?}",
            state.step,
            request.kind,
            request.options[taken].label,
            request.options[taken].decisions
        ));
        taken
    });
    assert_eq!(winner.as_deref(), Some("me"), "{done:#?}");
}
