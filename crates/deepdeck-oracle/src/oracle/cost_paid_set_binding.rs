//! Card-level binding of a spell's effect that restates the objects one of
//! its additional costs paid with (CR 601.2b, 601.2h, 608.2c, 608.2h):
//! `the total power of the sacrificed creatures`, `the number of cards
//! discarded this way`.
//!
//! The effect is parsed alone, so its first action records the restated
//! set symbolically (`pendingCostPaidSet`, `for_each_count.rs`): the
//! restated verb, the noun in both object domains and what it measures
//! (`count`, or one summed property). This pass binds the read to the one
//! paying cost of the same spell face whose action is that verb:
//!
//! ```text
//! sacrificed -> sacrifice    discarded -> discard    exiled -> exile
//! tapped     -> tap          returned  -> returnToOwnersHand
//! revealed   -> reveal
//! ```
//!
//! The producer is a top-level additional cost of another spell rule of the
//! face: a fixed set (`fixedSetCost`: `sacrifice all creatures you
//! control`, `discard your hand`) or a chosen number of objects
//! (`chosenObjectsCost`: `sacrifice any number of creatures`, `discard X
//! cards`). The producer receives `bindPaidObjectsAs`, under which the
//! runtime records the paid objects and their last known information when
//! the cost is paid; the read becomes the shared reader of a recorded
//! object set:
//!
//! ```text
//! count     -> countObjects { objects: decisionResult(BINDING) }
//! PROPERTY  -> sumBoundObjectProperty { binding: BINDING, property }
//! ```
//!
//! The restated noun must be one the producer guarantees for every paid
//! object (the generic `cards` / `permanents`, the cost's own predicate, or
//! one operand of its conjunction): it is never re-tested on the objects.
//! A read outside a spell's effects, a face with no or several producers of
//! the verb, a conditional producer, and a noun the producer does not
//! guarantee are binding failures, never an empty set.
use serde_json::{Value, json};

use crate::oracle::model::{ParsedOracleAbility, ParserDiagnostic};

/// The pending read a spell's first action writes for a restated cost-paid
/// set (`numeric.rs`, `lower_cost_paid_set`).
pub(crate) const PENDING_COST_PAID_SET: &str = "pendingCostPaidSet";

/// The cost field naming the stack record of the objects the cost paid
/// with (`casting/costs.rs` records it).
const PAID_OBJECTS_FIELD: &str = "bindPaidObjectsAs";

/// The cost kinds that pay with a set of objects and can record it.
const FIXED_SET_COST: &str = "fixedSetCost";
const CHOSEN_OBJECTS_COST: &str = "chosenObjectsCost";

/// The cost action a restated participle names.
fn cost_action(verb: &str) -> Option<&'static str> {
    Some(match verb {
        "sacrificed" => "sacrifice",
        "discarded" => "discard",
        "exiled" => "exile",
        "tapped" => "tap",
        "returned" => "returnToOwnersHand",
        "revealed" => "reveal",
        _ => return None,
    })
}

/// The stack record of the objects one cost action of the face paid with.
fn paid_objects_binding(action: &str) -> String {
    format!("costPaidObjects:{action}")
}

fn contains_pending(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.get("kind").and_then(Value::as_str) == Some(PENDING_COST_PAID_SET)
                || map.values().any(contains_pending)
        }
        Value::Array(items) => items.iter().any(contains_pending),
        _ => false,
    }
}

/// The restated actions of every pending read under `value`.
fn pending_actions(value: &Value, actions: &mut Vec<Option<&'static str>>) {
    match value {
        Value::Object(map) => {
            if map.get("kind").and_then(Value::as_str) == Some(PENDING_COST_PAID_SET) {
                actions.push(
                    map.get("verb")
                        .and_then(Value::as_str)
                        .and_then(cost_action),
                );
                return;
            }
            map.values()
                .for_each(|child| pending_actions(child, actions));
        }
        Value::Array(items) => items
            .iter()
            .for_each(|child| pending_actions(child, actions)),
        _ => {}
    }
}

