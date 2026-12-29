//! `If you cast it any time a sorcery couldn't have been cast, the controller
//! of the permanent it becomes sacrifices it at the beginning of the next
//! cleanup step.` (CR 603.7, 514.3a).
//!
//! A spell records whether a sorcery could have been cast as it was cast
//! (CR 307.1: its caster's main phase, an empty stack, no spell or ability
//! resolving), whatever let it be cast then. When it becomes a permanent, a
//! card whose own flash permission carries `offTimingSacrifice` leaves a
//! delayed trigger for the next cleanup step. That step triggering gives the
//! players priority in it, and another cleanup step follows.
use super::*;

/// The cast-history flag of a spell cast when a sorcery couldn't have been.
pub(super) const CAST_OFF_SORCERY_TIMING_FLAG: &str = "wasCastOffSorceryTiming";

/// The step the `offTimingSacrifice` of a flash permission waits for.
const CLEANUP_STEP: &str = "cleanup";

pub(super) fn off_timing_sacrifice_supported(modifier: &Value) -> bool {
    modifier
        .get("offTimingSacrifice")
        .is_none_or(|step| step.as_str() == Some(CLEANUP_STEP))
}

impl GameEngine {
    /// CR 307.1, 117.1a: whether `player_id` could cast a sorcery now, by
    /// timing alone. An effect that is resolving (an open event batch) gives
    /// no player priority.
    pub(super) fn sorcery_could_be_cast(&self, player_id: &str) -> bool {
        self.casting_during_own_main_phase(player_id)
            && self.state.stack.is_empty()
            && self.event_batches.current_batch().is_none()
    }

    /// Installs the delayed sacrifice of a permanent whose spell was cast
    /// when a sorcery couldn't have been.
    pub(super) fn install_off_timing_sacrifice(&mut self, permanent: &CardInstance) {
        let sacrificed = permanent
            .flags
            .get(CAST_OFF_SORCERY_TIMING_FLAG)
            .copied()
            .unwrap_or(false)
            && permanent
                .definition
                .printed_rules()
                .iter()
                .filter(|rule| value_kind(rule) == Some("staticAbility"))
                .flat_map(|rule| rule["modifiers"].as_array().into_iter().flatten())
                .any(|modifier| {
                    value_kind(modifier) == Some("castAsThoughFlash")
                        && modifier["offTimingSacrifice"].as_str() == Some(CLEANUP_STEP)
                });
        if !sacrificed {
            return;
        }
        // The permanent the spell became, as the object it is now (CR 400.7),
        // sacrificed by whoever controls it in that cleanup step.
        let mut tracked = BTreeMap::from([(
            "triggeringPermanentId".to_string(),
            Value::String(permanent.instance_id.clone()),
        )]);
        self.capture_event_object(&mut tracked);
        let object = json!({ "kind": "triggeringPermanent" });
        let modifier = json!({
            "kind": "delayedStepTrigger",
            "step": CLEANUP_STEP,
            "controllerId": permanent.controller,
            "effects": [{
                "kind": "sacrificePermanent",
                "permanent": object,
                "player": { "kind": "controllerOf", "object": object },
            }],
            "sourceCard": permanent,
            "trackedObjectId": permanent.instance_id,
            "capturedBindings": tracked,
        });
        self.state.rule_modifiers.push(modifier.clone());
        self.record_event(
            "delayedTriggerInstalled",
            Some(permanent.controller.clone()),
            Some(permanent.instance_id.clone()),
            modifier,
        );
    }

    /// CR 514.3a: the cleanup step, then, when abilities triggered at its
    /// beginning, a priority window in it and another cleanup step.
    pub(super) fn run_cleanup_steps(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        self.cleanup(provider)?;
        while self.fire_delayed_step_triggers(CLEANUP_STEP) > 0 {
            self.check_quantity_failure()?;
            self.run_priority_window(provider)?;
            if self.state.outcome.is_some() {
                return Ok(());
            }
            if std::mem::take(&mut self.force_end_turn) {
                // The turn is already ending (CR 723.1): what is left on the
                // stack is exiled and the next cleanup step ends the turn.
                self.turn_ended_by_effect = false;
                self.exile_stack_for_turn_end("stackObjectExiledByTurnEnd", "endTurnEffect")?;
            }
            self.cleanup(provider)?;
        }
        Ok(())
    }
}
