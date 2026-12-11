//! Landwalk (CR 702.14): `[land subtype]walk` evasion keywords.
//!
//! The keyword vocabulary is the land family of the versioned CR 205.3
//! subtype snapshot shared with the Oracle compiler; no subtype is listed in
//! code. The blocking restriction itself lives in `Engine::can_block`.

use std::collections::BTreeMap;
use std::sync::OnceLock;

const SUBTYPE_SNAPSHOT_JSON: &str = include_str!(
    "../../../../data/oracle-vocabulary/noncreature-subtypes-cr-205.3-2026-11-06.json"
);

static LANDWALK_KEYWORDS: OnceLock<BTreeMap<String, String>> = OnceLock::new();

/// Lowercase keyword name (`swampwalk`) to its land subtype (`Swamp`).
pub(super) fn landwalk_keywords() -> &'static BTreeMap<String, String> {
    LANDWALK_KEYWORDS.get_or_init(|| {
        let snapshot: serde_json::Value = serde_json::from_str(SUBTYPE_SNAPSHOT_JSON)
            .expect("the versioned CR 205.3 subtype snapshot is valid JSON");
        snapshot["canonical"]
            .as_array()
            .expect("canonical subtypes")
            .iter()
            .filter(|entry| entry["family"] == "land")
            .filter_map(|entry| entry["irName"].as_str())
            .filter(|name| name.chars().all(|c| c.is_ascii_alphabetic()))
            .map(|name| {
                (
                    format!("{}walk", name.to_ascii_lowercase()),
                    name.to_owned(),
                )
            })
            .collect()
    })
}

/// Whether `kind` names a landwalk keyword (`desertwalk`, `swampwalk`, ...).
pub(super) fn is_landwalk_keyword(kind: &str) -> bool {
    landwalk_keywords().contains_key(kind)
}

/// CR 702.14c: landwalk over a typed land predicate (`nonbasic landwalk`,
/// `snow swampwalk`, `artifact landwalk`): `{"kind":"landwalk","lands":F}`.
/// The land filter is the shared permanent filter, evaluated on the
/// defending player's permanents.
pub(super) fn qualified_landwalk_supported(ability: &serde_json::Value) -> bool {
    ability["kind"].as_str() == Some("landwalk")
        && ability["lands"].is_object()
        && super::card_filter_supported(&ability["lands"])
}

impl super::GameEngine {
    /// The land filters of every qualified landwalk ability `attacker` has:
    /// printed, granted by a static ability, or granted by a resolved effect
    /// (each is a rule of its effective layer, CR 613.1f).
    pub(super) fn qualified_landwalk_filters(
        &self,
        attacker: &super::CardInstance,
    ) -> Vec<serde_json::Value> {
        self.effective_rules(attacker)
            .iter()
            .flat_map(|rule| match rule["kind"].as_str() {
                Some("keywordAbility") => vec![rule["ability"].clone()],
                Some("keywordAbilityGroup") => {
                    rule["abilities"].as_array().cloned().unwrap_or_default()
                }
                _ => Vec::new(),
            })
            .filter(qualified_landwalk_supported)
            .map(|ability| ability["lands"].clone())
            .collect()
    }

    /// Whether a qualified landwalk of `attacker` makes it unblockable:
    /// the defending player controls a land matching one of its filters
    /// (CR 702.14c).
    pub(super) fn qualified_landwalk_evasion(
        &self,
        attacker: &super::CardInstance,
        defending_player_index: Option<usize>,
    ) -> bool {
        let Some(player_index) = defending_player_index else {
            return false;
        };
        let filters = self.qualified_landwalk_filters(attacker);
        !filters.is_empty()
            && self.state.players[player_index]
                .battlefield
                .iter()
                .any(|permanent| {
                    filters
                        .iter()
                        .any(|filter| self.permanent_matches_effective_filter(permanent, filter))
                })
    }
}
