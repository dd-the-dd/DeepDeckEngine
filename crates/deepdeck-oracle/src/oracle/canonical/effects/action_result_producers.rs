//! Producers of restated quantities that are not one top-level runtime
//! action of the program (CR 608.2c).
//!
//! `install_action_result_quantities` binds a `that many` / `that much` to
//! the one top-level action of the antecedent instruction that records it.
//! Two other typed producers are read here, with the same field table
//! (`ActionResultQuantity::produced_by`):
//!
//! ```text
//! antecedent instruction                     reader
//! forEachPlayer P { ... member action ... }   a later forEachPlayer over P:
//!   (`Each player shuffles ..., then draws     recordedMemberValue(record,
//!    that many cards`, CR 101.4)                 the reader loop's member)
//! conditional sentence whose condition reads  the first action of its branch:
//!   one recorded quantity (`If excess damage   that same recorded quantity
//!   was dealt ... this way, create that many`)
//! ```
//!
//! A per-member result is never summed into a shared total, and a reader
//! outside a loop over the same population fails explicitly. Two candidate
//! producers of one reader are ambiguous and fail with their own diagnostic.
use super::super::*;

/// The diagnostic of a `that many` / `that much` two typed producers answer.
pub(in crate::oracle::canonical) const AMBIGUOUS_RESTATED_QUANTITY: &str = "exactly one antecedent for the restated quantity; the preceding action and the condition before it both record one";

/// One runtime action inside the body of a population loop that records the
/// restated quantity (`member` is its position in the loop body).
pub(in crate::oracle::canonical) struct MemberProducer {
    pub loop_position: usize,
    pub member: usize,
    pub field: ActionResultField,
}

/// The runtime actions of `effects[from..to]` that record `kind` when the
/// instruction is exactly one population loop (`forEachPlayer` with its own
/// member binding): its body's top-level actions, a number chosen before a
/// number of affected objects as the top-level search prefers. `None` when
/// the instruction is no such loop; `Some(Err)` when the loop body records
/// none or several candidates.
pub(in crate::oracle::canonical) fn member_loop_producer(
    effects: &[Value],
    from: usize,
    to: usize,
    kind: &ActionResultQuantity,
) -> Option<Result<MemberProducer, &'static str>> {
    let [loop_effect] = effects.get(from..to)? else {
        return None;
    };
    if loop_effect["kind"] != "forEachPlayer" || !loop_effect["bind"].is_string() {
        return None;
    }
    let body = loop_effect["effects"].as_array()?;
    let candidates = body
        .iter()
        .enumerate()
        .filter_map(|(member, effect)| {
            let field = kind.produced_by(effect["kind"].as_str()?)?;
            super::resolution_object_choice::number_choice_produces(effect)
                .then_some((member, field))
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
    Some(match candidates.as_slice() {
        [(member, field)] => Ok(MemberProducer {
            loop_position: from,
            member: *member,
            field: *field,
        }),
        [] => Err("a member action of the population loop that records the restated quantity"),
        _ => Err("one member action of the population loop recording the restated quantity"),
    })
}

/// Whether `value` holds the pending reader `(reader, quantity)`.
fn holds_reader(value: &Value, reader: usize, quantity: &str) -> bool {
    match value {
        Value::Object(map) => {
            (map.get("kind").and_then(Value::as_str) == Some(ACTION_RESULT_QUANTITY)
                && map.get("reader").and_then(Value::as_u64) == Some(reader as u64)
                && map.get("quantity").and_then(Value::as_str) == Some(quantity))
                || map
                    .values()
                    .any(|child| holds_reader(child, reader, quantity))
        }
        Value::Array(items) => items
            .iter()
            .any(|child| holds_reader(child, reader, quantity)),
        _ => false,
    }
}

/// Rewrites the pending reader `(reader, quantity)` under `value` into `bound`.
fn rewrite_reader(value: &mut Value, reader: usize, quantity: &str, bound: &Value) {
    match value {
        Value::Object(map) => {
            if map.get("kind").and_then(Value::as_str) == Some(ACTION_RESULT_QUANTITY)
                && map.get("reader").and_then(Value::as_u64) == Some(reader as u64)
                && map.get("quantity").and_then(Value::as_str) == Some(quantity)
            {
                *value = bound.clone();
                return;
            }
            map.values_mut()
                .for_each(|child| rewrite_reader(child, reader, quantity, bound));
        }
        Value::Array(items) => items
            .iter_mut()
            .for_each(|child| rewrite_reader(child, reader, quantity, bound)),
        _ => {}
    }
}

/// Binds the reader `(reader, quantity)` to the per-member result of the
/// population loop `producer` (CR 101.4, 608.2c): the member action records
/// the quantity in its own field, the loop records its value for each member
/// once that member's body ran (`recordMemberValues`), and every reader reads
/// the value of the member its own loop is at. Every top-level action that
/// holds the reader must be a later loop over the same population; a reader
/// outside one (a shared total) fails.
pub(in crate::oracle::canonical) fn bind_member_loop_reader(
    effects: &mut [Value],
    producer: &MemberProducer,
    producer_index: usize,
    reader: usize,
    quantity: &str,
) -> Result<(), &'static str> {
    let population = effects[producer.loop_position]["players"].clone();
    let consumers = (0..effects.len())
        .filter(|position| holds_reader(&effects[*position], reader, quantity))
        .collect::<Vec<_>>();
    if consumers.is_empty() {
        return Err("a later instruction that reads the per-member quantity");
    }
    for position in &consumers {
        let consumer = &effects[*position];
        if *position <= producer.loop_position
            || consumer["kind"] != "forEachPlayer"
            || consumer["players"] != population
            || !consumer["bind"].is_string()
        {
            return Err(
                "a reader performed by each member of the same population as the producing loop",
            );
        }
    }
    let member = &mut effects[producer.loop_position]["effects"][producer.member];
    let field = producer.field.ir_field();
    let binding = match member.get(field).and_then(Value::as_str) {
        Some(existing) => existing.to_owned(),
        None => {
            let binding = action_result_binding(producer_index);
            member[field] = json!(binding);
            binding
        }
    };
    let record = format!("memberActionResult:{producer_index}.{reader}.{quantity}");
    let value = producer.field.reader(&binding);
    let entry = json!({ "as": record.clone(), "value": value });
    let loop_effect = &mut effects[producer.loop_position];
    if let Some(records) = loop_effect
        .get_mut("recordMemberValues")
        .and_then(Value::as_array_mut)
    {
        records.push(entry);
    } else {
        loop_effect["recordMemberValues"] = json!([entry]);
    }
    for position in consumers {
        let bound = json!({
            "kind": "recordedMemberValue",
            "record": record,
            "player": { "kind": "boundValue", "id": effects[position]["bind"].clone() },
        });
        rewrite_reader(&mut effects[position], reader, quantity, &bound);
    }
    Ok(())
}

