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
    // The caller proved a performer slot against the optional instruction.
    if pending.get("origin").is_some() {
        return Err("a restated result without an origin slot over an optional instruction");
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
        // `you` restates the optional instruction's own performer.
        if result
            .get("performer")
            .is_some_and(|performer| !restated_performer_matches(&effects[previous], performer))
        {
            return Err("an optional instruction performed by the restated performer");
        }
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
        if result
            .get("performer")
            .is_some_and(|performer| !restated_performer_matches(member, performer))
        {
            return Err("an optional action performed by the restated performer");
        }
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

/// Every pending member-step reader under `value` (`read_member_step_action`
/// keys it in the producer index space), each once.
fn collect_member_step_readers(value: &Value, found: &mut Vec<Value>) {
    match value {
        Value::Object(map) => {
            if map.get("kind").and_then(Value::as_str) == Some(ACTION_RESULT_QUANTITY)
                && map
                    .get("reader")
                    .and_then(Value::as_u64)
                    .is_some_and(|reader| reader as usize >= PRIOR_STEP_RESULT_OFFSET)
            {
                if !found.contains(value) {
                    found.push(value.clone());
                }
                return;
            }
            map.values()
                .for_each(|child| collect_member_step_readers(child, found));
        }
        Value::Array(items) => items
            .iter()
            .for_each(|child| collect_member_step_readers(child, found)),
        _ => {}
    }
}

/// The one per-member loop a lowered population action is, if it is one: a
/// sacrifice procedure (choices, then one batch) or a simultaneous life
/// loss has no per-member result.
fn single_member_loop(lowered: &[Value]) -> Option<&Value> {
    match lowered {
        [effect] if effect["kind"] == "forEachPlayer" && effect["bind"].is_string() => Some(effect),
        _ => None,
    }
}

/// The objects the preceding member action of the restated verb affected,
/// as the count a member-step reader of `pending` takes: the member body's
/// latest action recording that verb, bound under a compiler-assigned id
/// unless it already has one, then filtered by the restated noun.
fn member_restated_count(body: &mut [Value], pending: &Value) -> Result<Value, &'static str> {
    let verb = pending["verb"]
        .as_str()
        .and_then(ActionResultVerb::from_ir_name)
        .ok_or("a restated verb of the preceding member action")?;
    if pending.get("origin").is_some()
        || pending.get("performer").is_some()
        || pending.get(LAST_KNOWN_FIELD).is_some()
    {
        return Err("a member result without an origin, performer or last known slot");
    }
    let binding = bind_member_result(body, verb)?;
    let objects = json!({ "kind": "boundObjects", "binding": binding });
    let restated = match pending.get("where") {
        None | Some(Value::Null) => objects,
        Some(filter) => json!({ "kind": "filterObjects", "objects": objects, "where": filter }),
    };
    Ok(json!({ "kind": "countObjects", "objects": restated }))
}

/// The binding of the member body's latest action recording `verb`'s
/// objects, assigned by the compiler unless the action already binds them.
fn bind_member_result(body: &mut [Value], verb: ActionResultVerb) -> Result<String, &'static str> {
    let position = producer_positions(body)
        .into_iter()
        .rev()
        .find(|position| verb.records_result(producer_member(body, *position)))
        .ok_or("a preceding member action that the restated verb names")?;
    let member = producer_member_mut(body, position);
    Ok(match member.get("bind").and_then(Value::as_str) {
        Some(existing) => existing.to_owned(),
        None => {
            let binding = producer_amount_binding(position);
            member["bind"] = json!(binding);
            binding
        }
    })
}

/// The count of the objects one member's performance of a population
/// action affected, restated by a relative of a later population (`each
/// opponent who didn't discard a nonland card this way`, CR 608.2c): the
/// member body's latest action recording the restated verb, bound for the
/// member, then filtered by the restated noun (on last known information
/// for departed permanents, CR 608.2h). The producer loop evaluates it in
/// each member's own scope (`recordMemberValues`). A restated slot no
/// member record keeps (an origin, a performer) fails.
pub(in crate::oracle::canonical) fn member_restated_result_count(
    body: &mut [Value],
    reference: &ActionResultReferenceNode,
) -> Result<Value, &'static str> {
    member_pending_result_count(body, &lower_action_result_objects(reference)?)
}

