//! Comparison amounts relative to the candidate's own controller (`target
//! spell with mana value less than or equal to the number of cards in its
//! controller's graveyard`).
//!
//! The amount depends on the candidate only through its controller (CR
//! 109.4, 112.2), so the domain is the union, over the players, of the
//! objects each one controls compared with the amount read for that player.
//! It is expanded each time the candidates are enumerated (CR 601.2c when
//! targets are chosen, CR 608.2b when they are rechecked), and every
//! candidate matcher keeps comparing a candidate property with an integer.
use std::borrow::Cow;

use serde_json::{Value, json};

use super::{GameEngine, target_legality, value_kind};

/// `the number of cards in its controller's ZONE`, the candidate being `it`.
pub(super) fn candidate_controller_amount(expression: &Value) -> bool {
    let zone = &expression["zone"];
    let player = &zone["player"];
    value_kind(expression) == Some("countCards")
        && expression["excludeSource"].as_bool() != Some(true)
        && matches!(value_kind(zone), Some("graveyard" | "hand" | "library"))
        && value_kind(player) == Some("controllerOf")
        && value_kind(&player["object"]) == Some("candidate")
}

fn compares_with_candidate_controller(filter: &Value) -> bool {
    match value_kind(filter) {
        Some("compare") => {
            value_kind(&filter["left"]["object"]) == Some("candidate")
                && candidate_controller_amount(&filter["right"])
        }
        Some("and" | "or") => filter["operands"]
            .as_array()
            .is_some_and(|operands| operands.iter().any(compares_with_candidate_controller)),
        Some("not") => compares_with_candidate_controller(&filter["operand"]),
        _ => false,
    }
}

/// The amount with the candidate's controller replaced by the player it is
/// read for: the ability controller of the shared numeric evaluator.
fn amount_for_reading_player(expression: &Value) -> Value {
    let mut amount = expression.clone();
    amount["zone"]["player"] = json!({ "kind": "controllerOf", "object": { "kind": "self" } });
    amount
}

/// The placeholder of the support checks: the amount is a well-formed
/// integer once its controller-relative reading is supported.
pub(super) fn placeholder_amount(expression: &Value) -> Option<Value> {
    (candidate_controller_amount(expression)
        && super::numeric_expression_supported(&amount_for_reading_player(expression)))
    .then(|| Value::from(0))
}

impl GameEngine {
    fn bind_candidate_controller_filter(&self, filter: &mut Value, player_id: &str) {
        match value_kind(filter) {
            Some("compare") if candidate_controller_amount(&filter["right"]) => {
                let amount = amount_for_reading_player(&filter["right"]);
                if let Some(value) = self.controller_relative_amount(&amount, player_id) {
                    filter["right"] = Value::from(value);
                }
            }
            Some("and" | "or") => {
                if let Some(operands) = filter["operands"].as_array_mut() {
                    for operand in operands {
                        self.bind_candidate_controller_filter(operand, player_id);
                    }
                }
            }
            Some("not") => {
                self.bind_candidate_controller_filter(&mut filter["operand"], player_id);
            }
            _ => {}
        }
    }

    /// The domain split by controller, borrowed unchanged when no comparison
    /// reads the candidate's controller. A domain whose objects have no
    /// controller (cards outside the battlefield and the stack) is unchanged
    /// too: its comparison then matches nothing.
    pub(super) fn split_by_candidate_controller<'a>(
        &self,
        candidates: Cow<'a, Value>,
        controller_id: &str,
    ) -> Cow<'a, Value> {
        if !matches!(value_kind(&candidates), Some("permanents" | "spells"))
            || !compares_with_candidate_controller(&candidates["where"])
        {
            return candidates;
        }
        let sets = self
            .state
            .players
            .iter()
            .filter(|player| {
                !player.has_lost
                    && target_legality::candidate_controller_matches(
                        &candidates,
                        &player.id,
                        controller_id,
                    )
            })
            .map(|player| {
                let mut set = candidates.as_ref().clone();
                set["resolvedControllerIds"] = json!([player.id]);
                self.bind_candidate_controller_filter(&mut set["where"], &player.id);
                set
            })
            .collect::<Vec<_>>();
        Cow::Owned(json!({ "kind": "union", "sets": sets }))
    }
}

#[cfg(test)]
#[path = "candidate_player_amounts_tests.rs"]
mod tests;
