//! The effective keywords a view shows on each battlefield permanent.
//!
//! Every id of [`VIEW_KEYWORDS`] is answered by the rules' own reader,
//! [`GameEngine::permanent_has_effective_keyword`], so a printed keyword, a
//! granted one and a lost one read exactly as combat and targeting read them.
//! Ward and protection carry a parameter (a cost, a quality) and have extra
//! carriers (static grants, resolved protection); a view reports presence only.

use super::super::*;
use std::cell::OnceCell;

/// Keyword ids that stand for "protection" in the rules' reader.
const PROTECTION_KEYWORDS: [&str; 2] = ["protection", "protectionFromOpponents"];

impl GameEngine {
    /// The [`VIEW_KEYWORDS`] `permanent` has now, sorted. `statics` caches
    /// the battlefield static modifiers across every permanent of one view.
    pub(in crate::engine) fn permanent_view_keywords(
        &self,
        permanent: &CardInstance,
        statics: &OnceCell<Vec<(CardInstance, Value)>>,
    ) -> Vec<String> {
        // Losing all abilities clears every keyword ability at once; only
        // protection and ward from effects outside the permanent remain.
        let loses_all_abilities = self.permanent_loses_all_abilities(permanent);
        VIEW_KEYWORDS
            .iter()
            .filter(|keyword| match **keyword {
                "protection" => {
                    (!loses_all_abilities
                        && PROTECTION_KEYWORDS.iter().any(|id| {
                            self.permanent_has_effective_keyword_with(permanent, id, statics)
                        }))
                        || self.permanent_has_protection_from_effect(permanent, statics)
                }
                "ward" => {
                    (!loses_all_abilities
                        && self.permanent_has_effective_keyword_with(permanent, "ward", statics))
                        || self.permanent_has_ward_from_static_grant(permanent, statics)
                }
                keyword => {
                    !loses_all_abilities
                        && self.permanent_has_effective_keyword_with(permanent, keyword, statics)
                }
            })
            .map(|keyword| (*keyword).to_string())
            .collect()
    }

    /// Protection a resolved effect or a static grant gives, as read by
    /// `permanent_is_protected_from_source` (CR 702.16).
    fn permanent_has_protection_from_effect(
        &self,
        permanent: &CardInstance,
        statics: &OnceCell<Vec<(CardInstance, Value)>>,
    ) -> bool {
        self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("temporaryProtection")
                && modifier["cardInstanceId"].as_str() == Some(permanent.instance_id.as_str())
                && Self::modifier_incarnation_current(modifier, permanent)
                && modifier["expiresAfterTurn"]
                    .as_u64()
                    .is_none_or(|turn| turn >= u64::from(self.state.turn_number))
                && modifier["expiresAtTurnStart"]
                    .as_str()
                    .is_none_or(|player_id| {
                        self.state.players[self.state.active_player].id != player_id
                            || self.state.step != GameStep::Untap
                    })
        }) || statics
            .get_or_init(|| self.battlefield_static_modifiers())
            .iter()
            .any(|(source, modifier)| {
                matches!(
                    value_kind(modifier),
                    Some("grantProtection" | "grantProtectionChosenCardType")
                ) && Self::static_selector_matches(source, &modifier["objects"], permanent)
            })
    }

    /// Ward a static modifier grants, as read by `ward_costs_for_permanent`
    /// (CR 702.21).
    fn permanent_has_ward_from_static_grant(
        &self,
        permanent: &CardInstance,
        statics: &OnceCell<Vec<(CardInstance, Value)>>,
    ) -> bool {
        statics
            .get_or_init(|| self.battlefield_static_modifiers())
            .iter()
            .any(|(source, modifier)| match value_kind(modifier) {
                Some("grantWard") => {
                    Self::static_selector_matches(source, &modifier["objects"], permanent)
                }
                Some("grantWardToCounteredPermanents") => {
                    source.controller == permanent.controller && !permanent.counters.is_empty()
                }
                _ => false,
            })
    }
}
