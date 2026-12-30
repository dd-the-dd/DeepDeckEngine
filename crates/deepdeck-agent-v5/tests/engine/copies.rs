//! Several copies of a permanent in different states, and free moves that lead back where they started.

use crate::{Match, Printed, answer, asked, at, nothing};
use deepdeck_agent_v5::agent::decision::Decision;
use deepdeck_agent_v5::search::step::Step;
use deepdeck_engine_runtime::engine::{DecisionKind, EngineDecisionRequest, GameState};
use deepdeck_net::{Live, Sym, Transition};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::Arc;

const SHUKO: Printed = (
    "Shuko",
    "Artifact — Equipment",
    "{1}",
    "",
    "Equipped creature gets +1/+0.\nEquip {0}",
);
const MEMNITE: Printed = ("Memnite", "Artifact Creature — Construct", "{0}", "1/1", "");
const NARCOMOEBA: Printed = (
    "Narcomoeba",
    "Creature — Illusion",
    "{1}{U}",
    "1/1",
    "Flying\nWhen Narcomoeba is put into your graveyard from your library, you may put it onto the battlefield.",
);
const ILLUSIONIST: Printed = (
    "Cephalid Illusionist",
    "Creature — Octopus Wizard",
    "{1}{U}",
    "1/1",
    "Whenever Cephalid Illusionist becomes the target of a spell or ability, mill three cards.",
);
const SHADE: Printed = (
    "Frozen Shade",
    "Creature — Shade",
    "{2}{B}",
    "0/1",
    "{B}: Frozen Shade gets +1/+1 until end of turn.",
);
const SWAMP: Printed = ("Swamp", "Basic Land — Swamp", "", "", "{T}: Add {B}.");
const ISLAND: Printed = ("Island", "Basic Land — Island", "", "", "{T}: Add {U}.");
const GIANT: Printed = ("Hill Giant", "Creature — Giant", "{3}{R}", "3/3", "");

fn position(step: &str, mine: &[Value], library: &[Value], theirs: &[Value]) -> Value {
    json!({
        "turnNumber": 5, "activePlayerId": "me", "step": step,
        "players": [
            {"playerId": "me", "life": 12, "battlefield": mine, "library": library},
            {"playerId": "opponent", "life": 20, "battlefield": theirs, "library": [at("Hill Giant", json!({}))]},
        ],
    })
}

/// The move of the net that activates this card, then the one that attaches it as asked.
fn equip(net: &Live, way: impl Fn(&Transition) -> bool) -> Vec<Step> {
    let asks = net
        .transitions
        .values()
        .find(|t| t.id == *"equip:me:Shuko")
        .expect("it equips");
    let moves: Vec<&Arc<Transition>> = net
        .transitions
        .values()
        .filter(|t| t.is("attach") && way(t))
        .collect();
    assert_eq!(moves.len(), 1, "{moves:?}");
    vec![Step::new(asks.id), Step::new(moves[0].id)]
}

fn takes(t: &Transition, place: &str) -> bool {
    t.inputs.iter().chain(&t.reads).any(|(p, _)| *p == *place)
}

/// The first decision of mine of a position.
fn first(cards: &Match, position: &Value, look: impl FnOnce(&GameState, &Decision)) {
    let mut look = Some(look);
    cards.play(position, |state, request| {
        if request.player_id != "me" {
            return Some(nothing(request));
        }
        look.take().expect("asked once")(state, &asked(state, request));
        None
    });
    assert!(look.is_none(), "nothing was asked");
}

/// My permanents of a name, by what they are attached to.
fn gear(state: &GameState) -> Vec<(String, Option<String>)> {
    state.players[0]
        .battlefield
        .iter()
        .filter(|card| card.definition.name == "Shuko")
        .map(|card| (card.instance_id.clone(), card.attached_to.clone()))
        .collect()
}

#[test]
fn of_two_equipments_the_one_the_plan_takes_is_moved() {
    let cards = Match::new(&[SHUKO, MEMNITE, NARCOMOEBA], &[GIANT]);
    let there = position(
        "precombatMain",
        &[
            at("Memnite", json!({"localId": "a"})),
            at("Memnite", json!({"localId": "b"})),
            at("Narcomoeba", json!({"localId": "n"})),
            at("Shuko", json!({"attachedTo": "a"})),
            at("Shuko", json!({})),
        ],
        &[],
        &[],
    );
    let net = cards.net();
    first(&cards, &there, |state, decision| {
        let agent = cards.agent();
        let gear = gear(state);
        let of = |attached: bool| -> Sym {
            let (id, _) = gear
                .iter()
                .find(|(_, to)| to.is_some() == attached)
                .expect("one of each");
            Sym::new(id)
        };
        let moved = |from: &str| -> BTreeSet<Sym> {
            let steps = equip(&net, |t| {
                takes(t, from) && takes(t, "bf:me:Narcomoeba") && takes(t, "equipReq:me:Shuko")
            });
            agent
                .planner
                .action_for(decision, &net, &steps)
                .expect("the Engine offers it")
                .iter()
                .filter_map(|a| a.card_instance_id())
                .collect()
        };
        assert_eq!(moved("loose:me:Shuko"), BTreeSet::from([of(false)]));
        assert_eq!(moved("carry:me:Shuko:Memnite"), BTreeSet::from([of(true)]));
    });
}

