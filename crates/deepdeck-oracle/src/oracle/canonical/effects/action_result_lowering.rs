//! Action results read across an outcome connector (CR 608.2c, 603.12).
//!
//! The first action of an `If you do` / `When you do` body may restate the
//! measured amount of its producing instruction (`you may pay any amount of
//! life. If you do, draw that many cards`, `discard up to two cards. If you
//! do, draw that many cards`, `When you discard one or more nonland cards
//! this way, tap up to that many target creatures`). The parser keys such a
//! reader in the producer index space (`with_prior_step_amount`); the
//! outcome lowering binds it here to the one runtime action of the lowered
//! instruction that records that amount. No producer, or several candidate
//! producers, fail explicitly: the reader never counts zero.
use super::super::*;

/// One runtime action of a lowered producing instruction: a top-level
/// action, or an action of a top-level optional wrapper (`you may pay one or
/// more {E}`), whose recorded result the outcome reads only once performed.
type ProducerPosition = (usize, Option<usize>);

/// The runtime actions of a lowered instruction, optional wrappers opened
/// one level.
fn producer_positions(effects: &[Value]) -> Vec<ProducerPosition> {
    let mut positions = Vec::new();
    for (outer, effect) in effects.iter().enumerate() {
        positions.push((outer, None));
        if effect["kind"] == "optionalEffects"
            && let Some(inner) = effect["effects"].as_array()
        {
            positions.extend((0..inner.len()).map(|index| (outer, Some(index))));
        }
    }
    positions
}

fn producer_member(effects: &[Value], (outer, inner): ProducerPosition) -> &Value {
    match inner {
        None => &effects[outer],
        Some(inner) => &effects[outer]["effects"][inner],
    }
}

fn producer_member_mut(effects: &mut [Value], (outer, inner): ProducerPosition) -> &mut Value {
    match inner {
        None => &mut effects[outer],
        Some(inner) => &mut effects[outer]["effects"][inner],
    }
}

/// The compiler-assigned binding of a producer amount bound only for an
/// outcome reader, distinct from the body's own `actionResult:N` results.
fn producer_amount_binding((outer, inner): ProducerPosition) -> String {
    match inner {
        None => format!("outcomeProducerAmount:{outer}"),
        Some(inner) => format!("outcomeProducerAmount:{outer}.{inner}"),
    }
}

/// The restated quantity names of every pending cross-connector reader
/// under `value`.
fn collect_prior_step_quantities(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if map.get("kind").and_then(Value::as_str) == Some(ACTION_RESULT_QUANTITY)
                && map
                    .get("reader")
                    .and_then(Value::as_u64)
                    .is_some_and(|reader| reader as usize >= PRIOR_STEP_RESULT_OFFSET)
                && let Some(quantity) = map.get("quantity").and_then(Value::as_str)
                && !found.iter().any(|known| known == quantity)
            {
                found.push(quantity.to_owned());
            }
            map.values()
                .for_each(|child| collect_prior_step_quantities(child, found));
        }
        Value::Array(items) => items
            .iter()
            .for_each(|child| collect_prior_step_quantities(child, found)),
        _ => {}
    }
}

/// Rewrites every pending cross-connector reader of `quantity` into `bound`.
fn bind_prior_step_quantity(value: &mut Value, quantity: &str, bound: &Value) {
    match value {
        Value::Object(map) => {
            if map.get("kind").and_then(Value::as_str) == Some(ACTION_RESULT_QUANTITY)
                && map
                    .get("reader")
                    .and_then(Value::as_u64)
                    .is_some_and(|reader| reader as usize >= PRIOR_STEP_RESULT_OFFSET)
                && map.get("quantity").and_then(Value::as_str) == Some(quantity)
            {
                *value = bound.clone();
                return;
            }
            map.values_mut()
                .for_each(|child| bind_prior_step_quantity(child, quantity, bound));
        }
        Value::Array(items) => items
            .iter_mut()
            .for_each(|child| bind_prior_step_quantity(child, quantity, bound)),
        _ => {}
    }
}

