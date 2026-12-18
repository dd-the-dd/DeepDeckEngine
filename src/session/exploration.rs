//! Exploration copies of a game session.
//!
//! The game of a session runs on its own thread and asks its decision
//! provider for every choice, so its call stack cannot be copied. A session
//! is instead a deterministic function of its creation request and of the
//! inputs its provider consumed: the engine and its built-in players are
//! seeded and keep no hash-ordered state. A copy replays that input log in a
//! new session until it reaches the decision the original is waiting for, and
//! the copy is accepted only if it reproduces the original's state exactly.
//! The original session is only read.
//!
//! A copy can impose chance: from the decision it was copied at, every hidden
//! random outcome becomes a `DecisionKind::Chance` decision answered by the
//! client, whatever player it concerns.

use super::{
    CreateGameSessionRequest, GameSessionError, GameSessionManager, GameSessionView, SessionChoice,
};
use crate::engine::GameState;
use serde::Deserialize;
use std::collections::BTreeSet;

/// One input consumed by a session's game, in consumption order.
#[derive(Clone)]
pub(super) enum ReplayEntry {
    Choice(SessionChoice),
    /// The hold-priority players changed while a decision was pending.
    HoldPriority(BTreeSet<String>),
}

/// The inputs a new session consumes before it publishes any decision.
pub(super) struct ReplayPlan {
    pub(super) log: Vec<ReplayEntry>,
    /// Chance is imposed from the first decision requested after this many
    /// replayed choices.
    pub(super) exploration_from: Option<usize>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForkGameSessionRequest {
    /// Impose hidden random outcomes in the copy (default). A copy of a copy
    /// that already imposes chance keeps imposing it.
    #[serde(default = "imposes_chance_by_default")]
    pub impose_chance: bool,
}

impl Default for ForkGameSessionRequest {
    fn default() -> Self {
        Self {
            impose_chance: true,
        }
    }
}

fn imposes_chance_by_default() -> bool {
    true
}

/// A replay can reproduce only inputs that are not timed and not produced
/// outside the engine.
fn ensure_replayable(request: &CreateGameSessionRequest) -> Result<(), GameSessionError> {
    if !request.ai_controller_by_player_id.is_empty() {
        return Err(GameSessionError::new(
            "a session with external AI controllers cannot be copied",
        ));
    }
    if request.human_decision_timeout_ms.is_some() || request.decision_clock.is_some() {
        return Err(GameSessionError::new(
            "a session with a decision clock cannot be copied",
        ));
    }
    Ok(())
}

impl GameSessionManager {
    /// Copies a session that awaits a decision into a new, independent
    /// session awaiting the same decision in the same state.
    pub fn fork(
        &self,
        session_id: &str,
        fork: ForkGameSessionRequest,
    ) -> Result<GameSessionView, GameSessionError> {
        let handle = self.handle(session_id)?;
        // No input reaches the original while its log is read.
        let _submit = handle.submit_guard.lock().expect("session submit lock");
        let original = handle.shared.snapshot();
        let decision = original.decision.as_ref().ok_or_else(|| {
            GameSessionError::new("only a session awaiting a decision can be copied")
        })?;
        ensure_replayable(&handle.request)?;
        let log = handle
            .replay_log
            .lock()
            .expect("session replay log lock")
            .clone();
        let replayed_choices = log
            .iter()
            .filter(|entry| matches!(entry, ReplayEntry::Choice(_)))
            .count();
        let exploration_from = handle
            .exploration_from
            .or(fork.impose_chance.then_some(replayed_choices));
        let mut request = handle.request.clone();
        request.record_analytics = false;
        let copy = self.create_session(
            request,
            Some(ReplayPlan {
                log,
                exploration_from,
            }),
        )?;
        let reproduced = copy.state == original.state
            && copy
                .decision
                .as_ref()
                .is_some_and(|copied| copied.id == decision.id);
        if !reproduced {
            let _ = self.remove(&copy.session_id);
            return Err(GameSessionError::new(
                "the copy did not reproduce the original game; it was discarded",
            ));
        }
        Ok(copy)
    }
}

/// A stable hash of everything in a game state that the rules can read: the
/// full state except the event log's order and its earlier turns. The events
/// of the current turn take part as an unordered multiset, so two lines that
/// reach the same position by different orders share a fingerprint.
pub fn state_fingerprint(state: &GameState) -> String {
    let mut value = serde_json::to_value(state).expect("game state serializes");
    if let Some(object) = value.as_object_mut() {
        object.remove("events");
        let mut turn_events = state
            .events
            .iter()
            .filter(|event| event.turn_number == state.turn_number)
            .map(|event| {
                (
                    event.kind.as_str(),
                    event.player_id.as_deref(),
                    event.card_instance_id.as_deref(),
                )
            })
            .collect::<Vec<_>>();
        turn_events.sort_unstable();
        object.insert(
            "turnEvents".to_string(),
            serde_json::to_value(turn_events).expect("turn events serialize"),
        );
    }
    let bytes = serde_json::to_vec(&value).expect("fingerprint input serializes");
    // FNV-1a: stable across processes and builds, unlike the std hasher.
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// The local (omniscient) session view with its state fingerprint.
pub fn session_view_with_fingerprint(view: &GameSessionView) -> serde_json::Value {
    let mut value = serde_json::to_value(view).expect("session view serializes");
    if let Some(object) = value.as_object_mut() {
        object.insert(
            "stateFingerprint".to_string(),
            serde_json::Value::String(state_fingerprint(&view.state)),
        );
    }
    value
}