/// The same count for a restated result already lowered to its `pending`
/// form.
pub(in crate::oracle::canonical) fn member_pending_result_count(
    body: &mut [Value],
    pending: &Value,
) -> Result<Value, &'static str> {
    if pending.get("origin").is_some() || pending.get("performer").is_some() {
        return Err("a member result without an origin or performer slot");
    }
    let verb = pending["verb"]
        .as_str()
        .and_then(ActionResultVerb::from_ir_name)
        .ok_or("a restated verb of the preceding member action")?;
    let binding = bind_member_result(body, verb)?;
    bound_result_count(
        pending,
        json!({ "kind": "boundObjects", "binding": binding }),
    )
}

/// Binds the member-step readers of a population's coordinated action list
/// (`Each player discards any number of cards, then draws that many cards`,
/// `... then draws cards equal to the greatest number of cards a player
/// discarded this way`, CR 608.2c, 101.4). Each action is its own loop that
/// finishes for every member before the next one starts, so a later
/// action reads what each member's preceding action produced through a
/// per-member record: the producer loop evaluates the restated quantity in
/// each member's own scope (`recordMemberValues`), and the reader reads the
/// value of the member the consumer loop is at, or the greatest value of
/// all members. A producer that is no single member loop, a consumer
/// `that many` outside a member loop, or no recorded quantity fails.
pub(in crate::oracle::canonical) fn bind_member_step_quantities(
    actions: &mut [Vec<Value>],
    scope: Option<&str>,
) -> Result<(), &'static str> {
    for consumer in 1..actions.len() {
        let mut pending = Vec::new();
        actions[consumer]
            .iter()
            .for_each(|effect| collect_member_step_readers(effect, &mut pending));
        if pending.is_empty() {
            continue;
        }
        let member_player = single_member_loop(&actions[consumer])
            .map(|effect| json!({ "kind": "boundValue", "id": effect["bind"].clone() }));
        let (before, after) = actions.split_at_mut(consumer);
        let producer = before.last_mut().expect("a consumer follows its producer");
        if single_member_loop(producer.as_slice()).is_none() {
            return Err("a preceding population action performed by each member in turn");
        }
        let producer = &mut producer[0];
        let mut records = Vec::new();
        for (ordinal, reader) in pending.iter().enumerate() {
            let record = format!(
                "{}:memberResult{consumer}.{ordinal}",
                scope.unwrap_or("quantified")
            );
            let body = producer["effects"]
                .as_array_mut()
                .ok_or("a member loop body")?;
            let quantity = reader["quantity"].as_str().unwrap_or_default();
            let (value, bound) = if quantity == "greatestPerPlayer" {
                (
                    member_restated_count(body, reader)?,
                    json!({ "kind": "greatestRecordedMemberValue", "record": record }),
                )
            } else {
                let kind = ActionResultQuantity::from_ir_name(quantity)
                    .filter(ActionResultQuantity::is_anaphor)
                    .ok_or("`that many` or `that much` of the preceding member action")?;
                let player = member_player
                    .clone()
                    .ok_or("a member loop that names the member whose result it restates")?;
                (
                    producer_amount(body, &kind)?,
                    json!({ "kind": "recordedMemberValue", "record": record, "player": player }),
                )
            };
            records.push(json!({ "as": record, "value": value }));
            after[0]
                .iter_mut()
                .for_each(|effect| rewrite_pending_result(effect, reader, &bound));
        }
        producer["recordMemberValues"] = Value::Array(records);
    }
    Ok(())
}

/// The separator of a part of a recorded result: `BINDING#from:ZONE` names
/// the objects of `BINDING` that left ZONE. The engine writes the parts
/// when it records a card move to exile (`resolution_records.rs`).
const ORIGIN_PARTITION: &str = "#from:";

/// The binding of the part of the result `binding` records that left `zone`.
pub(in crate::oracle::canonical) fn origin_partition_binding(binding: &str, zone: &str) -> String {
    format!("{binding}{ORIGIN_PARTITION}{zone}")
}