/// The objects a producing cost pays with: whether they are permanents
/// (else cards), and the predicate the cost guarantees for each of them.
fn produced_objects(rule: &Value, cost: &Value) -> Option<(bool, Value)> {
    match cost["kind"].as_str()? {
        FIXED_SET_COST => Some((
            cost["zone"].as_str()? == "battlefield",
            cost.get("where").cloned().unwrap_or(Value::Null),
        )),
        CHOSEN_OBJECTS_COST => {
            let choice = cost["choice"].as_str()?;
            let decision =
                rule["declaration"]["decisions"]
                    .as_array()?
                    .iter()
                    .find(|decision| {
                        decision["id"].as_str() == Some(choice)
                            && decision["kind"].as_str() == Some("chooseObjects")
                    })?;
            let candidates = &decision["candidates"];
            let permanents = match candidates["kind"].as_str()? {
                "permanents" => true,
                "cards" => false,
                _ => return None,
            };
            Some((
                permanents,
                candidates.get("where").cloned().unwrap_or(Value::Null),
            ))
        }
        _ => None,
    }
}

/// The top-level additional costs of a spell rule that pay with `action`.
fn producing_costs(rule: &Value, action: &str) -> Vec<usize> {
    if rule["kind"].as_str() != Some("spellAbility") {
        return Vec::new();
    }
    rule["declaration"]["additionalCosts"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(_, cost)| {
            matches!(
                cost["kind"].as_str(),
                Some(FIXED_SET_COST | CHOSEN_OBJECTS_COST)
            ) && cost["action"].as_str() == Some(action)
        })
        .map(|(index, _)| index)
        .collect()
}

