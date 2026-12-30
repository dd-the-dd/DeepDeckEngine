//! A spell cast from the graveyard whose cost is the sacrifice of several creatures: the net's moves are the Engine's, and the
//! agent plays it.

use crate::nomads::{GIANT, ILLUSIONIST, ISLAND, NARCOMOEBA, NOMADS, ORACLE};
use crate::{Match, Printed, answer, at, nothing, read};
use deepdeck_agent_v5::search::mover::{Mover, move_id};
use deepdeck_engine_runtime::engine::{
    DecisionKind, EngineDecisionRequest, GameState, LegalAction, TargetRef,
};
use deepdeck_net::build::reader::marking_from_decision;
use deepdeck_net::{Sym, ir};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub const RETURN: Printed = (
    "Dread Return",
    "Sorcery",
    "{2}{B}{B}",
    "",
    "Return target creature card from your graveyard to the battlefield.\nFlashback\u{2014}Sacrifice three creatures. (You may cast this card from your graveyard for its flashback cost. Then exile it.)",
);

fn row(names: &[&str]) -> Vec<Value> {
    names.iter().map(|name| at(name, json!({}))).collect()
}

fn position(mine: Vec<Value>, graveyard: &[&str], library: &[&str]) -> Value {
    json!({"turnNumber": 7, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 16, "battlefield": mine, "graveyard": row(graveyard), "library": row(library)},
        {"playerId": "opponent", "life": 20, "battlefield": row(&["Hill Giant"; 3]), "library": row(&["Hill Giant"; 12])},
    ]})
}

/// A cast: the names of what it sacrifices, in order, and of the card it returns.
type Cast = (Vec<String>, String);

/// The casts of Dread Return the Engine offers.
fn offered(state: &GameState, request: &EngineDecisionRequest) -> BTreeSet<Cast> {
    let me = &state.players[0];
    let name = |id: &str| {
        let mut cards = me.battlefield.iter().chain(&me.graveyard);
        cards
            .find(|card| card.instance_id == id)
            .map(|card| card.definition.name.clone())
    };
    let is_return = |option: &&LegalAction| {
        let card = option.card_instance_id.as_deref().and_then(name);
        card.as_deref() == Some("Dread Return")
    };
    let casts = request.options.iter().filter(is_return);
    casts
        .map(|option| {
            let (mut paid, mut returned) = (vec![], String::new());
            for (slot, target) in &option.targets {
                let (TargetRef::Permanent { instance_id } | TargetRef::Card { instance_id }) =
                    target
                else {
                    continue;
                };
                if let Some(card) = name(instance_id) {
                    if slot.starts_with("flashbackCost") {
                        paid.push(card);
                    } else {
                        returned = card;
                    }
                }
            }
            paid.sort();
            (paid, returned)
        })
        .collect()
}

/// The same on the net: the search's own list of moves.
fn listed(cards: &Match, state: &GameState) -> BTreeSet<Cast> {
    let net = cards.net();
    let decision = ir!({"playerId": "me", "observation": read(state)});
    let marking = net.settle(&marking_from_decision(&net, &decision, None));
    let mover = Mover::new(net.clone(), Sym::new("me"), None, true, false, None);
    let moves = mover.moves(&marking, None, true, None, true, true);
    let mut out = BTreeSet::new();
    for (steps, _) in moves {
        let cast = net.transitions.need(move_id(&net, &steps));
        if !cast.is("cast") || !cast.id.contains("Dread Return") {
            continue;
        }
        let mut paid = vec![];
        for step in &steps {
            let t = net.transitions.need(step.transition);
            if t.is("offer") {
                paid.push(t.told("offers").py_str().to_string());
            }
        }
        paid.sort();
        let dead = cast.inputs.iter().filter_map(|(place, _)| {
            let card = place.as_str().strip_prefix("gy:me:")?;
            (card != "Dread Return").then(|| card.to_string())
        });
        out.insert((paid, dead.collect::<Vec<_>>().join("+")));
    }
    out
}

#[test]
fn several_sacrifices_for_a_flashback_are_those_of_the_engine() {
    let cards = Match::new(
        &[RETURN, NOMADS, ILLUSIONIST, NARCOMOEBA, ORACLE, ISLAND],
        &[GIANT],
    );
    let new = json!({"summoningSick": true});
    let boards = [
        row(&["Nomads en-Kor", "Cephalid Illusionist"]), // (one short)
        row(&["Nomads en-Kor", "Narcomoeba", "Narcomoeba"]),
        vec![
            at("Nomads en-Kor", json!({"tapped": true})),
            at("Cephalid Illusionist", new.clone()),
            at("Narcomoeba", new.clone()),
            at("Narcomoeba", new.clone()),
            at("Narcomoeba", new),
        ],
    ];
    for (i, mine) in boards.into_iter().enumerate() {
        let there = position(
            mine,
            &["Dread Return", "Thassa's Oracle", "Cephalid Illusionist"],
            &["Island"; 4],
        );
        let mut seen = None;
        cards.play(&there, |state, request| {
            if request.player_id == "me" && request.kind == DecisionKind::Priority {
                seen = Some((offered(state, request), listed(&cards, state)));
                return None;
            }
            Some(nothing(request))
        });
        let (engine, net) = seen.expect("a priority of mine");
        assert_eq!(engine.is_empty(), i == 0, "{engine:?}");
        assert_eq!(net, engine, "board {i}");
    }
}

/// Plays my turn: what I did, and who won.
fn turn(there: &Value) -> (Vec<String>, Option<String>) {
    let cards = Match::new(
        &[RETURN, NOMADS, ILLUSIONIST, NARCOMOEBA, ORACLE, ISLAND],
        &[GIANT],
    );
    let agent = cards.agent();
    let mut done = vec![];
    let winner = cards.outcome(there, |state, request| {
        if request.player_id != "me" {
            return nothing(request);
        }
        // (whether a Narcomoeba comes back is not the agent's to say yet: it does)
        let yes = |option: &LegalAction| !option.label.contains("Decline");
        let taken = match request.kind {
            DecisionKind::ResolutionChoice => request.options.iter().position(yes).unwrap_or(0),
            _ => answer(&agent, state, request),
        };
        done.push(format!(
            "{:?} {} | {} left | {:?}",
            state.step,
            request.options[taken].label,
            state.players[0].library.len(),
            agent.decision_record()
        ));
        taken
    });
    (done, winner)
}

#[test]
fn a_win_paid_with_three_creatures_is_played() {
    let mine = [
        "Nomads en-Kor",
        "Cephalid Illusionist",
        "Narcomoeba",
        "Narcomoeba",
        "Narcomoeba",
    ];
    let there = position(
        row(&mine),
        &["Dread Return", "Thassa's Oracle"],
        &["Island"],
    );
    let (done, winner) = turn(&there);
    assert_eq!(winner.as_deref(), Some("me"), "{done:#?}");
}