/// The amount the producing instruction recorded for `kind`: the one runtime
/// action whose recorded field the quantity reads (a chosen number before a
/// number of affected objects, as `install_action_result_quantities`
/// prefers). An existing binding of that field is reused.
fn producer_amount(
    effects: &mut [Value],
    kind: &ActionResultQuantity,
) -> Result<Value, &'static str> {
    let candidates = producer_positions(effects)
        .into_iter()
        .filter_map(|position| {
            let member = producer_member(effects, position);
            let field = kind.produced_by(member["kind"].as_str()?)?;
            // Only a number chosen as its own instruction is a quantity;
            // the count decision of another action is not.
            super::resolution_object_choice::number_choice_produces(member)
                .then_some((position, field))
        })
        .collect::<Vec<_>>();
    let candidates = if candidates
        .iter()
        .any(|(_, field)| *field == ActionResultField::Integer)
    {
        candidates
            .into_iter()
            .filter(|(_, field)| *field == ActionResultField::Integer)
            .collect()
    } else {
        candidates
    };
    let [(position, field)] = candidates.as_slice() else {
        return Err(if candidates.is_empty() {
            "an action of the producing instruction that records the restated quantity"
        } else {
            "one runtime action of the producing instruction recording the restated quantity"
        });
    };
    let member = producer_member_mut(effects, *position);
    let existing = member
        .get(field.ir_field())
        .and_then(Value::as_str)
        .map(str::to_owned);
    let binding = match existing {
        Some(existing) => existing,
        None => {
            let binding = producer_amount_binding(*position);
            member[field.ir_field()] = json!(binding);
            binding
        }
    };
    Ok(field.reader(&binding))
}

/// `When you VERB one or more NOUN this way, ... that many ...`: the number
/// of affected objects that satisfy the reflexive event's noun, the same
/// set whose presence creates the reflexive ability (`lower_reflexive_result`
/// installs that presence test over the same recorded binding).
fn reflexive_result_count(
    effects: &mut [Value],
    result: &ReflexiveResultNode,
) -> Result<Value, &'static str> {
    let position = producer_positions(effects)
        .into_iter()
        .rev()
        .find(|position| {
            result
                .verb
                .records_result(producer_member(effects, *position))
        })
        .ok_or("an action of the instruction that the reflexive event restates")?;
    let member = producer_member_mut(effects, position);
    let existing = member
        .get("bind")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let objects = match existing {
        Some(existing) => json!({ "kind": "boundObjects", "binding": existing }),
        // A reveal names its stable card set, or is refused.
        None if member["kind"] == "revealCards" => action_result_objects(member, 0)?,
        None => {
            let binding = producer_amount_binding(position);
            member["bind"] = json!(binding);
            json!({ "kind": "boundObjects", "binding": binding })
        }
    };
    let restated = if result.predicate == ObjectPredicate::ObjectKind(ObjectKind::Card) {
        objects
    } else if result.verb.preserves_card_characteristics()
        && result.predicate.is_in_domain(ObjectKind::Card)
    {
        json!({
            "kind": "filterObjects",
            "objects": objects,
            "where": lower_card_object_predicate(&result.predicate),
        })
    } else {
        return Err("a restated card noun the affected cards keep readable");
    };
    Ok(json!({ "kind": "countObjects", "objects": restated }))
}

/// Binds every `that many` / `that much` an outcome body's first action
/// wrote for its producing instruction (`with_prior_step_amount`, CR 608.2c,
/// 603.12). A reflexive result event (`When you discard one or more nonland
/// cards this way`) restates its own noun's objects; any other outcome the
/// instruction's recorded amount. A body that reads none is unchanged. The
/// body's own declarations are read too: a reflexive ability declares its
/// targets when it is put on the stack (`tap up to that many target
/// creatures`, CR 603.12), after its producer recorded the amount.
pub(in crate::oracle::canonical) fn resolve_prior_step_quantity_readers(
    producer_effects: &mut [Value],
    body_decisions: &mut [Value],
    body_effects: &mut [Value],
    result: Option<&ReflexiveResultNode>,
) -> Result<(), &'static str> {
    let mut pending = Vec::new();
    body_decisions
        .iter()
        .chain(body_effects.iter())
        .for_each(|effect| collect_prior_step_quantities(effect, &mut pending));
    for quantity in pending {
        let kind = ActionResultQuantity::from_ir_name(&quantity)
            .ok_or("a known action-result quantity")?;
        // `that many` / `that much` restate the producer itself.
        if !kind.is_anaphor() {
            return Err(
                "a restated quantity of the producing instruction (`that many`, `that much`)",
            );
        }
        let bound = match result {
            Some(result) => reflexive_result_count(producer_effects, result)?,
            None => producer_amount(producer_effects, &kind)?,
        };
        body_decisions
            .iter_mut()
            .chain(body_effects.iter_mut())
            .for_each(|effect| bind_prior_step_quantity(effect, &quantity, &bound));
    }
    Ok(())
}

/// The field of a pending restated result whose noun is tested on the
/// permanents' last known information (`effects/numeric.rs`).
const LAST_KNOWN_FIELD: &str = "lastKnown";

/// The field of a pending restated result summed over the bound objects.
const TOTAL_FIELD: &str = "total";

