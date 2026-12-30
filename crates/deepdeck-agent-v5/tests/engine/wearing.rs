//! Two creatures of one card, one of which wears an Equipment: what the plan says of one of them is done with that one.

use crate::{Match, Printed, asked, at, nothing};
use deepdeck_agent_v5::agent::adversary::{given_up, sacrifice_keys, target_ids, without};
use deepdeck_agent_v5::agent::decision::{Action, Decision};
use deepdeck_agent_v5::agent::planner::declare;
use deepdeck_agent_v5::agent::wearing::Fighter;
use deepdeck_engine_runtime::engine::{DecisionKind, EngineDecisionRequest, GameState};
use deepdeck_net::{Live, Map, Set, Sym, Transition};
use serde_json::json;

const SHUKO: Printed = (
    "Shuko",
    "Artifact — Equipment",
    "{1}",
    "",
    "Equipped creature gets +1/+0.\nEquip {0}",
);
const MEMNITE: Printed = ("Memnite", "Artifact Creature — Construct", "{0}", "1/1", "");
const GIANT: Printed = ("Hill Giant", "Creature — Giant", "{3}{R}", "3/3", "");
const GROWTH: Printed = (
    "Giant Growth",
    "Instant",
    "{G}",
    "",
    "Target creature gets +3/+3 until end of turn.",
);
const ALTAR: Printed = (
    "Small Altar",
    "Artifact",
    "{2}",
    "",
    "Sacrifice a creature: You gain 1 life.",
);
const FOREST: Printed = ("Forest", "Basic Land — Forest", "", "", "{T}: Add {G}.");

/// The first decision of mine of this kind, with one bare Memnite and one that wears Shuko: the net, and the bare one's id
/// before the other's.
fn at_first(kind: DecisionKind, mut read: impl FnMut(&Live, &Decision, [Sym; 2])) {
    let cards = Match::new(&[SHUKO, MEMNITE, GROWTH, ALTAR, FOREST], &[GIANT]);
    let there = json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 12, "library": vec![at("Forest", json!({})); 12],
             "hand": [at("Giant Growth", json!({}))],
             "battlefield": [
                at("Memnite", json!({"localId": "a"})),
                at("Memnite", json!({"localId": "b"})),
                at("Shuko", json!({"attachedTo": "b"})),
                at("Small Altar", json!({})),
                at("Forest", json!({})),
             ]},
            {"playerId": "opponent", "life": 20, "library": vec![at("Hill Giant", json!({})); 12]},
        ],
    });
    let net = cards.net();
    let mut asked_it = false;
    cards.play(
        &there,
        |state: &GameState, request: &EngineDecisionRequest| {
            if request.player_id != "me" || request.kind != kind {
                return Some(nothing(request));
            }
            let field = &state.players[0].battlefield;
            let gear = field.iter().find(|c| c.definition.name == "Shuko");
            let on = gear.and_then(|c| c.attached_to.clone()).expect("it is on");
            let bare = field
                .iter()
                .find(|c| c.definition.name == "Memnite" && c.instance_id != on)
                .expect("the other one");
            let ids = [Sym::new(&bare.instance_id), Sym::new(&on)];
            read(&net, &asked(state, request), ids);
            asked_it = true;
            None
        },
    );
    assert!(asked_it, "it was never asked");
}

/// My kinds of Memnite the moves take, with how many Equipment each wears.
fn worn(net: &Live, kind: Sym) -> Option<usize> {
    let info = net.kinds.get(&(Sym::new("me"), kind))?;
    (info.card == Some(Sym::new("Memnite"))).then_some(info.worn.len())
}

#[test]
fn the_creature_that_attacks_is_the_one_that_wears_it() {
    at_first(DecisionKind::Attackers, |net, decision, ids| {
        assert!(net.worn_told);
        let listed: Set<Sym> = ["memnite", "hill giant"]
            .into_iter()
            .map(Sym::new)
            .collect();
        let mut read = [0; 2];
        for ((side, kind), _) in net.kinds.iter() {
            let Some(n) = worn(net, *kind).filter(|n| *side == *"me" && *n < 2) else {
                continue;
            };
            let one = Fighter::of(net, *side, *kind);
            let action = declare(decision, &one, None, &listed, &Map::default(), 0);
            let id = action.and_then(|a| a.attacker_id());
            assert_eq!(id, Some(ids[n]), "{kind}");
            read[n] += 1;
        }
        assert!(read.iter().all(|n| *n > 0), "{read:?}");
    });
}

/// The moves of these that name a Memnite of mine: each option takes the one that wears what it says.
fn matched(
    told: &[&str],
    moves: &dyn Fn(&Transition) -> bool,
    named: &dyn Fn(&Decision, &Action) -> Set<Sym>,
) {
    at_first(DecisionKind::Priority, |net, decision, ids| {
        let cards = Match::new(&[SHUKO, MEMNITE, GROWTH, ALTAR, FOREST], &[GIANT]);
        let agent = cards.agent();
        let mut read = [0; 2];
        for t in net.transitions.values().filter(|t| moves(t)) {
            let kind = told.iter().find_map(|key| t.told(key).sym());
            let Some(n) = kind.and_then(|k| worn(net, k)).filter(|n| *n < 2) else {
                continue;
            };
            for action in agent.planner.match_actions(decision, net, t) {
                assert!(named(decision, &action).contains(&ids[n]), "{}", t.id);
                read[n] += 1;
            }
        }
        assert!(read.iter().all(|n| *n > 0), "{read:?}");
    });
}

#[test]
fn the_target_is_the_one_that_wears_it() {
    let casts = |t: &Transition| {
        t.is("cast") && t.side == Some(Sym::new("me")) && t.card == Some(Sym::new("Giant Growth"))
    };
    matched(&["target", "kind", "granted"], &casts, &|_, action| {
        target_ids(&without(action, &Set::default()))
    });
}

#[test]
fn the_creature_sacrificed_is_the_one_that_wears_it() {
    let sacrifices = |t: &Transition| {
        t.is("activate")
            && t.side == Some(Sym::new("me"))
            && t.card == Some(Sym::new("Small Altar"))
    };
    matched(&["sacrifices"], &sacrifices, &|decision, action| {
        given_up(action, &sacrifice_keys(decision.card_for(action).as_ref()))
    });
}
