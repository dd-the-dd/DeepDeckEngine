//! Non-target collections compared with the ability source (`Creatures you
//! control with power less than Lena's power gain indestructible`).
//!
//! The comparison threshold is a characteristic of the source read when the
//! instruction happens (CR 608.2h: its last known value once it left the
//! battlefield, as when it was sacrificed to pay the cost). The value is
//! bound into the collection's filter before the action's own domain runs,
//! so every domain keeps comparing a candidate property with an integer;
//! the same binder serves the target candidates (`source_bound_operands`).
use super::super::*;

use crate::engine::source_bound_operands::{
    bind_candidates, contains_source_operand, with_placeholder_bindings,
};

/// The operand fields an action names its affected collection with.
const COLLECTION_FIELDS: [&str; 5] = ["object", "objects", "recipient", "permanent", "permanents"];

fn source_bound_fields(effect: &Value) -> impl Iterator<Item = &'static str> + '_ {
    COLLECTION_FIELDS.into_iter().filter(move |field| {
        effect.get(*field).is_some_and(|collection| {
            value_kind(collection) == Some("eachPermanent")
                && collection.get("where").is_some_and(contains_source_operand)
        })
    })
}

/// Whether one of the action's collections compares with the source.
pub(super) fn has_source_bound_collection(effect: &Value) -> bool {
    source_bound_fields(effect).next().is_some()
}

/// The action as its support check sees it: each source operand is a
/// well-formed integer once bound.
pub(super) fn with_placeholder_collections(effect: &Value) -> Value {
    let mut bound = effect.clone();
    for field in source_bound_fields(effect).collect::<Vec<_>>() {
        bound[field] = with_placeholder_bindings(&effect[field]);
    }
    bound
}

impl GameEngine {
    /// The action with each source-bound comparison of its collections
    /// replaced by the source's value now. A value that cannot be read is
    /// refused, never compared as zero.
    pub(super) fn bind_source_bound_collections(
        &self,
        effect: &Value,
        stack_object: &StackObject,
    ) -> Result<Value, EngineError> {
        let mut bound = effect.clone();
        for field in source_bound_fields(effect).collect::<Vec<_>>() {
            bind_candidates(&mut bound[field], &mut |expression| {
                self.source_operand_value(expression, &stack_object.card)
            })
            .ok_or_else(|| {
                EngineError::new("a collection compares with a source value that has no value")
            })?;
        }
        Ok(bound)
    }
}
