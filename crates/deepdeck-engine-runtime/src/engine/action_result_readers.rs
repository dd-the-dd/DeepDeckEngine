//! Deferred readers of an earlier action's result inside one program
//! (CR 608.2c: `where X is the number of cards revealed this way`, `the
//! excess damage dealt this way`).
//!
//! A `where X` definition is installed by card composition as its own
//! `bind` instruction. When its value still carries the compiler's pending
//! reader (`pendingActionResultObjects` / `pendingActionResultQuantity`),
//! the reader is bound here, at the instruction-list boundary the engine
//! owns, with the same producer contract the program lowering uses:
//!
//! ```text
//! bind X := pending(verb | quantity)        (no side effect)
//!   -> evaluated immediately before its first consumer in the list
//!   -> producer: the nearest earlier sibling recording that result
//! revealed   revealCards of a stable set      countObjects(set [∩ where])
//! destroyed  destroyPermanent       `bind`    countObjects | countBoundObjectsLastKnown
//! sacrificed sacrificePermanent(s)  `bind`    countObjects | countBoundObjectsLastKnown
//! excessDamage  dealDamage   `bindExcessAs`   boundValue
//! damageDealt   dealDamage   `bindDealtAs`    boundValue
//! ```
//!
//! The rewrite is pure: the support gate (`rule_executability.rs`) and the
//! instruction-list executor (`execute_effects`) apply the same function, so
//! a rule is certified exactly in the form it runs. A reader with no
//! producer, an unknown verb, an aggregate or total over the restated
//! objects, or a producer whose result is re-evaluated later stays pending
//! and the rule keeps refusing (never a count of zero).
use std::borrow::Cow;

use serde_json::{Value, json};

use super::value_kind;

const PENDING_OBJECTS: &str = "pendingActionResultObjects";
const PENDING_QUANTITY: &str = "pendingActionResultQuantity";
/// Prefix of a binding this module installs on a producer without one.
const READER_BINDING_PREFIX: &str = "actionResultReader:";
const MAX_DEPTH: usize = 64;

fn is_pending_kind(value: &Value) -> bool {
    matches!(value_kind(value), Some(PENDING_OBJECTS | PENDING_QUANTITY))
}

/// A deferred `where X` definition: a `bind` whose whole value is a pending
/// action-result reader.
fn is_pending_bind(effect: &Value) -> bool {
    value_kind(effect) == Some("bind")
        && effect["id"].is_string()
        && is_pending_kind(&effect["value"])
}

fn contains_pending_bind(value: &Value, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    match value {
        Value::Array(items) => items
            .iter()
            .any(|item| is_pending_bind(item) || contains_pending_bind(item, depth + 1)),
        Value::Object(map) => map
            .values()
            .any(|child| contains_pending_bind(child, depth + 1)),
        _ => false,
    }
}

/// Whether `value` reads `{ kind: boundValue, id }` anywhere.
fn reads_bound_value(value: &Value, id: &str, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return false;
    }
    match value {
        Value::Object(map) => {
            (map.get("kind").and_then(Value::as_str) == Some("boundValue")
                && map.get("id").and_then(Value::as_str) == Some(id))
                || map
                    .values()
                    .any(|child| reads_bound_value(child, id, depth + 1))
        }
        Value::Array(items) => items
            .iter()
            .any(|child| reads_bound_value(child, id, depth + 1)),
        _ => false,
    }
}

/// The objects a revealing producer names as a stable set (re-reading the
/// library's top cards later would name other cards).
fn stable_revealed_set(producer: &Value) -> Option<Value> {
    if let Some(binding) = producer["bind"].as_str() {
        return Some(json!({ "kind": "boundObjects", "binding": binding }));
    }
    matches!(
        value_kind(&producer["cards"]),
        Some("boundObjects" | "decisionResult" | "chosenTargets")
    )
    .then(|| producer["cards"].clone())
}

/// The runtime kinds whose `bind` records exactly the permanents a removal
/// verb restates (CR 701.8, 701.21a).
fn removal_kinds(verb: &str) -> &'static [&'static str] {
    match verb {
        "destroyed" => &["destroyPermanent"],
        "sacrificed" => &["sacrificePermanents", "sacrificePermanent"],
        _ => &[],
    }
}

