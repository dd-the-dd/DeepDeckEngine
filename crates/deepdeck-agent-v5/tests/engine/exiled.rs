//! Cards exiled that may be played until the end of the next turn: read, offered and played as the Engine has it.

use crate::{Match, Printed, answer, asked, at, nothing};
use deepdeck_agent_v5::search::step::Step;
use deepdeck_engine_runtime::engine::{
    ActionKind, DecisionKind, EngineDecisionRequest, GameState, GameStep, LegalAction,
};
use deepdeck_net::build::reader::marking_from_decision;
use deepdeck_net::{Marking, ir, sym};
use serde_json::{Value, json};

const IMPULSE: Printed = (
    "Reckless Impulse",
    "Sorcery",
    "{1}{R}",
    "",
    "Exile the top two cards of your library. Until the end of your next turn, you may play those cards.",
);
const PIKER: Printed = (
    "Goblin Piker",
    "Creature — Goblin Warrior",
    "{1}{R}",
    "2/1",
    "",
);
const GIANT: Printed = ("Hill Giant", "Creature — Giant", "{3}{R}", "3/3", "");
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");
const MEDALLION: Printed = (
    "Ruby Medallion",
    "Artifact",
    "{2}",
    "",
    "Red spells you cast cost {1} less to cast.",
);

fn cards() -> Match {
    Match::new(&[IMPULSE, PIKER, GIANT, MOUNTAIN, MEDALLION], &[GIANT])
}

/// My main phase, a Reckless Impulse in hand with these cards, and these on top of my library.
fn position(hand: &[&str], mine: &[&str], library: &[&str]) -> Value {
    let named = |names: &[&str]| -> Vec<Value> { names.iter().map(|n| at(n, json!({}))).collect() };
    let spare = named(&["Hill Giant"; 4]);
    json!({
        "turnNumber": 5, "activePlayerId": "me", "step": "precombatMain",
        "players": [
            {"playerId": "me", "life": 20, "hand": named(hand), "battlefield": named(mine), "library": named(library)},
            {"playerId": "opponent", "life": 20, "library": spare},
        ],
    })
}

fn zone(option: &LegalAction) -> &str {
    option
        .decisions
        .get("castSourceZone")
        .and_then(Value::as_str)
        .unwrap_or("hand")
}

fn name(state: &GameState, option: &LegalAction) -> String {
    let me = &state.players[0];
    me.hand
        .iter()
        .chain(&me.exile)
        .chain(&me.battlefield)
        .find(|card| Some(&card.instance_id) == option.card_instance_id.as_ref())
        .map(|card| card.definition.name.clone())
        .unwrap_or_default()
}

/// The option that plays this card from this zone.
fn playing(
    state: &GameState,
    request: &EngineDecisionRequest,
    card: &str,
    from: &str,
) -> Option<usize> {
    request.options.iter().position(|option| {
        matches!(option.kind, ActionKind::CastSpell | ActionKind::PlayLand)
            && name(state, option) == card
            && zone(option) == from
    })
}

/// A decision of mine in my main phase, the stack empty.
fn main_phase(state: &GameState, request: &EngineDecisionRequest) -> bool {
    request.player_id == "me"
        && request.kind == DecisionKind::Priority
        && state.active_player == 0
        && state.step == GameStep::PrecombatMain
        && state.stack.is_empty()
}

#[test]
fn an_exiled_card_is_playable_as_long_as_the_engine_lets_it_be() {
    let cards = cards();
    let net = cards.net();
    let there = position(
        &["Reckless Impulse"],
        &["Mountain", "Mountain", "Mountain", "Mountain"],
        &[
            "Goblin Piker",
            "Mountain",
            "Hill Giant",
            "Hill Giant",
            "Hill Giant",
        ],
    );
    let mut seen = vec![];
    cards.play_turns(&there, 5, |state, request| {
        if !main_phase(state, request) {
            return Some(nothing(request));
        }
        if let Some(cast) = playing(state, request, "Reckless Impulse", "hand") {
            return Some(cast);
        }
        let decision = asked(state, request);
        let marking: Marking = marking_from_decision(
            &net,
            &ir!({"playerId": "me", "observation": decision.game.raw.clone()}),
            None,
        );
        for card in ["Goblin Piker", "Mountain"] {
            let offered = playing(state, request, card, "exile").is_some();
            let read = marking.at(sym!("playable:me:{card}")) >= 1.0;
            let next = marking.at(sym!("playableNext:me:{card}")) >= 1.0;
            seen.push((state.turn_number, card, offered, read, next));
        }
        Some(nothing(request))
    });
    seen.dedup();
    // (the turn it is cast there are two Mountains left, and a land to play)
    assert_eq!(
        seen,
        [
            (5, "Goblin Piker", true, true, true),
            (5, "Mountain", true, true, true),
            (7, "Goblin Piker", true, true, false),
            (7, "Mountain", true, true, false),
            (9, "Goblin Piker", false, false, false),
            (9, "Mountain", false, false, false),
        ]
    );
}

