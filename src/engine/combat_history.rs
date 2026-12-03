//! The attack and block declarations of one object during the current
//! combat (`attacked or blocked this combat`, CR 506.1, 508.1a, 509.1a),
//! read from the event log for the same incarnation of the object.
//!
//! `this combat` is the latest combat phase of this turn: the declarations
//! recorded since its `combatPhaseStarted` event. With no combat phase this
//! turn, the object attacked or blocked in no combat.

use serde_json::Value;

use super::{CardInstance, GameEngine};

/// The object facts of the combat period.
pub(super) fn is_combat_history_kind(kind: &str) -> bool {
    matches!(kind, "attackedThisCombat" | "blockedThisCombat")
}

impl GameEngine {
    /// Whether this incarnation of `permanent` was declared as an attacker
    /// (`attackedThisCombat`) or a blocker (`blockedThisCombat`) since the
    /// latest combat phase of this turn began. `None` for any other kind.
    pub(super) fn permanent_history_this_combat(
        &self,
        permanent: &CardInstance,
        kind: &str,
    ) -> Option<bool> {
        let declarations: &[&str] = match kind {
            "attackedThisCombat" => &["attackerDeclared", "declaredAttacker"],
            "blockedThisCombat" => &["blockerDeclared"],
            _ => return None,
        };
        let turn = self.state.turn_number;
        let Some(start) = self
            .state
            .events
            .iter()
            .rposition(|event| event.turn_number == turn && event.kind == "combatPhaseStarted")
        else {
            return Some(false);
        };
        let current = self.object_identity_value(&permanent.instance_id);
        let same_object = |detail: &Value| {
            detail
                .get("objectIdentity")
                .is_none_or(|identity| identity.is_null() || *identity == current)
        };
        Some(self.state.events[start..].iter().any(|event| {
            event.turn_number == turn
                && declarations.contains(&event.kind.as_str())
                && event.card_instance_id.as_deref() == Some(permanent.instance_id.as_str())
                && same_object(&event.detail)
        }))
    }
}