/// Whether a conditional branch of the rule's additional costs pays with
/// `action`: a set paid only when an alternative is announced has no
/// unconditional record, so it is no producer and makes the face ambiguous.
fn conditional_producer(rule: &Value, action: &str) -> bool {
    fn pays(costs: &Value, action: &str) -> bool {
        costs.as_array().into_iter().flatten().any(|cost| {
            if cost["kind"].as_str() == Some("conditional") {
                return pays(&cost["then"], action) || pays(&cost["else"], action);
            }
            matches!(
                cost["kind"].as_str(),
                Some(FIXED_SET_COST | CHOSEN_OBJECTS_COST)
            ) && cost["action"].as_str() == Some(action)
        })
    }
    rule["kind"].as_str() == Some("spellAbility")
        && rule["declaration"]["additionalCosts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|cost| cost["kind"].as_str() == Some("conditional"))
            .any(|cost| pays(&cost["then"], action) || pays(&cost["else"], action))
}

/// A restated noun the producer guarantees for each paid object: the
/// generic domain noun, the cost's own predicate, or one operand of its
/// conjunction.
fn guaranteed(pending: &Value, permanents: bool, produced: &Value) -> bool {
    if pending["generic"].as_bool() == Some(true) {
        return true;
    }
    let noun = if permanents {
        &pending["permanentWhere"]
    } else {
        &pending["cardWhere"]
    };
    !noun.is_null()
        && (noun == produced
            || (produced["kind"].as_str() == Some("and")
                && produced["operands"]
                    .as_array()
                    .is_some_and(|operands| operands.contains(noun))))
}

/// Rewrites every pending read of `action` under `value` to the reader of
/// the recorded set; false when a restated noun is not guaranteed or the
/// measure is unknown.
fn rewrite_reads(value: &mut Value, action: &str, permanents: bool, produced: &Value) -> bool {
    if value["kind"].as_str() == Some(PENDING_COST_PAID_SET) {
        if value["verb"].as_str().and_then(cost_action) != Some(action) {
            return true;
        }
        if !guaranteed(value, permanents, produced) {
            return false;
        }
        let binding = paid_objects_binding(action);
        let reader = match value["measure"].as_str() {
            Some("count") => json!({
                "kind": "countObjects",
                "objects": { "kind": "decisionResult", "decisionId": binding },
            }),
            Some(property @ ("power" | "toughness" | "manaValue")) => json!({
                "kind": "sumBoundObjectProperty",
                "binding": binding,
                "property": property,
            }),
            _ => return false,
        };
        *value = reader;
        return true;
    }
    match value {
        Value::Object(map) => map
            .values_mut()
            .all(|child| rewrite_reads(child, action, permanents, produced)),
        Value::Array(items) => items
            .iter_mut()
            .all(|child| rewrite_reads(child, action, permanents, produced)),
        _ => true,
    }
}

fn reject(ability: &mut ParsedOracleAbility, expected: &str) {
    let source_span_end = ability.source.text.len();
    ability.status = "unsupported".to_string();
    ability.rule = None;
    ability.iterations.clear();
    ability.diagnostics.push(ParserDiagnostic {
        code: "oracle_context_binding_failure".to_string(),
        message: "The spell restates the objects a cost paid with, but no unique same-face additional cost of that action guarantees them.".to_string(),
        severity: "unsupported".to_string(),
        automaton: Some("card-context-binding".to_string()),
        state: Some("binding.cost-paid-set.source".to_string()),
        token_index: None,
        span_start: Some(0),
        span_end: Some(source_span_end),
        expected: Some(expected.to_string()),
        found: Some("a restated cost-paid object set".to_string()),
        trace: Vec::new(),
        owner: None,
    });
}

/// Binds every restated cost-paid set of the card's spell effects to its
/// same-face producer, or rejects the reading ability.
pub(crate) fn bind_cost_paid_set_reads(abilities: &mut [ParsedOracleAbility]) {
    for index in 0..abilities.len() {
        let Some(rule) = abilities[index].rule.as_ref() else {
            continue;
        };
        if abilities[index].status != "canonical" || !contains_pending(rule) {
            continue;
        }
        // Read by the spell's own effects as it resolves (CR 608.2), never
        // by its casting declaration, a permanent or another ability.
        if rule["kind"].as_str() != Some("spellAbility") || contains_pending(&rule["declaration"]) {
            reject(
                &mut abilities[index],
                "a spell's effect restating the objects its additional cost paid with",
            );
            continue;
        }
        let mut actions = Vec::new();
        pending_actions(rule, &mut actions);
        let Some(mut actions) = actions.into_iter().collect::<Option<Vec<_>>>() else {
            reject(
                &mut abilities[index],
                "a restated verb a casting cost pays with",
            );
            continue;
        };
        actions.sort_unstable();
        actions.dedup();
        let face = abilities[index].source.face_id.clone();
        let mut bound = true;
        for action in actions {
            let producers = abilities
                .iter()
                .enumerate()
                .filter(|(other, candidate)| {
                    *other != index
                        && candidate.source.face_id == face
                        && candidate.status == "canonical"
                })
                .filter_map(|(other, candidate)| {
                    candidate.rule.as_ref().map(|rule| {
                        (
                            other,
                            producing_costs(rule, action),
                            conditional_producer(rule, action),
                        )
                    })
                })
                .collect::<Vec<_>>();
            let conditional = producers.iter().any(|(_, _, conditional)| *conditional);
            let mut unconditional = producers
                .iter()
                .flat_map(|(other, costs, _)| costs.iter().map(move |cost| (*other, *cost)));
            let (Some((producer, cost_index)), None, false) =
                (unconditional.next(), unconditional.next(), conditional)
            else {
                bound = false;
                break;
            };
            let Some((permanents, produced)) = abilities[producer].rule.as_ref().and_then(|rule| {
                produced_objects(rule, &rule["declaration"]["additionalCosts"][cost_index])
            }) else {
                bound = false;
                break;
            };
            let rewritten = abilities[index]
                .rule
                .as_mut()
                .is_some_and(|rule| rewrite_reads(rule, action, permanents, &produced));
            if !rewritten {
                bound = false;
                break;
            }
            if let Some(rule) = abilities[producer].rule.as_mut() {
                rule["declaration"]["additionalCosts"][cost_index][PAID_OBJECTS_FIELD] =
                    Value::String(paid_objects_binding(action));
            }
        }
        if !bound {
            reject(
                &mut abilities[index],
                "exactly one unconditional additional cost of the same spell face paying with the restated action, guaranteeing the restated noun",
            );
        }
    }
}
