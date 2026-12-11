//! Runtime references: targets, players, numbers and objects.

mod numeric;
mod objects;
mod players;

pub(in crate::engine) use objects::{EVENT_OBJECT_LAST_KNOWN_NAME, EVENT_OBJECT_SET_DECISION};

use super::*;

#[derive(Clone, Debug)]
pub(in crate::engine) enum RuntimeBinding {
    Player(String),
    Target(TargetRef),
    Integer(i32),
    Objects(Vec<String>),
}
