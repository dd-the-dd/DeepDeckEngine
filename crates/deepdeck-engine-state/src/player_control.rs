//! Controlling another player (CR 724). A `playerControl` record of
//! `GameState::rule_modifiers` says which player (`controllerId`) makes the
//! decisions of another (`playerId`) and since when (`createdAt`); the engine
//! adds it when the control begins to apply and removes it when it ends.
//! Only decisions change hands: every object, cost and priority stays the
//! controlled player's (CR 724.3, 724.5a).

use crate::{EngineDecisionRequest, GameState};
use serde_json::Value;
use std::borrow::Cow;

/// The `rule_modifiers` kind of a control record.
pub const PLAYER_CONTROL: &str = "playerControl";

impl GameState {
    /// The player whose control of `player_id` works now: the most recently
    /// created effect (CR 724.1a) whose controller is still in the game (CR
    /// 800.4b). A control waiting for its turn or phase (`pending`) does not
    /// apply yet.
    fn player_controller(&self, player_id: &str) -> Option<&str> {
        self.rule_modifiers
            .iter()
            .filter(|record| {
                record["kind"].as_str() == Some(PLAYER_CONTROL)
                    && record["playerId"].as_str() == Some(player_id)
                    && record["pending"].as_bool() != Some(true)
            })
            .filter(|record| {
                self.players
                    .iter()
                    .any(|player| record["controllerId"] == player.id && !player.has_lost)
            })
            .max_by_key(|record| record["createdAt"].as_u64().unwrap_or(0))
            .and_then(|record| record["controllerId"].as_str())
    }

    /// The player who makes the decisions of `player_id` (CR 724.5): the
    /// player who controls them, or whoever controls that one in turn, else
    /// `player_id` itself. Two players controlling each other each decide for
    /// the other.
    pub fn deciding_player_id<'a>(&'a self, player_id: &'a str) -> &'a str {
        let Some(first) = self.player_controller(player_id) else {
            return player_id;
        };
        let mut decider = first;
        let mut seen = vec![player_id];
        while !seen.contains(&decider) {
            seen.push(decider);
            match self.player_controller(decider) {
                Some(next) => decider = next,
                None => return decider,
            }
        }
        first
    }

    /// `request` naming the player who answers it now.
    pub fn addressed_request<'a>(
        &self,
        request: &'a EngineDecisionRequest,
    ) -> Cow<'a, EngineDecisionRequest> {
        let decider = self.deciding_player_id(&request.player_id);
        if decider == request.player_id {
            return Cow::Borrowed(request);
        }
        let mut addressed = request.clone();
        addressed.decided_by_player_id = Some(decider.to_string());
        Cow::Owned(addressed)
    }

    /// The players whose information `viewer` sees: their own, and that of
    /// every player they control (CR 724.4). Cards outside the game stay
    /// visible to their owner alone.
    pub fn players_seen_by<'a>(&'a self, viewer: &'a str) -> Vec<&'a str> {
        let mut seen = vec![viewer];
        seen.extend(
            self.players
                .iter()
                .map(|player| player.id.as_str())
                .filter(|player| *player != viewer && self.deciding_player_id(player) == viewer),
        );
        seen
    }
}

/// A record that `controller` controls `player` (see the module notes).
pub fn player_control_record(
    controller: &str,
    player: &str,
    window: &str,
    pending: bool,
    created_at: u64,
) -> Value {
    serde_json::json!({
        "kind": PLAYER_CONTROL,
        "controllerId": controller,
        "playerId": player,
        "window": window,
        "pending": pending,
        "createdAt": created_at,
    })
}
