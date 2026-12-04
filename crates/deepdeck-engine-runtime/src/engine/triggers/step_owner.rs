//! Whose step a `stepBegan` trigger observes (CR 503.1, 603.2): the step
//! event's player reference, evaluated for the player whose step began.
//!
//! One reader for every step owner the parser types: the source's player
//! (`your`), every player, the controller's opponents, every player but the
//! controller (`each other player's`), the controller of the permanent the
//! source is attached to, and a player filter over a member condition (`the
//! monarch's`, CR 724.1). A reference this reader does not know observes no
//! step; it is never widened to the controller's turn.

use super::super::*;

impl GameEngine {
    /// Whether the step that began in `active_player_id`'s turn is one the
    /// step event's `reference` names, for an observer `source` whose `you`
    /// is `source_player` (its owner outside the battlefield, CR 109.5).
    pub(in crate::engine) fn step_owner_matches(
        &self,
        reference: &Value,
        source: &CardInstance,
        source_player: &str,
        active_player_id: &str,
    ) -> bool {
        match value_kind(reference) {
            Some("eachPlayer") => true,
            // CR 102.2, 102.3: the observer's opponents and every player
            // but the observer's `you` are both read from the same `you`
            // (its owner outside the battlefield, CR 109.5), as the filtered
            // population below reads them.
            Some("opponentsOf" | "playersExcept") => source_player != active_player_id,
            Some("controllerOfAttachedPermanent") => source
                .attached_to
                .as_deref()
                .and_then(|attached_id| self.permanent_position(attached_id))
                .is_some_and(|(player_index, card_index)| {
                    self.state.players[player_index].battlefield[card_index].controller
                        == active_player_id
                }),
            Some("filterPlayers") => {
                self.step_owner_in_filtered_population(reference, source_player, active_player_id)
            }
            Some("abilityController") => source_player == active_player_id,
            Some("controllerOf")
                if matches!(
                    value_kind(&reference["object"]),
                    Some("self" | "abilitySource")
                ) =>
            {
                source_player == active_player_id
            }
            _ => false,
        }
    }

    /// `filterPlayers {players, where}`: the active player is a member of
    /// the base population and satisfies the member condition, read with
    /// the member as the reference player (the shared quantified-player
    /// binding). Any other restriction of the filter observes no step.
    fn step_owner_in_filtered_population(
        &self,
        reference: &Value,
        source_player: &str,
        active_player_id: &str,
    ) -> bool {
        let restricted_only_by_member_condition = reference.as_object().is_some_and(|fields| {
            fields
                .keys()
                .all(|key| matches!(key.as_str(), "kind" | "players" | "where"))
        });
        if !restricted_only_by_member_condition {
            return false;
        }
        let in_population = match value_kind(&reference["players"]) {
            Some("eachPlayer") => true,
            Some("opponentsOf" | "playersExcept") => source_player != active_player_id,
            _ => false,
        };
        let alive = self
            .player_index(active_player_id)
            .is_ok_and(|index| !self.state.players[index].has_lost);
        in_population
            && alive
            && reference.get("where").is_none_or(|condition| {
                self.condition_value_with_source(
                    &super::super::player_quantifier::bind_quantified_player(condition),
                    active_player_id,
                    &BTreeMap::new(),
                    None,
                )
            })
    }
}
