//! Lowers the player and game-state atoms of `automata/game_state_condition.rs`
//! to the engine's condition and numeric IR.
//!
//! - A phase of the controller's turn is the controller's turn composed with
//!   the steps of that phase (`duringControllerMainPhase`, or
//!   `duringControllerTurn` and `duringSteps` for the combat phase, CR 506.1).
//! - A Ring-bearer choice is `ringBearerChosen { player, excludeObject? }`,
//!   read on the player's latest temptation record (CR 701.54a).
//! - The recorded actions of a player this turn are one
//!   `countEventsThisTurn` per action, summed with `add` when actions are
//!   coordinated (`scried or surveilled`).
use super::super::*;

/// CR 506.1: the steps of the combat phase.
const COMBAT_STEPS: [&str; 5] = [
    "beginningOfCombat",
    "declareAttackers",
    "declareBlockers",
    "combatDamage",
    "endOfCombat",
];

pub(in crate::oracle::canonical) fn lower_game_state_condition(
    node: &GameStateConditionNode,
) -> Value {
    match node {
        GameStateConditionNode::ControllerPhase { phase, held } => {
            let fact = match phase {
                TurnPhase::Main => {
                    json!({ "kind": "duringControllerMainPhase", "player": controller() })
                }
                TurnPhase::Combat => and(vec![
                    json!({ "kind": "duringControllerTurn", "player": controller() }),
                    json!({ "kind": "duringSteps", "steps": COMBAT_STEPS }),
                ]),
            };
            if *held { fact } else { not(fact) }
        }
        // Any player's phase: the steps of that phase (CR 505.1, 506.1).
        GameStateConditionNode::Phase { phase, held } => {
            let fact = match phase {
                TurnPhase::Main => {
                    json!({ "kind": "duringSteps", "steps": ["precombatMain", "postcombatMain"] })
                }
                TurnPhase::Combat => json!({ "kind": "duringSteps", "steps": COMBAT_STEPS }),
            };
            if *held { fact } else { not(fact) }
        }
        GameStateConditionNode::FirstTurnOfGame { held } => {
            let fact = json!({ "kind": "isFirstTurnOfGame" });
            if *held { fact } else { not(fact) }
        }
        // The record the entering permanent keeps (CR 702.104b).
        GameStateConditionNode::TributePaid { held } => {
            let fact = json!({ "kind": "sourceFlagSet", "flag": "tributePaid" });
            if *held { fact } else { not(fact) }
        }
        // Each action the player performed left its own completed-action
        // record this turn (`abilityPerformed`).
        GameStateConditionNode::AllEventActionsPerformed { actions } => and(actions
            .iter()
            .map(|action| {
                json!({
                    "kind": "compare",
                    "operator": ">=",
                    "left": {
                        "kind": "countEventsThisTurn",
                        "event": "abilityPerformed",
                        "player": controller(),
                        "where": Value::Null,
                        "detail": { "abilityId": action },
                    },
                    "right": { "kind": "integer", "value": 1 },
                })
            })
            .collect()),
        GameStateConditionNode::RingBearerChosen { excludes_source } => {
            let mut atom = json!({ "kind": "ringBearerChosen", "player": controller() });
            if *excludes_source {
                atom["excludeObject"] = self_ref();
            }
            atom
        }
    }
}

/// The count of the player's recorded actions this turn.
pub(in crate::oracle::canonical) fn lower_performed_actions(
    actions: &[PerformedPlayerAction],
    player: Value,
) -> Value {
    let mut counts = actions
        .iter()
        .map(|action| lower_performed_action(action, player.clone()));
    let first = counts
        .next()
        .unwrap_or_else(|| json!({ "kind": "integer", "value": 0 }));
    counts.fold(
        first,
        |left, right| json!({ "kind": "add", "left": left, "right": right }),
    )
}

fn lower_performed_action(action: &PerformedPlayerAction, player: Value) -> Value {
    let count = |event: &str, detail: Option<Value>, filter: Value| {
        let mut count = json!({
            "kind": "countEventsThisTurn",
            "event": event,
            "player": player.clone(),
            "where": filter,
        });
        if let Some(detail) = detail {
            count["detail"] = detail;
        }
        count
    };
    match action {
        // A keyword action the engine records as the player's performed
        // ability (`abilityPerformed`, recorded only for scry/surveil N >= 1).
        PerformedPlayerAction::Scry => count(
            "abilityPerformed",
            Some(json!({ "abilityId": "scry" })),
            Value::Null,
        ),
        PerformedPlayerAction::Surveil => count(
            "abilityPerformed",
            Some(json!({ "abilityId": "surveil" })),
            Value::Null,
        ),
        // One record per die (CR 706.2).
        PerformedPlayerAction::DieRoll { result } => count(
            "dieRolled",
            result.map(|result| json!({ "result": result })),
            Value::Null,
        ),
        PerformedPlayerAction::LoyaltyActivation { source } => count(
            "activatedAbilityPutOnStack",
            Some(json!({ "loyalty": true })),
            // A source predicate the card filter cannot state stays an
            // explicit unlowered filter the engine refuses, never a dropped
            // restriction.
            source.as_ref().map_or(Value::Null, |source| {
                let filter = lower_card_object_predicate(source);
                if filter.is_null() {
                    json!({ "kind": "unloweredObjectPredicate" })
                } else {
                    filter
                }
            }),
        ),
    }
}