/// The binding and origin zone of a partition binding, if it is one.
fn split_origin_partition(binding: &str) -> Option<(&str, &str)> {
    binding.split_once(ORIGIN_PARTITION)
}

/// A temporary marker on a partition reader whose holder is `your`: the
/// lowering proves the producer took its cards of that zone only from the
/// controller's own zone, then removes the marker (`bind_restated_partitions`).
const CONTROLLER_HOLDER_MARKER: &str = "originHolderIsController";

/// The last known controller atom of a departure record (CR 608.2h): the
/// permanent was controlled by `player` as it last existed.
const LAST_KNOWN_CONTROLLER: &str = "lastKnownController";

/// The destination atom of a departure record (CR 700.4: a death is a move
/// from the battlefield to a graveyard).
const DEPARTED_TO: &str = "departedTo";

fn result_player(player: ResultPlayer) -> Option<Value> {
    match player {
        ResultPlayer::Controller => Some(controller()),
        // `they controlled` of a population member has no per-member
        // reading here.
        ResultPlayer::ActingPlayer => None,
    }
}

/// The departure-record atoms of a removal's restated result: the noun on
/// last known information, the last known controller, and a death.
fn last_known_atoms(filter: &RestatedResultFilter) -> Option<Vec<Value>> {
    let mut atoms = Vec::new();
    if let RestatedNoun::LastKnown(predicate) = &filter.noun {
        let lowered = lower_permanent_object_predicate(predicate);
        let generic = matches!(
            predicate,
            ObjectPredicate::ObjectKind(ObjectKind::Permanent)
        );
        if lowered.is_null() && !generic {
            return None;
        }
        if !lowered.is_null() {
            atoms.push(lowered);
        }
    }
    if let Some(player) = filter.last_controller {
        atoms.push(json!({ "kind": LAST_KNOWN_CONTROLLER, "player": result_player(player)? }));
    }
    if filter.died {
        atoms.push(json!({ "kind": DEPARTED_TO, "zone": "graveyard" }));
    }
    Some(atoms)
}

fn conjunction(mut atoms: Vec<Value>) -> Value {
    match atoms.len() {
        0 => Value::Null,
        1 => atoms.pop().expect("one atom"),
        _ => json!({ "kind": "and", "operands": atoms }),
    }
}

impl RestatedResultFilter {
    /// Whether the reading needs the departed permanents' records.
    fn reads_last_known(&self) -> bool {
        matches!(self.noun, RestatedNoun::LastKnown(_))
            || self.last_controller.is_some()
            || self.died
    }
}

impl ActionResultFilter {
    /// The objects of the result recorded under `binding` the filter keeps,
    /// as an object expression. A last known reading has no object
    /// expression (a departed permanent is read only through its record):
    /// `None`, and the consumer fails explicitly.
    pub(in crate::oracle::canonical) fn lower_objects(&self, binding: &str) -> Option<Value> {
        let bound = |binding: &str| json!({ "kind": "boundObjects", "binding": binding });
        match self {
            Self::All => Some(bound(binding)),
            Self::Cards(predicate) => Some(json!({
                "kind": "filterObjects",
                "objects": bound(binding),
                "where": lower_card_object_predicate(predicate),
            })),
            Self::Restated(filter) if filter.reads_last_known() => None,
            Self::Restated(filter) => {
                let mut objects = match filter.origin {
                    Some(zone) => bound(&origin_partition_binding(binding, zone.ir_name())),
                    None => bound(binding),
                };
                if filter.origin_is_controllers {
                    objects[CONTROLLER_HOLDER_MARKER] = json!(true);
                }
                Some(match &filter.noun {
                    RestatedNoun::Cards(predicate) => json!({
                        "kind": "filterObjects",
                        "objects": objects,
                        "where": lower_card_object_predicate(predicate),
                    }),
                    _ => objects,
                })
            }
        }
    }

