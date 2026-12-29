//! `PLAYER can cast only N more SPELLS this turn` (CR 101.2, 601.2i): a cast
//! quota counted from the moment the effect that made it resolved.
//!
//! The static modifier `remainingCastLimit` differs from `castLimitPerTurn`
//! only by its origin: spells cast before the rule existed never count, so
//! the installed modifier keeps the position in the event history at which
//! it was made (`countedAfterEvent`). A modifier without that position is
//! not an installed rule and is unsupported as a printed static ability.
use super::*;

const REMAINING_CAST_LIMIT: &str = "remainingCastLimit";
const COUNTED_AFTER_EVENT: &str = "countedAfterEvent";

/// Validation of the uninstalled modifier an effect program carries.
pub(super) fn remaining_cast_limit_supported(modifier: &Value) -> Option<bool> {
    (value_kind(modifier) == Some(REMAINING_CAST_LIMIT)).then(|| {
        player_static_modifiers::static_player_population_supported(&modifier["players"])
            && (modifier["where"].is_null() || card_filter_supported(&modifier["where"]))
            && integer_value(&modifier["maximum"]).is_some_and(|maximum| maximum > 0)
            && modifier.get(COUNTED_AFTER_EVENT).is_none()
    })
}

impl GameEngine {
    /// Fixes the origin of a quota as the effect making it is applied. Every
    /// other modifier is returned unchanged.
    pub(super) fn anchor_remaining_cast_limit(&self, mut modifier: Value) -> Value {
        if value_kind(&modifier) == Some(REMAINING_CAST_LIMIT) {
            modifier[COUNTED_AFTER_EVENT] = json!(self.state.events.len());
        }
        modifier
    }

    /// Whether an installed quota forbids `player_id` from casting `card`:
    /// the spell is one the quota names and the player has already cast that
    /// many of them since the quota was made.
    pub(super) fn remaining_cast_limit_reached(
        &self,
        player_id: &str,
        card: &CardDefinition,
    ) -> bool {
        self.shared_battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some(REMAINING_CAST_LIMIT)
                    && self.static_population_includes(source, &modifier["players"], player_id)
                    && (modifier["where"].is_null()
                        || matches_card_filter(card, &modifier["where"]))
                    && modifier[COUNTED_AFTER_EVENT]
                        .as_u64()
                        .zip(integer_value(&modifier["maximum"]))
                        .is_some_and(|(origin, maximum)| {
                            self.state
                                .events
                                .iter()
                                .skip(usize::try_from(origin).unwrap_or(usize::MAX))
                                .filter(|event| {
                                    event.kind == "spellCast"
                                        && event.player_id.as_deref() == Some(player_id)
                                        && spell_cast_event_matches_filter(
                                            event,
                                            &modifier["where"],
                                        )
                                })
                                .count()
                                >= maximum.max(0) as usize
                        })
            })
    }
}