/// Whether `effect` runs the action a pending reader restates: the
/// nearest such sibling is the reader's only producer (a closer action of
/// another verb is skipped, an older one of the same verb never is).
fn runs_restated_action(reader: &Value, effect: &Value) -> bool {
    let Some(kind) = value_kind(effect) else {
        return false;
    };
    match value_kind(reader) {
        Some(PENDING_QUANTITY) => {
            reader["quantity"].as_str() == Some("excessDamage") && kind == "dealDamage"
        }
        Some(PENDING_OBJECTS) => match reader["verb"].as_str() {
            Some("revealed") => matches!(kind, "revealCards" | "revealFromTopUntilCount"),
            Some(verb) => removal_kinds(verb).contains(&kind),
            None => false,
        },
        _ => false,
    }
}

/// The binding a producer records its result under, installed when it has
/// none (`field` is `bind`, `bindExcessAs` or `bindDealtAs`).
fn producer_binding(producer: &mut Value, field: &str, position: usize) -> Option<String> {
    match producer.get(field) {
        Some(Value::String(existing)) => Some(existing.clone()),
        Some(_) => None,
        None => {
            let binding = format!("{READER_BINDING_PREFIX}{position}");
            producer[field] = json!(binding);
            Some(binding)
        }
    }
}

/// The bound expression of one pending reader read from `producer`, or
/// `None` when the producer does not record that result. `producer` gains
/// its binding only when the reader is bound.
fn bind_reader(reader: &Value, producer: &mut Value, position: usize) -> Option<Value> {
    match value_kind(reader)? {
        PENDING_QUANTITY => {
            let field = match reader["quantity"].as_str()? {
                "excessDamage" => "bindExcessAs",
                "damageDealt" => "bindDealtAs",
                _ => return None,
            };
            if value_kind(producer) != Some("dealDamage") {
                return None;
            }
            let binding = producer_binding(producer, field, position)?;
            Some(json!({ "kind": "boundValue", "id": binding }))
        }
        PENDING_OBJECTS => {
            // Aggregates and totals over the restated objects keep their
            // own lowering; this boundary binds counts only.
            if reader.get("aggregate").is_some() || reader.get("total").is_some() {
                return None;
            }
            let verb = reader["verb"].as_str()?;
            let filter = reader.get("where").cloned().unwrap_or(Value::Null);
            let last_known = reader["lastKnown"].as_bool() == Some(true);
            // `another NOUN ... this way` (CR 109.1): the source is not
            // counted; only an identity count can leave it out.
            let exclude_source = reader["excludeSource"].as_bool() == Some(true);
            if exclude_source && last_known {
                return None;
            }
            let objects = if verb == "revealed" {
                if value_kind(producer) != Some("revealCards") || last_known {
                    return None;
                }
                stable_revealed_set(producer)?
            } else if value_kind(producer).is_some_and(|kind| removal_kinds(verb).contains(&kind)) {
                let binding = producer_binding(producer, "bind", position)?;
                if last_known {
                    // CR 608.2h: each departed permanent is tested as it
                    // last existed on the battlefield.
                    if filter.is_null() {
                        return None;
                    }
                    return Some(json!({
                        "kind": "countBoundObjectsLastKnown",
                        "binding": binding,
                        "where": filter,
                    }));
                }
                json!({ "kind": "boundObjects", "binding": binding })
            } else {
                return None;
            };
            let objects = if filter.is_null() {
                objects
            } else {
                json!({ "kind": "filterObjects", "objects": objects, "where": filter })
            };
            Some(json!({
                "kind": "countObjects",
                "objects": if exclude_source {
                    json!({ "kind": "setDifference", "left": objects, "right": { "kind": "self" } })
                } else {
                    objects
                },
            }))
        }
        _ => None,
    }
}

/// Binds one deferred definition at `position` of `effects`, moving it
/// immediately before its first consumer. Leaves `effects` unchanged when
/// no producer precedes that consumer.
fn bind_definition(effects: &mut Vec<Value>, position: usize) -> bool {
    let Some(id) = effects[position]["id"].as_str().map(str::to_owned) else {
        return false;
    };
    let consumer = effects
        .iter()
        .enumerate()
        .find(|(index, effect)| *index != position && reads_bound_value(effect, &id, 0))
        .map(|(index, _)| index);
    // A consumer before the definition reads a value not yet defined.
    if consumer.is_some_and(|consumer| consumer < position) {
        return false;
    }
    let mut candidate = effects.clone();
    let mut definition = candidate.remove(position);
    let evaluated_at = consumer.map_or(position, |consumer| consumer - 1);
    let Some(producer_index) = (0..evaluated_at)
        .rev()
        .find(|index| runs_restated_action(&definition["value"], &candidate[*index]))
    else {
        return false;
    };
    let Some(bound) = bind_reader(
        &definition["value"],
        &mut candidate[producer_index],
        producer_index,
    ) else {
        return false;
    };
    definition["value"] = bound;
    candidate.insert(evaluated_at, definition);
    *effects = candidate;
    true
}

