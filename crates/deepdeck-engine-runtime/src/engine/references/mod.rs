//! Runtime references: targets, players, numbers and objects.

mod players;

use super::*;

#[derive(Clone, Debug)]
pub(in crate::engine) enum RuntimeBinding {
    Player(String),
    Target(TargetRef),
    Integer(i32),
    Objects(Vec<String>),
}
