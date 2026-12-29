//! `protection from PLAYER` (CR 702.16k): protection from every object that
//! player controls, whatever its characteristics. The quality reads the
//! controller of the source, which the characteristic matcher
//! (`card_facts/characteristics.rs`) does not know; every place protection
//! applies asks this reader with that controller (CR 702.16b-f).
//!
//! ```text
//! { kind: controlledByChosenPlayer, decisionId }   the printed reference
//! { kind: controlledByPlayer, playerId }           once the value is stored
//! ```
//!
//! An unbound reference protects from nothing: no player was chosen.
use super::*;

pub(super) const CHOSEN_PLAYER: &str = "controlledByChosenPlayer";
pub(super) const CONTROLLED_BY_PLAYER: &str = "controlledByPlayer";

pub(super) fn is_player_quality(quality: &Value) -> bool {
    matches!(
        value_kind(quality),
        Some(CHOSEN_PLAYER | CONTROLLED_BY_PLAYER)
    )
}

pub(super) fn player_quality_supported(quality: &Value) -> bool {
    match value_kind(quality) {
        Some(CHOSEN_PLAYER) => quality["decisionId"].is_string(),
        Some(CONTROLLED_BY_PLAYER) => quality["playerId"].is_string(),
        _ => false,
    }
}

fn names_player(qualities: &Value, player_id: &str) -> bool {
    qualities.as_array().is_some_and(|qualities| {
        qualities.iter().any(|quality| {
            value_kind(quality) == Some(CONTROLLED_BY_PLAYER)
                && quality["playerId"].as_str() == Some(player_id)
        })
    })
}

impl GameEngine {
    /// Whether `permanent` has protection from the player who controls the
    /// spell, ability, source of damage, blocker or attachment at hand.
    pub(super) fn permanent_is_protected_from_player(
        &self,
        permanent: &CardInstance,
        player_id: &str,
    ) -> bool {
        self.shared_battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some("grantProtection")
                    && names_player(&modifier["from"], player_id)
                    && Self::static_selector_matches(source, &modifier["objects"], permanent)
            })
    }
}
