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
