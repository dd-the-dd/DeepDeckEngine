//! Stack objects: copies, prepared spells and resolution.

mod copies;
mod prepared;
mod resolution;

use super::*;

pub(in crate::engine) fn stack_object_is_spell(object: &StackObject) -> bool {
    object.ability_kind.is_none() && object.ability_rule.is_none()
}

/// CR 707.10: a spell with `This spell can't be copied.` is never copied; an
/// effect that would copy it creates nothing.
pub(in crate::engine) fn stack_object_cant_be_copied(object: &StackObject) -> bool {
    stack_object_is_spell(object) && spell_cant_be_copied(&object.card.definition)
}

#[cfg(test)]
#[path = "copy_prohibition_tests.rs"]
mod copy_prohibition_tests;