/// Whether an optional instruction (`optionalEffects`) whose own actions run
/// the restated verb may precede the condition read at program position
/// `reader`: the action just before it wraps one, or the condition opens its
/// program step (the previous step's instruction is examined by the program
/// lowering). The sequence lowering then leaves the restated result pending
/// for `absorb_optional_result_conditions`, which binds it or fails.
pub(in crate::oracle::canonical) fn optional_result_may_precede(
    action_starts: &[(usize, usize)],
    effects: &[Value],
    reader: usize,
    verb: ActionResultVerb,
) -> bool {
    let Some(previous) = reader.checked_sub(1) else {
        return true;
    };
    let Some(&(from, _)) = action_starts.get(previous) else {
        return false;
    };
    let to = action_starts
        .get(reader)
        .map_or(effects.len(), |(to, _)| *to);
    effects
        .get(from..to)
        .is_some_and(|range| range.iter().any(|effect| optional_restates(effect, verb)))
}

/// An optional instruction one of whose own actions runs `verb`.
fn optional_restates(effect: &Value, verb: ActionResultVerb) -> bool {
    effect["kind"] == "optionalEffects"
        && effect["effects"]
            .as_array()
            .is_some_and(|members| members.iter().any(|member| verb.records_result(member)))
}

/// Every pending restated result under `value`.
fn pending_results(value: &Value, found: &mut Vec<Value>) {
    match value {
        Value::Object(map) => {
            if map.get("kind").and_then(Value::as_str) == Some(ACTION_RESULT_OBJECTS) {
                found.push(value.clone());
                return;
            }
            map.values().for_each(|child| pending_results(child, found));
        }
        Value::Array(items) => items.iter().for_each(|child| pending_results(child, found)),
        _ => {}
    }
}

/// Whether `condition` holds only when the restated result is non-empty:
/// `count >= N` with N at least one, or `count > N` with N at least zero
/// (`If a creature card is revealed this way`). Declined, the optional
/// instruction affected no object, so such a condition is false.
fn existential_result_condition(condition: &Value) -> bool {
    let pending = condition["left"]["kind"].as_str() == Some(ACTION_RESULT_OBJECTS);
    let threshold = condition["right"]["value"].as_i64();
    condition["kind"] == "compare"
        && pending
        && match (condition["operator"].as_str(), threshold) {
            (Some(">="), Some(value)) => value >= 1,
            (Some(">"), Some(value)) => value >= 0,
            _ => false,
        }
}

/// The count a pending restated result reads once its producer's objects are
/// `bound`: every bound object, or those its noun keeps (on last known
/// information for departed permanents). An aggregate or a total across an
/// optional instruction is not read here and fails.
fn bound_result_count(pending: &Value, bound: Value) -> Result<Value, &'static str> {
    if pending.get(ACTION_RESULT_AGGREGATE_FIELD).is_some() || pending.get(TOTAL_FIELD).is_some() {
        return Err("a restated count, not an aggregate, of the optional instruction's result");
    }
    let filter = pending.get("where").cloned().unwrap_or(Value::Null);
    if pending.get(LAST_KNOWN_FIELD).and_then(Value::as_bool) == Some(true) {
        let binding = match (bound["kind"].as_str(), bound["binding"].as_str()) {
            (Some("boundObjects"), Some(binding)) => binding.to_owned(),
            _ => return Err("an optional instruction that binds the objects it affected"),
        };
        return Ok(json!({
            "kind": "countBoundObjectsLastKnown",
            "binding": binding,
            "where": filter,
        }));
    }
    Ok(json!({
        "kind": "countObjects",
        "objects": if filter.is_null() {
            bound
        } else {
            json!({ "kind": "filterObjects", "objects": bound, "where": filter })
        },
    }))
}

/// Replaces every pending restated result under `value` equal to `pending`.
fn rewrite_pending_result(value: &mut Value, pending: &Value, count: &Value) {
    if value == pending {
        *value = count.clone();
        return;
    }
    match value {
        Value::Object(map) => map
            .values_mut()
            .for_each(|child| rewrite_pending_result(child, pending, count)),
        Value::Array(items) => items
            .iter_mut()
            .for_each(|child| rewrite_pending_result(child, pending, count)),
        _ => {}
    }
}