/// Every binding a runtime action of `effects` records a result under.
fn recorded_bindings(effects: &[Value]) -> Vec<String> {
    fn walk(value: &Value, found: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                for field in [
                    "bind",
                    "bindCountAs",
                    "bindExcessAs",
                    "bindExcessToSecondAs",
                    "bindDealtAs",
                    "bindDamagedPlayersAs",
                ] {
                    if let Some(binding) = map.get(field).and_then(Value::as_str)
                        && map.contains_key("kind")
                        && !found.iter().any(|known| known == binding)
                    {
                        found.push(binding.to_owned());
                    }
                }
                map.values().for_each(|child| walk(child, found));
            }
            Value::Array(items) => items.iter().for_each(|child| walk(child, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    effects.iter().for_each(|effect| walk(effect, &mut found));
    found
}

/// The one recorded quantity a lowered condition reads (`If excess damage
/// was dealt to a permanent this way`: the excess an earlier action of the
/// program recorded), as the numeric expression it reads it with: a bound
/// value, or a count of bound objects. `None` when the condition reads no
/// recorded quantity or several distinct ones.
pub(in crate::oracle::canonical) fn condition_restated_quantity(
    condition: &Value,
    earlier: &[Value],
) -> Option<Value> {
    fn walk(value: &Value, recorded: &[String], found: &mut Vec<Value>) {
        match value {
            Value::Object(map) => {
                let reads = match map.get("kind").and_then(Value::as_str) {
                    Some("boundValue") => map
                        .get("id")
                        .and_then(Value::as_str)
                        .is_some_and(|id| recorded.iter().any(|known| known == id)),
                    Some("countObjects") => map.get("objects").is_some_and(|objects| {
                        objects["kind"] == "boundObjects"
                            && objects["binding"]
                                .as_str()
                                .is_some_and(|id| recorded.iter().any(|known| known == id))
                    }),
                    _ => false,
                };
                if reads {
                    if !found.contains(value) {
                        found.push(value.clone());
                    }
                    return;
                }
                map.values().for_each(|child| walk(child, recorded, found));
            }
            Value::Array(items) => items.iter().for_each(|child| walk(child, recorded, found)),
            _ => {}
        }
    }
    let recorded = recorded_bindings(earlier);
    let mut found = Vec::new();
    walk(condition, &recorded, &mut found);
    match <[Value; 1]>::try_from(found) {
        Ok([quantity]) => Some(quantity),
        Err(_) => None,
    }
}
