//! A permanent that keeps the other player's creature from attacking is played when it saves its player.

use crate::{Match, Printed, answer, at, nothing};
use deepdeck_engine_runtime::engine::{ActionKind, DecisionKind, GameStep};
use serde_json::{Value, json};

const BRIDGE: Printed = (
    "Ensnaring Bridge",
    "Artifact",
    "{3}",
    "",
    "Creatures with power greater than the number of cards in your hand can't attack.",
);
const GOBLIN: Printed = ("Plain Goblin", "Creature — Goblin", "{1}{R}", "1/2", "");
const DRAKE: Printed = ("Plain Drake", "Creature — Drake", "{2}{U}", "3/2", "Flying");
const MOUNTAIN: Printed = ("Mountain", "Basic Land — Mountain", "", "", "{T}: Add {R}.");

/// Three lands, the Bridge and a Goblin in hand, a 3/2 flyer against me: who wins within `turns` turns when I cast `plan`
/// first, or what the agent takes; and what I cast.
fn played(life: i64, turns: u32, plan: Option<&str>) -> (Option<String>, Vec<String>) {
    let cards = Match::new(&[BRIDGE, GOBLIN, MOUNTAIN], &[DRAKE, MOUNTAIN]);
    let some = |name: &str, n: usize| -> Vec<Value> { vec![at(name, json!({})); n] };
    let there = json!({"turnNumber": 8, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": life, "battlefield": some(MOUNTAIN.0, 3),
         "hand": [at(BRIDGE.0, json!({})), at(GOBLIN.0, json!({}))], "library": some(MOUNTAIN.0, 12)},
        {"playerId": "opponent", "life": 20, "battlefield": some(DRAKE.0, 1), "library": some(MOUNTAIN.0, 12)},
    ]});
    let agent = cards.agent();
    let mut cast = vec![];
    let winner = cards.outcome_in(&there, turns, |state, request| {
        let of = |kind: ActionKind| request.options.iter().position(|o| o.kind == kind);
        if request.player_id == "opponent" {
            return of(ActionKind::DeclareAttacker).unwrap_or_else(|| nothing(request));
        }
        let main = state.active_player == 0
            && state.step == GameStep::PrecombatMain
            && request.kind == DecisionKind::Priority;
        if !main {
            return nothing(request);
        }
        let taken = match plan {
            None => answer(&agent, state, request),
            Some(card) => {
                let planned = request
                    .options
                    .iter()
                    .position(|o| o.kind == ActionKind::CastSpell && o.label.contains(card));
                planned.unwrap_or_else(|| nothing(request))
            }
        };
        if request.options[taken].kind == ActionKind::CastSpell {
            cast.push(request.options[taken].label.clone());
        }
        taken
    });
    (winner, cast)
}

/// The Engine: the Goblin is no answer to the flyer, the Bridge is one.
#[test]
fn only_the_bridge_saves_its_player() {
    let lost = Some("opponent".to_owned());
    assert_eq!(played(3, 2, Some(GOBLIN.0)).0, lost);
    assert_eq!(played(3, 2, Some(BRIDGE.0)).0, None);
}

#[test]
fn the_bridge_is_cast_when_the_next_attack_kills() {
    let (winner, cast) = played(3, 2, None);
    assert_eq!(winner, None, "{cast:?}");
    assert!(cast[0].contains(BRIDGE.0), "{cast:?}");
}

/// The same with a turn left: the creature kills in two attacks.
#[test]
fn the_bridge_is_cast_when_the_attack_after_kills() {
    let (_, cast) = played(6, 1, None);
    assert!(
        cast.first().is_some_and(|c| c.contains(BRIDGE.0)),
        "{cast:?}"
    );
}