#[test]
fn the_equipment_goes_to_the_copy_in_the_state_the_plan_names() {
    let cards = Match::new(&[SHUKO, MEMNITE], &[GIANT]);
    let there = position(
        "precombatMain",
        &[
            at("Memnite", json!({"tapped": true})),
            at("Memnite", json!({})),
            at("Shuko", json!({})),
        ],
        &[],
        &[],
    );
    let net = cards.net();
    first(&cards, &there, |state, decision| {
        let agent = cards.agent();
        for (zone, tapped) in [("bf", false), ("tapped", true)] {
            let steps = equip(&net, |t| {
                takes(t, "loose:me:Shuko")
                    && takes(t, &format!("{zone}:me:Memnite"))
                    && takes(t, "equipReq:me:Shuko")
            });
            let actions = agent
                .planner
                .action_for(decision, &net, &steps)
                .expect("the Engine offers it");
            let wanted: Vec<&String> = state.players[0]
                .battlefield
                .iter()
                .filter(|card| card.definition.name == "Memnite" && card.tapped == tapped)
                .map(|card| &card.instance_id)
                .collect();
            for action in &actions {
                let id = action.id().to_string();
                assert!(wanted.iter().any(|w| id.ends_with(w.as_str())), "{id}");
            }
        }
    });
}

#[test]
fn an_ability_is_activated_from_the_copy_in_the_state_the_plan_names() {
    let cards = Match::new(&[SHADE, SWAMP], &[GIANT]);
    let there = position(
        "precombatMain",
        &[
            at("Frozen Shade", json!({"tapped": true})),
            at("Frozen Shade", json!({})),
            at("Swamp", json!({})),
        ],
        &[],
        &[],
    );
    let net = cards.net();
    first(&cards, &there, |state, decision| {
        let agent = cards.agent();
        let mut read = 0;
        for (zone, tapped) in [("bf", false), ("tapped", true)] {
            let place = format!("{zone}:me:Frozen Shade");
            let of = |t: &&Arc<Transition>| t.is("activate") && takes(t, &place);
            for t in net.transitions.values().filter(of) {
                read += 1;
                for action in agent.planner.match_actions(decision, &net, t) {
                    let id = action.card_instance_id().expect("its source");
                    let source = state.players[0]
                        .battlefield
                        .iter()
                        .find(|card| id == *card.instance_id.as_str())
                        .expect("it is mine");
                    assert_eq!(source.tapped, tapped, "{}", t.id);
                }
            }
        }
        assert!(read > 0, "the net has the ability");
    });
}

/// Plays my turn with the agent, the opponent doing nothing: the labels of what it activates, and where the Equipment was each
/// time it was asked with nothing on the stack.
fn turn(cards: &Match, position: &Value) -> (Vec<String>, Vec<Vec<(String, Option<String>)>>) {
    let agent = cards.agent();
    let (made, seen) = (RefCell::new(vec![]), RefCell::new(vec![]));
    cards.play(
        position,
        |state: &GameState, request: &EngineDecisionRequest| {
            if state.turn_number != 5 || made.borrow().len() > 40 {
                return None;
            }
            if request.player_id != "me" {
                return Some(nothing(request));
            }
            if !matches!(
                request.kind,
                DecisionKind::Priority | DecisionKind::Attackers
            ) {
                return Some(0); // (a trigger's own choice: yes)
            }
            let taken = answer(&agent, state, request);
            let label = &request.options[taken].label;
            if label.starts_with("Equip") {
                made.borrow_mut().push(label.clone());
                seen.borrow_mut().push(gear(state));
            }
            Some(taken)
        },
    );
    (made.into_inner(), seen.into_inner())
}

#[test]
fn a_free_equipment_is_not_moved_back_and_forth() {
    let cards = Match::new(&[SHUKO, MEMNITE, NARCOMOEBA, ISLAND], &[GIANT]);
    for step in ["precombatMain", "postcombatMain"] {
        for creature in ["Memnite", "Narcomoeba"] {
            let there = position(
                step,
                &[
                    at("Memnite", json!({"localId": "a"})),
                    at(creature, json!({"localId": "b"})),
                    at("Shuko", json!({"attachedTo": "a"})),
                    at("Shuko", json!({})),
                ],
                &[at("Island", json!({})), at("Island", json!({}))],
                &[at("Hill Giant", json!({})), at("Hill Giant", json!({}))],
            );
            let (made, seen) = turn(&cards, &there);
            // (each one asked from a place it was not in yet)
            let places: BTreeSet<_> = seen.iter().collect();
            assert_eq!(places.len(), seen.len(), "{step}, {creature}: {made:?}");
            assert!(made.len() <= 4, "{step}, {creature}: {made:?}");
        }
    }
}

#[test]
fn a_free_equipment_still_aims_at_what_rewards_it_again_and_again() {
    let cards = Match::new(&[SHUKO, ILLUSIONIST, NARCOMOEBA, ISLAND], &[GIANT]);
    let library: Vec<Value> = [
        "Narcomoeba",
        "Island",
        "Island",
        "Narcomoeba",
        "Island",
        "Narcomoeba",
        "Island",
        "Narcomoeba",
    ]
    .into_iter()
    .map(|name| at(name, json!({})))
    .collect();
    let there = position(
        "precombatMain",
        &[
            at("Cephalid Illusionist", json!({"localId": "i"})),
            at("Shuko", json!({"attachedTo": "i"})),
        ],
        &library,
        &[],
    );
    let (made, _) = turn(&cards, &there);
    let aimed = made
        .iter()
        .filter(|label| label.ends_with("Cephalid Illusionist"))
        .count();
    assert!(aimed >= 1, "{made:?}");
}
