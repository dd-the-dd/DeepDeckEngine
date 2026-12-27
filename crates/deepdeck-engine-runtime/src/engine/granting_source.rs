//! The permanent that granted the resolving ability (`grantingSource`).
//!
//! A quoted ability one permanent grants another (`Equipped creature has
//! "... Return Trusty Boomerang to its owner's hand."`) names its grantor by
//! the grantor's own name (CR 113.2c, 201.5). Each grant is tagged with its
//! grantor (`grantedByInstanceId`, `effective_rules.rs`); the reference
//! denotes that permanent only while it is the same object on the
//! battlefield (CR 400.7). A rule without a recorded grantor denotes
//! nothing: it is never read as the ability's own source.
use super::*;

/// The IR kind of the reference.
pub(super) const GRANTING_SOURCE: &str = "grantingSource";

impl GameEngine {
    /// The grantor of the resolving ability, while it is on the battlefield.
    pub(in crate::engine) fn granting_source_target(
        &self,
        stack_object: &StackObject,
    ) -> Option<TargetRef> {
        let grantor = stack_object
            .ability_rule
            .as_ref()
            .and_then(|rule| rule["grantedByInstanceId"].as_str())
            .or_else(|| {
                stack_object
                    .decisions
                    .get("grantedAbilityRule")
                    .and_then(|rule| rule["grantedByInstanceId"].as_str())
            })?;
        self.permanent_position(grantor)
            .map(|_| TargetRef::Permanent {
                instance_id: grantor.to_string(),
            })
    }
}
