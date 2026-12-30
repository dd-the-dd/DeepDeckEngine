//! Static amounts evaluated for each affected object (CR 611.3a, 613.4c).
//!
//! `Enchanted creature gets +1/+1 for each other creature you control`:
//! `other` means other than the creature the bonus applies to, so the amount
//! is evaluated once per affected object. The parser marks such a permanent
//! count with `excludeAffectedObject`; the count is the ordinary count minus
//! the affected object when the count includes it. Every other expression
//! keeps the source-only static evaluation.
//!
//! A pronoun of the amount names the affected object itself (`Each creature
//! you control gets +1/+1 for each +1/+1 counter on it`, `Equipped creature
//! gets +X/+X, where X is its mana value`, `+1/+0 for each of its colors`):
//! the parser lowers it to the `affectedObject` reference, whose mana value,
//! counters and colors are read from the object the modifier is applied to.

use super::*;

/// The count field naming the object a static modifier is applied to.
pub(in crate::engine) const EXCLUDE_AFFECTED_OBJECT: &str = "excludeAffectedObject";

/// The object reference naming the affected object itself (`each equal to
/// its mana value` on a collection subject, CR 611.3a).
pub(in crate::engine) const AFFECTED_OBJECT: &str = "affectedObject";

/// Whether an expression reads the affected object of its modifier.
pub(in crate::engine) fn reads_affected_object(expression: &Value) -> bool {
    match expression {
        Value::Object(map) => {
            map.get(EXCLUDE_AFFECTED_OBJECT).is_some()
                || map.get("kind").and_then(Value::as_str) == Some(AFFECTED_OBJECT)
                || map.values().any(reads_affected_object)
        }
        Value::Array(items) => items.iter().any(reads_affected_object),
        _ => false,
    }
}

/// Whether the reference names the object a static modifier is applied to.
fn is_affected_object(reference: &Value) -> bool {
    value_kind(reference) == Some(AFFECTED_OBJECT)
}

/// Whether every affected-object read of an expression is one the evaluator
/// below computes: a battlefield permanent count without a source exclusion, a
/// count of the permanents attached to the affected object,
/// or one counter, mana value or color count of the affected object, nested
/// only in arithmetic.
pub(in crate::engine) fn affected_object_amount_supported(expression: &Value) -> bool {
    if !reads_affected_object(expression) {
        return numeric_expression_supported(expression);
    }
    match value_kind(expression) {
        Some("add" | "subtract") => {
            affected_object_amount_supported(&expression["left"])
                && affected_object_amount_supported(&expression["right"])
        }
        Some("multiply") => {
            expression.get("left").is_some()
                && expression.get("right").is_some()
                && affected_object_amount_supported(&expression["left"])
                && affected_object_amount_supported(&expression["right"])
        }
        Some("divide") => {
            affected_object_amount_supported(&expression["left"])
                && affected_object_amount_supported(&expression["right"])
                && matches!(expression["round"].as_str(), Some("up" | "down"))
        }
        Some("countPermanents") if attachments_of_affected_object(expression).is_some() => true,
        Some("countPermanents") => {
            expression[EXCLUDE_AFFECTED_OBJECT].as_bool() == Some(true)
                && expression.get("excludeSource").is_none()
                && numeric_expression_supported(&without_affected_object(expression))
        }
        // CR 202.3: the affected object's own mana value.
        Some("manaValueOf") => is_affected_object(&expression["object"]),
        // CR 122.1: the counters (of one kind, or of every kind) on the
        // affected object.
        Some("countObjectCounters") => {
            is_affected_object(&expression["object"])
                && expression.get("counter").is_none_or(Value::is_string)
        }
        // CR 105.2: the number of colors of the affected object.
        Some("aggregateObjects") => affected_object_color_count(expression),
        _ => false,
    }
}

/// `{ kind: aggregateObjects, function: distinct, property: colors, object:
/// affectedObject }`: `for each of its colors`.
fn affected_object_color_count(expression: &Value) -> bool {
    is_affected_object(&expression["object"])
        && expression["function"].as_str() == Some("distinct")
        && expression["property"].as_str() == Some("colors")
        && expression.get("requireMembers").is_none()
}

