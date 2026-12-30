//! The recorded members of a battlefield collection an action acted on
//! (CR 608.2c, 108.4).
//!
//! `Gain control of all creatures target opponent controls until end of
//! turn. Untap those creatures.`: the gain of control changes the controller
//! the query tests, so reading `creatures target opponent controls` again
//! finds none of them. The parser names such a set by its producer
//! (`affected_collection_reference`); this pass records the collection the
//! producing action acts on, as that action begins, under one binding per
//! producer, and only when a later primitive of the same sequence reads it.
//! The producer's own lowered collection is recorded unchanged, so the
//! binding holds exactly the objects the action found.
use super::*;

/// The binding of the members the collection action `producer` acted on.
pub(in crate::oracle::canonical) fn affected_collection_binding(producer: usize) -> String {
    format!("affectedCollection{producer}")
}

/// Whether some primitive of `effects` reads `binding`.
fn reads_binding(effects: &[Value], binding: &str) -> bool {
    fn walk(value: &Value, binding: &str) -> bool {
        match value {
            Value::Array(values) => values.iter().any(|value| walk(value, binding)),
            Value::Object(object) => {
                (matches!(
                    object.get("kind").and_then(Value::as_str),
                    Some("boundObjects" | "singleBoundObject" | "boundObject")
                ) && object.get("binding").and_then(Value::as_str) == Some(binding))
                    || object.values().any(|value| walk(value, binding))
            }
            _ => false,
        }
    }
    effects.iter().any(|effect| walk(effect, binding))
}