#[test]
fn the_copy_of_the_zone_the_plan_names_is_played() {
    let cards = cards();
    let net = cards.net();
    let there = position(
        &["Reckless Impulse", "Goblin Piker", "Mountain"],
        &["Mountain", "Mountain", "Mountain", "Mountain"],
        &["Goblin Piker", "Mountain", "Hill Giant"],
    );
    let agent = cards.agent();
    let mut read = 0;
    cards.play(&there, |state, request| {
        if !main_phase(state, request) {
            return Some(nothing(request));
        }
        if let Some(cast) = playing(state, request, "Reckless Impulse", "hand") {
            return Some(cast);
        }
        let decision = asked(state, request);
        for (move_, from) in [
            ("cast:me:Goblin Piker", "hand"),
            ("cast:me:Goblin Piker@exiled", "exile"),
            ("play:me:Mountain", "hand"),
            ("play:me:Mountain@exiled", "exile"),
        ] {
            assert!(net.transitions.get(sym!("{move_}")).is_some(), "{move_}");
            let actions = agent
                .planner
                .action_for(&decision, &net, &[Step::new(sym!("{move_}"))])
                .expect("the Engine offers it");
            for action in actions {
                let zone = action.decisions().get("castSourceZone").py_str();
                assert!(zone == from || zone == "None" && from == "hand", "{move_}");
                read += 1;
            }
        }
        None
    });
    assert!(read >= 4, "{read}");
}

/// What the agent plays over its next two turns: (the turn, the card, the zone).
fn played(cards: &Match, position: &Value) -> Vec<(u32, String, String)> {
    let agent = cards.agent();
    let mut out = vec![];
    cards.play_turns(position, 3, |state, request| {
        if request.player_id != "me" || request.kind != DecisionKind::Priority {
            return Some(nothing(request));
        }
        if state.turn_number == 5
            && main_phase(state, request)
            && let Some(cast) = playing(state, request, "Reckless Impulse", "hand")
        {
            return Some(cast);
        }
        let taken = answer(&agent, state, request);
        let option = &request.options[taken];
        if matches!(option.kind, ActionKind::CastSpell | ActionKind::PlayLand) {
            out.push((
                state.turn_number,
                name(state, option),
                zone(option).to_owned(),
            ));
        }
        Some(taken)
    });
    out
}

#[test]
fn an_exiled_creature_is_cast_the_next_turn_with_what_a_medallion_saves() {
    // two Mountains pay for the Impulse; the next turn a Medallion and one Mountain pay for a creature
    let cards = cards();
    let there = position(
        &["Reckless Impulse"],
        &["Mountain", "Ruby Medallion"],
        &["Goblin Piker", "Hill Giant", "Hill Giant", "Hill Giant"],
    );
    let found = played(&cards, &there);
    let wanted = (7, "Goblin Piker".to_owned(), "exile".to_owned());
    assert!(found.contains(&wanted), "{found:?}");
}

#[test]
fn of_a_copy_in_hand_and_one_in_exile_the_one_soon_lost_goes_first() {
    let cards = cards();
    let there = position(
        &["Reckless Impulse", "Goblin Piker"],
        &["Mountain", "Ruby Medallion"],
        &["Goblin Piker", "Hill Giant", "Hill Giant", "Hill Giant"],
    );
    let found = played(&cards, &there);
    let first = found.iter().find(|(_, card, _)| card == "Goblin Piker");
    assert_eq!(
        first.map(|(_, _, zone)| zone.as_str()),
        Some("exile"),
        "{found:?}"
    );
}

#[test]
fn an_exiled_land_is_played() {
    let cards = cards();
    let there = position(
        &["Reckless Impulse"],
        &["Mountain", "Mountain"],
        &["Mountain", "Hill Giant", "Hill Giant", "Hill Giant"],
    );
    let found = played(&cards, &there);
    assert!(
        found
            .iter()
            .any(|(_, card, zone)| card == "Mountain" && zone == "exile"),
        "{found:?}"
    );
}