    /// The number of objects of the result recorded under `binding` the
    /// filter keeps. A last known reading counts the departures whose
    /// record satisfies every atom (`countBoundObjectsLastKnown`).
    pub(in crate::oracle::canonical) fn lower_count(&self, binding: &str) -> Option<Value> {
        if let Self::Restated(filter) = self
            && filter.reads_last_known()
        {
            return Some(json!({
                "kind": "countBoundObjectsLastKnown",
                "binding": binding,
                "where": conjunction(last_known_atoms(filter)?),
            }));
        }
        Some(json!({ "kind": "countObjects", "objects": self.lower_objects(binding)? }))
    }
}

/// The pending count of a restated result with adjuncts or a death
/// (`effects/numeric.rs` `lower_action_result_objects`): the noun and every
/// slot as fields of the pending reader, which the program lowering binds to
/// the nearest producer of the verb (`bind_restated_slots`).
pub(in crate::oracle::canonical) fn lower_restated_result_objects(
    reference: &ActionResultReferenceNode,
) -> Result<Value, &'static str> {
    const UNREAD: &str = "a restated noun the producing action guarantees or keeps readable";
    let adjuncts = reference.adjuncts;
    let died = reference.verb == ActionResultVerb::Died;
    let generic = matches!(
        reference.predicate,
        ObjectPredicate::ObjectKind(ObjectKind::Card | ObjectKind::Permanent)
    );
    let mut pending = json!({ "kind": ACTION_RESULT_OBJECTS, "verb": reference.verb.ir_name() });
    if died || adjuncts.last_controller.is_some() {
        if !matches!(
            reference.verb,
            ActionResultVerb::Destroyed | ActionResultVerb::Sacrificed | ActionResultVerb::Died
        ) || adjuncts.origin.is_some()
        {
            return Err("a past controller or a death restated from a removal of permanents");
        }
        let noun = if generic {
            RestatedNoun::LastKnown(ObjectPredicate::ObjectKind(ObjectKind::Permanent))
        } else if reference.predicate.is_in_domain(ObjectKind::Permanent) {
            RestatedNoun::LastKnown(reference.predicate.clone())
        } else {
            return Err(UNREAD);
        };
        let filter = RestatedResultFilter {
            noun,
            origin: None,
            origin_is_controllers: false,
            last_controller: adjuncts.last_controller,
            died,
        };
        pending["where"] = conjunction(
            last_known_atoms(&filter)
                .ok_or("a past controller this program can read (`you controlled`)")?,
        );
        pending[LAST_KNOWN_FIELD] = json!(true);
    } else {
        pending["where"] = if generic {
            Value::Null
        } else if reference.verb.preserves_card_characteristics()
            && reference.predicate.is_in_domain(ObjectKind::Card)
        {
            lower_card_object_predicate(&reference.predicate)
        } else {
            return Err(UNREAD);
        };
    }
    if let Some(zone) = adjuncts.origin {
        if reference.verb != ActionResultVerb::Exiled {
            return Err("an origin zone restated from an exile");
        }
        pending["origin"] = json!(zone.ir_name());
        if adjuncts.origin_is_controllers {
            pending[CONTROLLER_HOLDER_MARKER] = json!(true);
        }
    }
    match adjuncts.performer {
        None => {}
        Some(ResultPlayer::Controller) => pending["performer"] = json!("controller"),
        Some(ResultPlayer::ActingPlayer) => {
            return Err(
                "a performer this program records the result of (`you`, or a single performer)",
            );
        }
    }
    Ok(pending)
}

/// The zones the cards of the object expression `objects` may be in when a
/// move takes them, read from the lowered program `effects` (a choice's
/// candidate zones, a zone's cards, a union of both). `None` when the
/// expression does not name its zones: the origin cannot be proved.
fn possible_origin_zones(objects: &Value, effects: &[Value], depth: usize) -> Option<Vec<Value>> {
    if depth > 16 {
        return None;
    }
    match objects["kind"].as_str()? {
        "cardsInZone" => Some(vec![objects["zone"].clone()]),
        "union" => {
            let mut zones = Vec::new();
            for set in objects["sets"].as_array()? {
                zones.extend(possible_origin_zones(set, effects, depth + 1)?);
            }
            Some(zones)
        }
        "filterObjects" => possible_origin_zones(&objects["objects"], effects, depth + 1),
        "decisionResult" => {
            let id = objects["decisionId"].as_str()?;
            let choice = effects.iter().find(|effect| {
                effect["kind"] == "chooseCards" && effect["id"].as_str() == Some(id)
            })?;
            possible_origin_zones(&choice["from"], effects, depth + 1)
        }
        _ => None,
    }
}

