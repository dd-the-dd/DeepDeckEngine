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

/// Records, before each producing action, the collection it acts on when a
/// later primitive reads the producer's set. `action_starts` holds the
/// top-level start of every action (and one past the last); positions after
/// an inserted record are shifted so later passes keep their ranges. A read
/// whose producer lowered no single collection is refused explicitly.
pub(super) fn record_affected_collections_when_read(
    cursor: &mut OracleTokenCursor<'_>,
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
