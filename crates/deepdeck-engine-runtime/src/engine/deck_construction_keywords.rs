//! Partner abilities (CR 702.124a) modify Commander deck construction and
//! function before the game begins. During the game they have no behavior:
//! the engine accepts the typed keyword as a characteristic of the object
//! and attaches no trigger, permission, cost or modifier to it.
use super::*;

/// `partner`, `partner—[text]`, `choose a Background`, `Doctor's
/// companion`, `Spell commander` and a card's own commander eligibility and
/// copy limit, each explicitly scoped to deck construction by the compiler.
pub(super) fn deck_construction_keyword_supported(ability: &Value) -> bool {
    ability["rulesScope"].as_str() == Some("deckConstruction")
        && match value_kind(ability) {
            // `partner with NAME` (CR 702.124j) names its pair; a variant
            // and a named pair are different abilities, never both.
            Some("partner") => {
                let named = |field: &str| {
                    ability.get(field).is_none_or(|name| {
                        name.as_str().is_some_and(|name| !name.trim().is_empty())
                    })
                };
                named("variant")
                    && named("with")
                    && !(ability.get("variant").is_some() && ability.get("with").is_some())
            }
            Some("chooseABackground" | "doctorsCompanion" | "spellCommander") => {
                ability.get("variant").is_none()
            }
            // CR 903.3d: the card can be a commander.
            Some("commanderEligibility") => ability.get("variant").is_none(),
            // CR 100.2a: any number (`null`) or at most N copies of the card.
            Some("deckCopyLimit") => {
                ability["maximum"].is_null()
                    || ability["maximum"]
                        .as_i64()
                        .is_some_and(|maximum| maximum > 0)
            }
            _ => false,
        }
}

#[cfg(test)]
#[path = "deck_construction_keywords_tests.rs"]
mod tests;