/// Proves that the producer at `position` of `effects` may take cards from
/// `zone` (and, for `your`, only from the controller's zone of that kind):
/// its explicit source zone, or the zones of the cards it moves.
fn prove_restated_origin(
    effects: &[Value],
    position: usize,
    zone: &str,
    controllers: bool,
) -> Result<(), &'static str> {
    const UNPROVED: &str = "a producing exile whose cards may come from the restated origin zone";
    let producer = &effects[position];
    if producer["kind"] != "moveCards" || producer["to"]["kind"] != "exile" {
        return Err("a card move to exile that records the zones its cards left");
    }
    let zones = match producer.get("from") {
        Some(from) => {
            vec![json!({ "kind": from["kind"].clone(), "player": from["player"].clone() })]
        }
        None => possible_origin_zones(&producer["cards"], effects, 0).ok_or(UNPROVED)?,
    };
    let matching = zones
        .iter()
        .filter(|candidate| candidate["kind"].as_str() == Some(zone))
        .collect::<Vec<_>>();
    if matching.is_empty() {
        return Err(UNPROVED);
    }
    if controllers
        && matching
            .iter()
            .any(|candidate| candidate["player"] != controller())
    {
        return Err("a producing exile that takes cards of that zone only from your own");
    }
    Ok(())
}

/// Whether the performer slot `performer` of a pending reader restates the
/// producer: the controller performs an action without another performer
/// or player. A population loop (`each player discards a card. If you
/// discarded a card this way, ...`) collects every member's result, not the
/// controller's own: it never restates `you` (CR 608.2c).
fn restated_performer_matches(producer: &Value, performer: &Value) -> bool {
    match performer.as_str() {
        None => true,
        Some("controller") => {
            !matches!(
                producer.get("kind").and_then(Value::as_str),
                Some("forEachPlayer" | "forEachObject")
            ) && producer.get("performer").is_none()
                && producer
                    .get("player")
                    .is_none_or(|player| *player == controller())
        }
        Some(_) => false,
    }
}

/// The objects a pending restated reader `pending` reads once its producer
/// at `position` of `effects` is `bound`: the performer must restate the
/// producer's own, and an origin reads the part of the result that left
/// that zone, which the producer must be able to take cards from.
pub(in crate::oracle::canonical) fn bind_restated_slots(
    pending: &serde_json::Map<String, Value>,
    bound: Value,
    effects: &[Value],
    position: usize,
) -> Result<Value, &'static str> {
    if let Some(performer) = pending.get("performer")
        && !restated_performer_matches(&effects[position], performer)
    {
        return Err("a producing action performed by the restated performer");
    }
    let Some(zone) = pending.get("origin").and_then(Value::as_str) else {
        return Ok(bound);
    };
    let controllers = pending
        .get(CONTROLLER_HOLDER_MARKER)
        .and_then(Value::as_bool)
        == Some(true);
    prove_restated_origin(effects, position, zone, controllers)?;
    let binding = match (bound["kind"].as_str(), bound["binding"].as_str()) {
        (Some("boundObjects"), Some(binding)) => binding.to_owned(),
        _ => return Err("a producing exile that binds the cards it moved"),
    };
    Ok(json!({ "kind": "boundObjects", "binding": origin_partition_binding(&binding, zone) }))
}

/// The index of the producer an action-result reader under `map` names:
/// `boundObjects` of `actionResult:N` or of one of its parts
/// (`actionResult:N#from:ZONE`), or a last known count of `actionResult:N`.
pub(in crate::oracle::canonical) fn restated_reader_index(
    map: &serde_json::Map<String, Value>,
) -> Option<usize> {
    if !matches!(
        map.get("kind").and_then(Value::as_str),
        Some("boundObjects" | "countBoundObjectsLastKnown")
    ) {
        return None;
    }
    let binding = map.get("binding").and_then(Value::as_str)?;
    let binding = split_origin_partition(binding).map_or(binding, |(whole, _)| whole);
    binding.strip_prefix("actionResult:")?.parse::<usize>().ok()
}