/// The instruction list with every deferred action-result definition bound
/// to its producer (borrowed when there is none to bind).
#[cfg(test)]
pub(super) fn bind_instruction_list(effects: &[Value]) -> Cow<'_, [Value]> {
    bind_instruction_list_within(effects, &[])
}

/// A definition of a conditional branch with no producer in its own list
/// reads the nearest producer before the conditional in an enclosing list
/// (`deals damage ... . If excess damage was dealt this way, amass X, where
/// X is that excess damage`), only when that producer already records the
/// result: the enclosing list is not rewritten from inside its branch.
fn bind_from_enclosing(effects: &mut [Value], position: usize, enclosing: &[Value]) -> bool {
    let Some(id) = effects[position]["id"].as_str().map(str::to_owned) else {
        return false;
    };
    if effects
        .iter()
        .enumerate()
        .any(|(index, effect)| index < position && reads_bound_value(effect, &id, 0))
    {
        return false;
    }
    let reader = effects[position]["value"].clone();
    let Some(producer_index) = (0..enclosing.len())
        .rev()
        .find(|index| runs_restated_action(&reader, &enclosing[*index]))
    else {
        return false;
    };
    let mut producer = enclosing[producer_index].clone();
    let Some(bound) = bind_reader(&reader, &mut producer, producer_index) else {
        return false;
    };
    if producer != enclosing[producer_index] {
        return false;
    }
    effects[position]["value"] = bound;
    true
}

fn bind_instruction_list_within<'a>(effects: &'a [Value], enclosing: &[Value]) -> Cow<'a, [Value]> {
    if !effects.iter().any(is_pending_bind) {
        return Cow::Borrowed(effects);
    }
    let mut bound = effects.to_vec();
    // Each pass binds the first definition still pending that can be
    // bound; one that cannot stays pending and is skipped afterwards.
    let mut skipped = 0_usize;
    loop {
        let Some(position) = bound
            .iter()
            .enumerate()
            .filter(|(_, effect)| is_pending_bind(effect))
            .map(|(index, _)| index)
            .nth(skipped)
        else {
            break;
        };
        if !bind_definition(&mut bound, position)
            && !bind_from_enclosing(&mut bound, position, enclosing)
        {
            skipped += 1;
        }
    }
    Cow::Owned(bound)
}

fn bind_nested(value: &mut Value, depth: usize, enclosing: &[Value]) {
    if depth >= MAX_DEPTH {
        return;
    }
    match value {
        Value::Array(items) => {
            if items.iter().any(is_pending_bind) {
                *items = bind_instruction_list_within(items, enclosing).into_owned();
            }
            for index in 0..items.len() {
                if value_kind(&items[index]) == Some("conditional") {
                    // A branch sees the instructions before its conditional.
                    let mut visible = enclosing.to_vec();
                    visible.extend(items[..index].iter().cloned());
                    if let Some(branches) = items[index].as_object_mut() {
                        for (key, child) in branches.iter_mut() {
                            let scope: &[Value] = if matches!(key.as_str(), "then" | "else") {
                                &visible
                            } else {
                                &[]
                            };
                            bind_nested(child, depth + 1, scope);
                        }
                    }
                } else {
                    bind_nested(&mut items[index], depth + 1, &[]);
                }
            }
        }
        Value::Object(map) => map
            .values_mut()
            .for_each(|child| bind_nested(child, depth + 1, &[])),
        _ => {}
    }
}

/// An instruction list as the executor runs it: its own definitions and
/// those of every nested list bound, so a conditional branch that reads a
/// producer before its conditional is bound while that producer is in view.
pub(super) fn bind_instruction_tree(effects: &[Value]) -> Cow<'_, [Value]> {
    if !effects
        .iter()
        .any(|effect| is_pending_bind(effect) || contains_pending_bind(effect, 0))
    {
        return Cow::Borrowed(effects);
    }
    let mut bound = Value::Array(effects.to_vec());
    bind_nested(&mut bound, 0, &[]);
    match bound {
        Value::Array(items) => Cow::Owned(items),
        _ => Cow::Borrowed(effects),
    }
}

/// The rule as the executor runs it: every instruction list of the rule with
/// its deferred action-result definitions bound.
pub(super) fn bind_rule(rule: &Value) -> Cow<'_, Value> {
    if !contains_pending_bind(rule, 0) {
        return Cow::Borrowed(rule);
    }
    let mut bound = rule.clone();
    bind_nested(&mut bound, 0, &[]);
    Cow::Owned(bound)
}

#[cfg(test)]
#[path = "action_result_readers_tests.rs"]
mod tests;
