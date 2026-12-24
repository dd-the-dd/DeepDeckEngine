//! Who a session is waiting for right now.
//!
//! A spectator frame is recorded once its decision is answered, so the newest
//! frame never tells whether the game waits for a player or for the Engine.
//! `activity`, beside the frames, does.

use serde_json::{Value, json};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy)]
enum Phase {
    /// The Engine resolves, lists legal actions or publishes a state.
    Computing,
    /// A player, person or agent, has a decision to answer.
    AwaitingDecision,
    /// The session is over.
    Finished,
}

pub(super) struct SessionActivity {
    phase: Phase,
    player_id: Option<String>,
    started: Instant,
    started_at_unix_ms: u64,
}

impl SessionActivity {
    fn new(phase: Phase, player_id: Option<String>) -> Self {
        Self {
            phase,
            player_id,
            started: Instant::now(),
            started_at_unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| {
                    since.as_millis().min(u128::from(u64::MAX)) as u64
                }),
        }
    }

    pub(super) fn computing() -> Self {
        Self::new(Phase::Computing, None)
    }

    pub(super) fn awaiting(player_id: &str) -> Self {
        Self::new(Phase::AwaitingDecision, Some(player_id.to_string()))
    }

    pub(super) fn finished() -> Self {
        Self::new(Phase::Finished, None)
    }

    /// `elapsedMs` is measured here, so a client's clock does not matter;
    /// `startedAtUnixMs` tells one phase from the next.
    pub(super) fn view(&self) -> Value {
        let mut view = json!({
            "phase": match self.phase {
                Phase::Computing => "computing",
                Phase::AwaitingDecision => "awaitingDecision",
                Phase::Finished => "finished",
            },
            "startedAtUnixMs": self.started_at_unix_ms,
            "elapsedMs": self.started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64,
        });
        if let Some(player_id) = &self.player_id {
            view["playerId"] = json!(player_id);
        }
        view
    }
}