/// Absorbs one conditional at `index` into the optional instruction before
/// it, binding its restated result to that instruction's one action of the
/// restated verb.
fn absorb_into_previous_optional(
    effects: &mut Vec<Value>,
    index: usize,
) -> Result<(), &'static str> {
    const NO_OPTIONAL: &str =
        "the optional instruction just before the condition, whose action the phrase restates";
    let mut pending = Vec::new();
    pending_results(&effects[index]["condition"], &mut pending);
    let previous = index.checked_sub(1).ok_or(NO_OPTIONAL)?;
    if effects[previous]["kind"] != "optionalEffects"
        || effects[index]["else"]
            .as_array()
            .is_none_or(|branch| !branch.is_empty())
        || !existential_result_condition(&effects[index]["condition"])
    {
        return Err(
            "an existential condition (`a|an|one or more NOUN VERBed this way`) without another branch over the optional instruction just before it",
        );
    }
    let mut condition = effects[index]["condition"].clone();
    for result in &pending {
        let verb = result["verb"]
            .as_str()
            .and_then(ActionResultVerb::from_ir_name)
            .ok_or("a known restated verb")?;
        let members = effects[previous]["effects"]
            .as_array_mut()
            .ok_or(NO_OPTIONAL)?;
        let producers = members
            .iter()
            .enumerate()
            .filter(|(_, member)| verb.records_result(member))
            .map(|(position, _)| position)
            .collect::<Vec<_>>();
        let [position] = producers.as_slice() else {
            return Err(if producers.is_empty() {
                NO_OPTIONAL
            } else {
                "one action of the optional instruction recording the restated objects"
            });
        };
        let last = *position + 1 == members.len();
        let member = &mut members[*position];
        let existing = member
            .get("bind")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let bound = match existing {
            Some(existing) => json!({ "kind": "boundObjects", "binding": existing }),
            // The revealed cards, read right after the reveal: no action
            // changes which cards they are in between (CR 608.2c).
            None if member["kind"] == "revealCards" && last => member["cards"].clone(),
            None if member["kind"] == "revealCards" => action_result_objects(member, 0)?,
            None => {
                let binding = format!("optionalInstructionResult:{previous}.{position}");
                member["bind"] = json!(binding);
                json!({ "kind": "boundObjects", "binding": binding })
            }
        };
        let count = bound_result_count(result, bound)?;
        rewrite_pending_result(&mut condition, result, &count);
    }
    let mut conditional = effects.remove(index);
    conditional["condition"] = condition;
    effects[previous]["effects"]
        .as_array_mut()
        .ok_or(NO_OPTIONAL)?
        .push(conditional);
    Ok(())
}

/// `You may reveal that card. If an instant or sorcery card is revealed this
/// way, transform this creature.` (CR 608.2c): a condition that restates the
/// result of the optional instruction just before it. Declined, the
/// instruction affected no object, so an existential condition over its
/// result is false; performed, the condition reads the recorded objects.
/// The conditional (without another branch) is therefore the last part of
/// the optional instruction itself, read right after the action it
/// restates. Nested programs (branches, outcome bodies) are treated the same
/// way. A pending result left anywhere else (a negated or numeric test, an
/// other branch, no such optional instruction) is an explicit failure.
pub(in crate::oracle::canonical) fn absorb_optional_result_conditions(
    effects: &mut Vec<Value>,
) -> Result<(), &'static str> {
    for effect in effects.iter_mut() {
        absorb_nested(effect)?;
    }
    let mut index = 0;
    while index < effects.len() {
        let mut pending = Vec::new();
        pending_results(&effects[index]["condition"], &mut pending);
        if effects[index]["kind"] == "conditional" && !pending.is_empty() {
            absorb_into_previous_optional(effects, index)?;
            // The next instruction moved to `index`; the optional before it
            // may restate its result too.
            continue;
        }
        index += 1;
    }
    let mut remaining = Vec::new();
    effects
        .iter()
        .for_each(|effect| pending_results(effect, &mut remaining));
    if remaining.is_empty() {
        Ok(())
    } else {
        Err("an earlier action of this program that the phrase restates")
    }
}

/// Applies the absorption to every effect list nested in `effect` (the
/// branches of a conditional, an optional instruction's actions, outcome
/// bodies).
fn absorb_nested(effect: &mut Value) -> Result<(), &'static str> {
    let Value::Object(map) = effect else {
        return Ok(());
    };
    for (key, child) in map.iter_mut() {
        // A condition's operands are no effect list; its own pending
        // results are absorbed with the conditional that owns it.
        if key == "condition" {
            continue;
        }
        match child {
            Value::Array(items)
                if items
                    .iter()
                    .all(|item| item.get("kind").and_then(Value::as_str).is_some())
                    && !items.is_empty() =>
            {
                absorb_optional_result_conditions(items)?;
            }
            Value::Object(_) => absorb_nested(child)?,
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "action_result_lowering_tests.rs"]
mod tests;
