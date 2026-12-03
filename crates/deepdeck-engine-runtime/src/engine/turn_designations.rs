//! Designations that end with the turn they were given in.
//!
//! `setPermanentFlag { duration: untilEndOfCurrentTurn }` is the IR of a
//! designation whose lifetime is the current turn: a saddled Mount stays
//! saddled until the end of the turn or until it leaves the battlefield (CR
//! 702.171b). The flag is set like any other designation, so every reader
//! (`hasDesignation`, `sourceFlagSet`, the designation-gained observers)
//! sees it; the engine records its lifetime as a rule modifier that the
//! cleanup step reads to clear exactly the flags given this turn (CR 514.2).
//! A permanent that leaves the battlefield is a new object without the
//! flag (CR 400.7), so the record of an object that left clears nothing.
use super::*;

/// The rule modifier recording a flag given until end of turn.
const FLAG_UNTIL_END_OF_TURN: &str = "permanentFlagUntilEndOfTurn";

/// The durations `setPermanentFlag` accepts: none (the designation lasts
/// until the permanent leaves) or the current turn.
pub(super) fn permanent_flag_duration_supported(effect: &Value) -> bool {
    effect.get("duration").is_none_or(|duration| {
        value_kind(duration) == Some("untilEndOfCurrentTurn")
            && effect["value"].as_bool() == Some(true)
    })
}

/// Whether the flag effect lasts only until end of turn.
pub(super) fn permanent_flag_until_end_of_turn(effect: &Value) -> bool {
    value_kind(&effect["duration"]) == Some("untilEndOfCurrentTurn")
}

impl GameEngine {
    /// Records that `flag` of the permanent `instance_id` ends with this
    /// turn.
    pub(super) fn record_permanent_flag_until_end_of_turn(
        &mut self,
        instance_id: &str,
        flag: &str,
    ) {
        self.state.rule_modifiers.push(json!({
            "kind": FLAG_UNTIL_END_OF_TURN,
            "cardInstanceId": instance_id,
            "flag": flag,
            "expiresAfterTurn": self.state.turn_number,
        }));
    }

    /// CR 514.2: the cleanup step ends the designations given until end of
    /// this turn. The records themselves expire with the turn's other rule
    /// modifiers.
    pub(super) fn clear_permanent_flags_until_end_of_turn(&mut self) {
        let turn_number = u64::from(self.state.turn_number);
        let expiring = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some(FLAG_UNTIL_END_OF_TURN)
                    && modifier["expiresAfterTurn"].as_u64() == Some(turn_number)
            })
            .filter_map(|modifier| {
                Some((
                    modifier["cardInstanceId"].as_str()?.to_string(),
                    modifier["flag"].as_str()?.to_string(),
                ))
            })
            .collect::<Vec<_>>();
        for (instance_id, flag) in expiring {
            if let Some((player_index, card_index)) = self.permanent_position(&instance_id) {
                self.state.players[player_index].battlefield[card_index]
                    .flags
                    .remove(&flag);
            }
        }
    }
}
