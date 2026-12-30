//! An ability "activate only once each turn": once used, neither the Engine nor the net gives it again this turn.

use super::*;
use deepdeck_engine_runtime::engine::DecisionKind;

const RAIDER: Printed = (
    "Raider",
    "Creature — Goblin",
    "{2}{R}",
    "2/2",
    "Boast — Sacrifice another creature or artifact: This creature deals 1 damage to any target. (Activate only if this creature attacked this turn and only once each turn.)",
);
const PINGER: Printed = (
    "Pinger",
    "Creature — Goblin",
    "{2}{R}",
    "2/2",
    "Sacrifice another creature: This creature deals 1 damage to any target. Activate only once each turn.",
);
const BEAR: Printed = ("Bear", "Creature — Bear", "{1}{G}", "2/2", "");

/// `name` attacks, then uses its ability as soon as it may. What the Engine and the net allow it at each of my priorities with
/// an empty stack, from the attack on.
#[track_caller]
fn uses_seen(name: &'static str) -> Vec<bool> {
    let deck = [RAIDER, PINGER, BEAR].repeat(8);
    let table = Table::new(&deck, &deck);
    let bear = |i: usize| {
        let mut bear = at("Bear", json!({}));
        bear["localId"] = json!(format!("bear {i}"));
        bear
    };
    let library = vec![json!({"definitionId": "Bear"}); 5];
    let position = json!({"turnNumber": 3, "activePlayerId": "me", "step": "precombatMain", "players": [
        {"playerId": "me", "life": 20, "battlefield": [at(name, json!({})), bear(1), bear(2)], "library": library},
        {"playerId": "opponent", "life": 20, "library": library}]});
    let ability = format!("activate {name}");
    let (mut seen, mut attacked) = (vec![], false);
    table.play(&position, |state, request| {
        if request.kind == DecisionKind::Attackers {
            let wanted = if attacked {
                ActionKind::FinishAttackers
            } else {
                ActionKind::DeclareAttacker
            };
            attacked = true;
            let is_it = |o: &LegalAction| {
                let card = o.card_instance_id.as_ref();
                !matches!(o.kind, ActionKind::DeclareAttacker)
                    || card.is_some_and(|id| name_of(state, id) == name)
            };
            return request
                .options
                .iter()
                .position(|o| o.kind == wanted && is_it(o));
        }
        let mine = request.player_id == "me" && request.kind == DecisionKind::Priority;
        if mine && attacked && state.stack.is_empty() {
            let engine = offered(state, request).contains(&ability);
            let net = allowed(table.net, &table.marking(state, "me")).contains(&ability);
            assert_eq!(net, engine, "{name}, use {}", seen.len());
            seen.push(engine);
            if engine {
                return request
                    .options
                    .iter()
                    .position(|o| o.kind == ActionKind::ActivateAbility);
            }
        }
        let pass = |o: &LegalAction| o.kind == ActionKind::PassPriority;
        Some(request.options.iter().position(pass).unwrap_or(0))
    });
    seen
}

#[test]
fn an_ability_used_this_turn_is_not_given_again() {
    for name in ["Raider", "Pinger"] {
        let seen = uses_seen(name);
        assert!(seen.len() > 1, "{name}: {seen:?}");
        assert!(seen[0] && !seen[1..].contains(&true), "{name}: {seen:?}");
    }
}
