//! Stack objects: copies, prepared spells and resolution.

mod copies;
mod prepared;
mod resolution;

use super::*;

pub(in crate::engine) fn stack_object_is_spell(object: &StackObject) -> bool {
    object.ability_kind.is_none() && object.ability_rule.is_none()
}