/// The distinct battlefield collections (`eachPermanent`) the lowered
/// primitives of one action read.
fn lowered_collections(effects: &[Value]) -> Vec<Value> {
    fn collect(value: &Value, found: &mut Vec<Value>) {
        match value {
            Value::Array(values) => values.iter().for_each(|value| collect(value, found)),
            Value::Object(object) => {
                if object.get("kind").and_then(Value::as_str) == Some("eachPermanent") {
                    if !found.contains(value) {
                        found.push(value.clone());
                    }
                    return;
                }
                object.values().for_each(|value| collect(value, found));
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    effects
        .iter()
        .for_each(|effect| collect(effect, &mut found));
    found
}

/// Whether a collection excludes another object it is anchored on (`each
/// other creature that shares a color with it`, `isAnchor`).
fn excludes_an_anchor(value: &Value) -> bool {
    match value {
        Value::Object(object) => {
            (object.get("kind").and_then(Value::as_str) == Some("not")
                && object
                    .get("operand")
                    .and_then(|operand| operand.get("kind"))
                    .and_then(Value::as_str)
                    == Some("isAnchor"))
                || object.values().any(excludes_an_anchor)
        }
        Value::Array(values) => values.iter().any(excludes_an_anchor),
        _ => false,
    }
}

/// The subject slots of an object action.
const SUBJECT_SLOTS: &[&str] = &["permanent", "object", "objects", "cards"];

/// Whether a lowered primitive of a producing action acts on a subject other
/// than the recorded `collection`.
fn acts_on_other_subject(effect: &Value, collection: &Value) -> bool {
    SUBJECT_SLOTS
        .iter()
        .filter_map(|slot| effect.get(*slot))
        .any(|subject| subject != collection)
}

/// Records, before each producing action, the collection it acts on when a
/// later primitive reads the producer's set. `action_starts` holds the
/// top-level start of every action (and one past the last); positions after
/// an inserted record are shifted so later passes keep their ranges. A read
/// whose producer lowered no single collection is refused explicitly.
pub(super) fn record_affected_collections_when_read(
    cursor: &mut OracleTokenCursor<'_>,
    connectors: &[EffectConnector],
    action_count: usize,
    action_starts: &mut [(usize, usize)],
    effects: &mut Vec<Value>,
) -> Result<(), EffectSequenceLoweringFailure> {
    for producer in (0..action_count).rev() {
        let binding = affected_collection_binding(producer);
        if !reads_binding(effects, &binding) {
            continue;
        }
        cursor.enter("lower.affected-collection.record");
        let (Some(&(from, _)), Some(&(to, _))) =
            (action_starts.get(producer), action_starts.get(producer + 1))
        else {
            return Err(EffectSequenceLoweringFailure::UnsupportedSupportLimit(
                cursor.fail("a lowered action whose collection a later action names"),
            ));
        };
        let [collection] = lowered_collections(&effects[from..to])
            .try_into()
            .map_err(|_| {
                EffectSequenceLoweringFailure::UnsupportedSupportLimit(
                    cursor.fail("one battlefield collection the producing action acts on"),
                )
            })?;
        // `Tap Rohgahh and all creatures named Kobolds of Kher Keep, then an
        // opponent gains control of them`: the reader names every object the
        // producer acted on. A primitive of the producer acting on another
        // subject, or the same verb on a coordinated object read as the
        // `and`-joined action before it, is outside the recorded collection.
        // Refused rather than narrowed to the collection.
        cursor.enter("lower.affected-collection.other-subject");
        let coordinated = producer
            .checked_sub(1)
            .filter(|previous| connectors.get(*previous) == Some(&EffectConnector::And))
            .and_then(|previous| action_starts.get(previous))
            .is_some_and(|&(previous_from, _)| {
                effects[previous_from..from].iter().any(|effect| {
                    effects[from..to]
                        .iter()
                        .any(|own| own["kind"] == effect["kind"])
                })
            });
        if coordinated
            || effects[from..to]
                .iter()
                .any(|effect| acts_on_other_subject(effect, &collection))
        {
            return Err(EffectSequenceLoweringFailure::UnsupportedSupportLimit(
                cursor.fail("a producing action that acts only on the recorded collection"),
            ));
        }
        // `Untap target creature and each other creature that shares a color
        // with it. Those creatures get +2/+0`: the excluded anchor may be a
        // coordinated member of the set the reader names, which the recorded
        // collection does not hold. Refused rather than narrowed.
        if excludes_an_anchor(&collection) {
            cursor.enter("lower.affected-collection.sibling-anchor");
            return Err(EffectSequenceLoweringFailure::UnsupportedSupportLimit(
                cursor.fail(
                    "a recorded collection that excludes no sibling object the reader may name",
                ),
            ));
        }
        effects.insert(
            from,
            json!({
                "kind": "bind",
                "id": binding,
                "value": collection,
            }),
        );
        action_starts
            .iter_mut()
            .skip(producer + 1)
            .for_each(|(start, _)| *start += 1);
    }
    Ok(())
}

/// The binding of the mana value the spell countered by action `producer`
/// had on the stack.
fn countered_mana_value_binding(producer: usize) -> String {
    format!("counteredSpellManaValue{producer}")
}

/// `Counter target spell. ... that spell's mana value` (CR 608.2h, 701.6a):
/// the countered spell is a card in another zone when a later action
/// measures it, so its mana value is recorded as the counter action begins,
/// while it is still a spell with its announced X (CR 202.3e). Each later
/// read of it, including one of a delayed trigger the program creates, reads
/// that record. A read whose counter action is no top-level action of the
/// program is refused.
pub(super) fn record_countered_mana_values_when_read(
    cursor: &mut OracleTokenCursor<'_>,
    sequence: &EffectSequenceNode,
    target_bindings: &[(TargetBinding, String)],
    action_starts: &mut [(usize, usize)],
    effects: &mut Vec<Value>,
) -> Result<(), EffectSequenceLoweringFailure> {
    for producer in (0..sequence.effects.len()).rev() {
        if !matches!(
            &sequence.effects[producer],
            LocalEffectNode::CounterSpell(counter)
                if !counter.event_spell && counter.bound.is_none()
        ) {
            continue;
        }
        let Some((_, target_id)) = target_bindings
            .iter()
            .find(|(binding, _)| binding.effect_index == producer && binding.slot_index == 0)
        else {
            continue;
        };
        let read = json!({"kind": "manaValueOf", "object": super::chosen_target(target_id)});
        if !effects.iter().any(|effect| contains_value(effect, &read)) {
            continue;
        }
        cursor.enter("lower.counter.recorded-mana-value");
        let from = action_starts.get(producer).map(|(start, _)| *start);
        let Some(from) = from.filter(|from| {
            effects.get(*from).is_some_and(|effect| {
                effect["kind"] == "counterSpell"
                    && effect["spell"] == super::chosen_target(target_id)
            })
        }) else {
            return Err(EffectSequenceLoweringFailure::UnsupportedSupportLimit(
                cursor.fail("a top-level counter action whose spell a later action measures"),
            ));
        };
        let binding = countered_mana_value_binding(producer);
        let recorded = json!({"kind": "boundValue", "id": binding});
        effects
            .iter_mut()
            .for_each(|effect| replace_json_value(effect, &read, &recorded));
        effects.insert(from, json!({"kind": "bind", "id": binding, "value": read}));
        action_starts
            .iter_mut()
            .skip(producer + 1)
            .for_each(|(start, _)| *start += 1);
    }
    Ok(())
}

fn contains_value(value: &Value, expected: &Value) -> bool {
    value == expected
        || match value {
            Value::Array(values) => values.iter().any(|value| contains_value(value, expected)),
            Value::Object(object) => object.values().any(|value| contains_value(value, expected)),
            _ => false,
        }
}