/// `for each Aura and Equipment attached to it` (CR 301.5, 303.4): a count of
/// every player's permanents attached to the affected object. The returned
/// filter is what the count asks of them besides the attachment, `Null` when
/// it asks nothing. `None` for every other count.
fn attachments_of_affected_object(expression: &Value) -> Option<Value> {
    let fields = expression.as_object()?;
    if expression["allPlayers"].as_bool() != Some(true)
        || !fields
            .keys()
            .all(|key| matches!(key.as_str(), "kind" | "allPlayers" | "where"))
    {
        return None;
    }
    let attached = |atom: &Value| {
        value_kind(atom) == Some("attachedTo") && is_affected_object(&atom["object"])
    };
    let mut rest = match value_kind(&expression["where"]) {
        Some("and") => expression["where"]["operands"].as_array()?.clone(),
        _ => vec![expression["where"].clone()],
    };
    let position = rest.iter().position(attached)?;
    rest.remove(position);
    let filter = match rest.len() {
        0 => Value::Null,
        1 => rest.remove(0),
        _ => json!({ "kind": "and", "operands": rest }),
    };
    (!reads_affected_object(&filter) && (filter.is_null() || permanent_filter_supported(&filter)))
        .then_some(filter)
}

fn without_affected_object(expression: &Value) -> Value {
    let mut count = expression.clone();
    if let Some(map) = count.as_object_mut() {
        map.remove(EXCLUDE_AFFECTED_OBJECT);
    }
    count
}

impl GameEngine {
    /// The value of a static modifier's amount for one affected object.
    pub(in crate::engine) fn static_numeric_expression_for_object(
        &self,
        source: &CardInstance,
        expression: &Value,
        object: &CardInstance,
    ) -> i32 {
        if !reads_affected_object(expression) {
            return self.static_numeric_expression(source, expression);
        }
        let side = |field: &str| {
            self.static_numeric_expression_for_object(source, &expression[field], object)
        };
        match value_kind(expression) {
            Some("add") => side("left").saturating_add(side("right")),
            Some("subtract") => side("left").saturating_sub(side("right")),
            Some("multiply") => side("left").saturating_mul(side("right")),
            Some("divide") => {
                divide_integer(side("left"), side("right"), &expression["round"]).unwrap_or(0)
            }
            Some("manaValueOf") if is_affected_object(&expression["object"]) => {
                mana_value(&object.definition)
            }
            Some("countObjectCounters") if is_affected_object(&expression["object"]) => {
                super::numeric_quantities::counter_total(
                    &object.counters,
                    expression["counter"].as_str(),
                )
            }
            Some("aggregateObjects") if affected_object_color_count(expression) => {
                i32::try_from(self.permanent_color_symbols(object).len()).unwrap_or(i32::MAX)
            }
            Some("countPermanents") => {
                if let Some(filter) = attachments_of_affected_object(expression) {
                    let count = self
                        .state
                        .players
                        .iter()
                        .flat_map(|player| player.battlefield.iter())
                        .filter(|permanent| {
                            permanent.attached_to.as_deref() == Some(object.instance_id.as_str())
                                && (filter.is_null()
                                    || self.permanent_state_matches(permanent, &filter))
                        })
                        .count();
                    return i32::try_from(count).unwrap_or(i32::MAX);
                }
                let count =
                    self.static_numeric_expression(source, &without_affected_object(expression));
                if self.affected_object_counted(source, expression, object) {
                    count.saturating_sub(1).max(0)
                } else {
                    count
                }
            }
            _ => 0,
        }
    }

    /// Whether the affected object is one of the permanents the count
    /// counts, with the same scope the count evaluation uses for the
    /// source's controller.
    fn affected_object_counted(
        &self,
        source: &CardInstance,
        count: &Value,
        object: &CardInstance,
    ) -> bool {
        let Some((player, index)) = self.permanent_position(&object.instance_id) else {
            return false;
        };
        let current = &self.state.players[player].battlefield[index];
        let player_in_scope = if count["allPlayers"].as_bool() == Some(true) {
            !self.state.players[player].has_lost
        } else {
            self.state.players[player].id == source.controller
        };
        let ownership_matches = match count["ownership"].as_str() {
            Some("owned") => current.owner == source.controller,
            Some("notOwned") => current.owner != source.controller,
            _ => true,
        };
        player_in_scope
            && ownership_matches
            && self.permanent_state_matches(current, &count["where"])
    }
}

#[cfg(test)]
#[path = "static_affected_object_tests.rs"]
mod tests;