/// Whether `effect` records the objects `verb` restates: the action itself
/// (`records_result`), or a population loop (`forEachPlayer`) whose body
/// has exactly one such action, every member's result together (CR 101.4).
pub(in crate::oracle::canonical) fn records_restated_result(
    verb: ActionResultVerb,
    effect: &Value,
) -> bool {
    verb.records_result(effect) || loop_member_position(verb, effect).is_some()
}

fn loop_member_position(verb: ActionResultVerb, effect: &Value) -> Option<usize> {
    if effect["kind"] != "forEachPlayer" {
        return None;
    }
    let body = effect["effects"].as_array()?;
    let mut members = body
        .iter()
        .enumerate()
        .filter(|(_, member)| verb.records_result(member));
    match (members.next(), members.next()) {
        (Some((position, _)), None) => Some(position),
        _ => None,
    }
}

/// The stable objects the producer `effect` (program action `effect_index`)
/// affected with `verb`: the shared `action_result_objects` of the action,
/// or, for a population loop, the union its members' results collect into
/// (`collect`, CR 101.4). An existing collection is reused only when it
/// collects exactly that member result.
pub(in crate::oracle::canonical) fn restated_producer_objects(
    effect: &mut Value,
    effect_index: usize,
    verb: ActionResultVerb,
) -> Result<Value, &'static str> {
    let Some(position) = loop_member_position(verb, effect) else {
        return action_result_objects(effect, effect_index);
    };
    let union = action_result_binding(effect_index);
    let member = &mut effect["effects"][position];
    let member_binding = match member.get("bind").and_then(Value::as_str) {
        Some(existing) => existing.to_owned(),
        None => {
            let binding = format!("{union}:member");
            member["bind"] = json!(binding);
            binding
        }
    };
    let collected = json!({ "kind": "boundObjects", "binding": member_binding });
    match effect.get("collect") {
        Some(collect) if collect["objects"] == collected => {
            let binding = collect["bind"]
                .as_str()
                .ok_or("a population loop collection with a binding")?;
            Ok(json!({ "kind": "boundObjects", "binding": binding }))
        }
        Some(_) => Err("a population loop that collects the restated member results"),
        None => {
            effect["collect"] = json!({ "bind": union, "objects": collected });
            Ok(json!({ "kind": "boundObjects", "binding": union }))
        }
    }
}

/// Rebinds the restated readers of producer `binding` once its stable
/// objects are `objects` (another binding of the producer), proves each
/// origin part against the producer at `position`, and removes the holder
/// markers. A part or a last known count of a producer without a binding
/// (a revealed stable set) fails explicitly.
pub(in crate::oracle::canonical) fn bind_restated_partitions(
    effects: &mut [Value],
    position: usize,
    binding: &str,
    objects: &Value,
) -> Result<(), &'static str> {
    let actual = match (objects["kind"].as_str(), objects["binding"].as_str()) {
        (Some("boundObjects"), Some(actual)) => Some(actual.to_owned()),
        _ => None,
    };
    let mut readers = Vec::new();
    for effect in effects.iter() {
        collect_slot_readers(effect, binding, &mut readers);
    }
    for (zone, controllers) in readers
        .iter()
        .filter_map(|(zone, controllers)| zone.as_ref().map(|zone| (zone.clone(), *controllers)))
    {
        prove_restated_origin(effects, position, &zone, controllers)?;
    }
    if !readers.is_empty() && actual.is_none() {
        return Err("a producing action that binds the objects a restated part reads");
    }
    if let Some(actual) = actual {
        for effect in effects.iter_mut() {
            rebind_slot_readers(effect, binding, &actual);
        }
    }
    Ok(())
}

