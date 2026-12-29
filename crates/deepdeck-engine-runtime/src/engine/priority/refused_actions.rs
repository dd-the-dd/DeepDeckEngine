//! A priority action the Engine fails to carry out is refused alone.
//!
//! The game returns to the moment before the action (as the rules reverse an
//! illegal one), the failure is logged and recorded as `actionRefused`, and
//! the same player is asked again without that action. The turn goes on. A
//! failure of the player's own provider (a clock, a concession, a closed
//! session) is not the action's: it is returned unchanged.

use super::super::*;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Actions refused in one priority decision before its player passes.
pub(super) const MAX_REFUSED_ACTIONS: usize = 8;

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    let message = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("unknown panic");
    format!("Rust game session panicked: {message}")
}

impl GameEngine {
    /// Carries out `action`, or restores the game to just before it and
    /// returns `false`.
    pub(super) fn carry_out_priority_action(
        &mut self,
        action: &LegalAction,
        provider: &mut LoopProtocol<'_>,
    ) -> Result<bool, EngineError> {
        provider.clear_failure();
        let result = self.with_replacement_checkpoint(true, |engine| {
            catch_unwind(AssertUnwindSafe(|| {
                engine.apply_checked_priority_action(action, provider)?;
                #[cfg(test)]
                engine.injected_failure(action, provider)?;
                Ok(())
            }))
            .unwrap_or_else(|payload| Err(EngineError::new(panic_message(payload.as_ref()))))
        });
        let Err(error) = result else {
            return Ok(true);
        };
        if provider.has_failed() || provider.is_cancelled() {
            return Err(error);
        }
        eprintln!(
            "[engine-action-refused] turn={} step={:?} player={} action={:?} id={} reason={error}",
            self.state.turn_number, self.state.step, action.player_id, action.label, action.id,
        );
        // Neither the answers of the action nor a loop they were part of
        // happened.
        provider.end_reused_choices();
        provider.stop_replay(&self.state, "divergence", None);
        provider.restart_recording();
        self.record_event(
            "actionRefused",
            Some(action.player_id.clone()),
            action.card_instance_id.clone(),
            json!({
                "actionId": action.id,
                "label": action.label,
                "reason": error.message(),
            }),
        );
        Ok(false)
    }
}

/// How the actions a test names fail, once carried out.
#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(super) enum InjectedFailure {
    Error,
    Panic,
    /// Their player is asked a number first.
    Question,
}

#[cfg(test)]
thread_local! {
    /// Part of the label of the actions that fail, and how.
    pub(super) static FAILING_ACTION: std::cell::Cell<Option<(&'static str, InjectedFailure)>> =
        const { std::cell::Cell::new(None) };
}

#[cfg(test)]
impl GameEngine {
    fn injected_failure(
        &self,
        action: &LegalAction,
        provider: &mut LoopProtocol<'_>,
    ) -> Result<(), EngineError> {
        let Some((label, failure)) = FAILING_ACTION.get() else {
            return Ok(());
        };
        if !action.label.contains(label) {
            return Ok(());
        }
        match failure {
            InjectedFailure::Error => {}
            InjectedFailure::Panic => panic!("injected panic"),
            InjectedFailure::Question => {
                self.choose_number(
                    provider,
                    "injected-question".to_string(),
                    action.player_id.clone(),
                    "injectedQuestion".to_string(),
                    0,
                    1,
                    "Choose a number".to_string(),
                    None,
                )?;
            }
        }
        Err(EngineError::new("injected failure"))
    }
}

#[cfg(test)]
#[path = "refused_actions_tests.rs"]
mod tests;
