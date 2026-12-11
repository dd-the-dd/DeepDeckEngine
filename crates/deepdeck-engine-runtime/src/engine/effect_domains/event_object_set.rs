//! Object sets an action names without declaring them: the permanents a
//! batch event matched (`those creatures` after `Whenever one or more
//! creatures attack`, CR 603.2c) and the permanents an earlier instruction
//! of the program bound (`Each of them gets +X/+X`, CR 608.2c).
//!
//! Both are read when the action happens: a member that left the
//! battlefield or phased out is no longer that permanent (CR 400.7, 702.26b)
//! and the action skips it; it never falls back to another object.
use super::super::*;

use crate::engine::references::EVENT_OBJECT_SET_DECISION;

/// `those creatures` of a batch trigger: the decision its event wrote.
pub(in crate::engine) fn event_object_set_reference(reference: &Value) -> bool {
    reference
        .as_object()
        .is_some_and(|fields| fields.len() == 2)
        && value_kind(reference) == Some("decisionResult")
        && reference["decisionId"].as_str() == Some(EVENT_OBJECT_SET_DECISION)
}

/// Objects an earlier instruction of the same program bound by name.
pub(in crate::engine) fn bound_object_set_reference(reference: &Value) -> bool {
    reference
        .as_object()
        .is_some_and(|fields| fields.len() == 2)
        && value_kind(reference) == Some("boundObjects")
        && reference["binding"].is_string()
}

/// An unordered permanent set an action reads without targeting it.
pub(in crate::engine) fn named_permanent_set_reference(reference: &Value) -> bool {
    event_object_set_reference(reference) || bound_object_set_reference(reference)
}

impl GameEngine {
    /// The members of a named permanent set that are still permanents on
    /// the battlefield, in the order the set recorded them. A set whose
    /// producer recorded nothing is refused, never read as empty.
    pub(in crate::engine) fn live_named_permanent_set(
        &self,
        reference: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<Vec<String>, EngineError> {
        if !named_permanent_set_reference(reference) {
            return Err(EngineError::new(
                "unsupported named permanent set reference",
            ));
        }
        let members = if event_object_set_reference(reference) {
            stack_object
                .decisions
                .get(EVENT_OBJECT_SET_DECISION)
                .or_else(|| decisions.get(EVENT_OBJECT_SET_DECISION))
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    EngineError::new("the triggering event recorded no matched object set")
                })?
                .iter()
                .map(|member| {
                    member.as_str().map(ToOwned::to_owned).ok_or_else(|| {
                        EngineError::new("the triggering event's object set holds a non-object")
                    })
                })
                .collect::<Result<Vec<_>, _>>()?
        } else {
            self.resolve_runtime_object_ids_checked(reference, stack_object, bindings, decisions)?
        };
        Ok(members
            .into_iter()
            .filter(|instance_id| {
                self.permanent_position(instance_id)
                    .is_some_and(|(player, index)| {
                        !self.state.players[player].battlefield[index]
                            .flags
                            .get("phasedOut")
                            .copied()
                            .unwrap_or(false)
                    })
            })
            .collect())
    }
}

/// The simultaneous event (`event_batch`) whose members a pending batch
/// trigger recorded: a later member of the same event joins that trigger
/// instead of triggering again (CR 603.2c).
pub(in crate::engine) const EVENT_OBJECT_SET_BATCH: &str = "triggeringPermanentBatch";

/// The last known characteristics of each recorded member, by object id,
/// for members that left the battlefield with the event (`Whenever one or
/// more creatures die, ... the total power of those creatures`, CR
/// 603.10a, 608.2h).
pub(in crate::engine) const EVENT_OBJECT_SET_LAST_KNOWN: &str = "triggeringPermanentsLastKnown";

impl GameEngine {
    /// The numeric characteristics of a permanent as it last existed on the
    /// battlefield, captured before it leaves (CR 608.2h).
    pub(in crate::engine) fn event_member_last_known(&self, permanent: &CardInstance) -> Value {
        json!({
            "power": self.current_power(permanent),
            "toughness": self.current_toughness(permanent),
            "manaValue": mana_value(&permanent.definition),
        })
    }

    /// Records the first member of a batch trigger's object set in the
    /// decisions it is published with, keyed to the open simultaneous event.
    /// Outside any event the member is its own event and its set.
    pub(in crate::engine) fn record_event_object_set_member(
        &self,
        decisions: &mut BTreeMap<String, Value>,
        member: &str,
        last_known: Option<Value>,
    ) {
        decisions.insert(EVENT_OBJECT_SET_DECISION.to_string(), json!([member]));
        if let Some(batch) = self.event_batches.current_batch() {
            decisions.insert(EVENT_OBJECT_SET_BATCH.to_string(), Value::from(batch));
        }
        if let Some(last_known) = last_known {
            let mut recorded = serde_json::Map::new();
            recorded.insert(member.to_string(), last_known);
            decisions.insert(
                EVENT_OBJECT_SET_LAST_KNOWN.to_string(),
                Value::Object(recorded),
            );
        }
    }

    /// Adds `member` to every pending trigger of `source_id` and `rule`
    /// published for the open simultaneous event (each copy a multiplier
    /// published observes the same event, CR 603.2d). True when one was
    /// found; a member outside any event never joins another trigger.
    pub(in crate::engine) fn join_event_object_set_member(
        &mut self,
        source_id: &str,
        rule: &Value,
        member: &str,
        last_known: Option<&Value>,
    ) -> bool {
        let Some(batch) = self.event_batches.current_batch() else {
            return false;
        };
        let mut joined = false;
        for pending in self.state.stack.iter_mut().filter(|object| {
            object.card.instance_id == source_id
                && object.ability_rule.as_ref() == Some(rule)
                && object
                    .decisions
                    .get(EVENT_OBJECT_SET_BATCH)
                    .and_then(Value::as_u64)
                    == Some(batch)
        }) {
            append_event_object_set_member(&mut pending.decisions, member, last_known);
            joined = true;
        }
        joined
    }

    /// The recorded last known characteristics of one member of the
    /// triggering batch, when the member is no longer that permanent on the
    /// battlefield (CR 400.7, 608.2h). A member still on the battlefield is
    /// read with its current characteristics instead.
    pub(in crate::engine) fn event_member_recorded_last_known<'a>(
        &self,
        stack_object: &'a StackObject,
        member: &str,
    ) -> Option<&'a Value> {
        if self.permanent_position(member).is_some() {
            return None;
        }
        stack_object
            .decisions
            .get(EVENT_OBJECT_SET_LAST_KNOWN)?
            .get(member)
    }
}

/// Appends one member (and its last known characteristics) to a recorded
/// object set, once; the set keeps event order.
pub(in crate::engine) fn append_event_object_set_member(
    decisions: &mut BTreeMap<String, Value>,
    member: &str,
    last_known: Option<&Value>,
) {
    let members = decisions
        .entry(EVENT_OBJECT_SET_DECISION.to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    if let Some(members) = members.as_array_mut()
        && !members
            .iter()
            .any(|recorded| recorded.as_str() == Some(member))
    {
        members.push(Value::String(member.to_string()));
    }
    if let Some(last_known) = last_known {
        let recorded = decisions
            .entry(EVENT_OBJECT_SET_LAST_KNOWN.to_string())
            .or_insert_with(|| json!({}));
        if let Some(recorded) = recorded.as_object_mut() {
            recorded.insert(member.to_string(), last_known.clone());
        }
    }
}
