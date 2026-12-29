//! The combat phase (CR 506-511).

mod attackers;
mod banding;
mod blockers;
mod damage;

use super::*;

#[derive(Clone, Debug)]
pub(in crate::engine) struct AttackAssignment {
    pub(in crate::engine) defender: TargetRef,
    pub(in crate::engine) defending_player_id: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::engine) enum CombatDamageStep {
    All,
    FirstStrike,
    Normal,
}