/// Every part reader (`Some(zone)`) or last known count (`None`) of
/// `binding` under `value`, with its holder marker.
fn collect_slot_readers(value: &Value, binding: &str, found: &mut Vec<(Option<String>, bool)>) {
    match value {
        Value::Object(map) => {
            let kind = map.get("kind").and_then(Value::as_str);
            let reader = map.get("binding").and_then(Value::as_str);
            match (kind, reader) {
                (Some("boundObjects"), Some(reader)) => {
                    if let Some((whole, zone)) = split_origin_partition(reader)
                        && whole == binding
                    {
                        let controllers =
                            map.get(CONTROLLER_HOLDER_MARKER).and_then(Value::as_bool)
                                == Some(true);
                        found.push((Some(zone.to_owned()), controllers));
                    }
                }
                (Some("countBoundObjectsLastKnown"), Some(reader)) if reader == binding => {
                    found.push((None, false));
                }
                _ => {}
            }
            map.values()
                .for_each(|child| collect_slot_readers(child, binding, found));
        }
        Value::Array(items) => items
            .iter()
            .for_each(|child| collect_slot_readers(child, binding, found)),
        _ => {}
    }
}

fn rebind_slot_readers(value: &mut Value, binding: &str, actual: &str) {
    match value {
        Value::Object(map) => {
            let kind = map.get("kind").and_then(Value::as_str).map(str::to_owned);
            let reader = map
                .get("binding")
                .and_then(Value::as_str)
                .map(str::to_owned);
            match (kind.as_deref(), reader) {
                (Some("boundObjects"), Some(reader)) => {
                    if let Some((whole, zone)) = split_origin_partition(&reader)
                        && whole == binding
                    {
                        map.insert(
                            "binding".to_owned(),
                            json!(origin_partition_binding(actual, zone)),
                        );
                        map.remove(CONTROLLER_HOLDER_MARKER);
                    }
                }
                (Some("countBoundObjectsLastKnown"), Some(reader)) if reader == binding => {
                    map.insert("binding".to_owned(), json!(actual));
                }
                _ => {}
            }
            map.values_mut()
                .for_each(|child| rebind_slot_readers(child, binding, actual));
        }
        Value::Array(items) => items
            .iter_mut()
            .for_each(|child| rebind_slot_readers(child, binding, actual)),
        _ => {}
    }
}

/// `two cards that share a color were milled this way` (CR 105.2, 205.3,
/// 608.2c): the largest group of restated objects that share one value of
/// the characteristic, the shared `mostCommon` aggregate over the
/// producer's recorded objects. The program lowering binds the pending
/// result as for any restated aggregate. Only cards that keep their
/// characteristics where the action put them are read: a departed
/// permanent's last known characteristics are not what the aggregate
/// reads. A characteristic the aggregate has no value set for (every land
/// type, the permanent types only) fails explicitly.
pub(in crate::oracle::canonical) fn lower_action_result_sharing_group(
    reference: &ActionResultReferenceNode,
    characteristic: SharedCharacteristic,
) -> Result<Value, &'static str> {
    let property = match characteristic {
        SharedCharacteristic::Color => "colors",
        SharedCharacteristic::CardType => "cardTypes",
        SharedCharacteristic::CreatureType => "creatureTypes",
        SharedCharacteristic::Name => "names",
        SharedCharacteristic::ManaValue => "manaValue",
        SharedCharacteristic::LandType | SharedCharacteristic::PermanentType => {
            return Err(
                "a shared color, card type, creature type, name or mana value among the restated objects",
            );
        }
    };
    if !reference.verb.preserves_card_characteristics() {
        return Err("a restated result of cards that keep their characteristics");
    }
    let mut unshared = reference.clone();
    unshared.sharing = None;
    let mut pending = lower_action_result_objects(&unshared)?;
    if pending["kind"].as_str() != Some(ACTION_RESULT_OBJECTS)
        || pending.get("lastKnown").is_some()
        || pending.get(ACTION_RESULT_AGGREGATE_FIELD).is_some()
    {
        return Err("a restated card result whose objects the program binds");
    }
    pending[ACTION_RESULT_AGGREGATE_FIELD] = json!({
        "function": "mostCommon",
        "property": property,
    });
    Ok(pending)
}

#[cfg(test)]
#[path = "action_result_lowering_tests.rs"]
mod tests;
