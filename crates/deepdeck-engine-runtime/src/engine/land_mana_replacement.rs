//! The replacement of what a land produces when it is tapped for mana
//! (CR 106.8, 614.1a), from a permanent's static ability or a created
//! continuous effect (CR 611.2a). Both reach the one static modifier site
//! collector.
//!
//! ```text
//! { kind: replaceLandManaType, tapper: "anyPlayer" | controllerOf(self),
//!   objects: STATIC_SELECTOR, mana: { kind: "type", symbol } | { kind: "chosenColor" },
//!   quantity: "unchanged" | "one", minimumAmount?: N }
//! ```
//!
//! `minimumAmount` (`tapped for two or more mana`) applies the replacement
//! only to a production of at least that many mana.
//!
//! A land is "tapped for mana" when the mana ability producing the mana has
//! the tap symbol in its cost; an intrinsic land ability always does.
//! `unchanged` keeps the amount and makes each mana the named type; `one`
//! produces exactly one mana. `chosenColor` offers each color as a separate
//! production choice to the player activating the ability.

use super::*;

pub(super) const REPLACE_LAND_MANA_TYPE: &str = "replaceLandManaType";

const COLOR_SYMBOLS: [&str; 5] = ["W", "U", "B", "R", "G"];

fn tapper_is_controller(tapper: &Value) -> bool {
    value_kind(tapper) == Some("controllerOf") && value_kind(&tapper["object"]) == Some("self")
}

/// Validation of the modifier; `None` for any other kind.
pub(super) fn modifier_supported(modifier: &Value) -> Option<bool> {
    (value_kind(modifier) == Some(REPLACE_LAND_MANA_TYPE)).then(|| {
        (modifier["tapper"].as_str() == Some("anyPlayer")
            || tapper_is_controller(&modifier["tapper"]))
            && static_object_selector_supported(&modifier["objects"])
            && match value_kind(&modifier["mana"]) {
                Some("type") => modifier["mana"]["symbol"]
                    .as_str()
                    .is_some_and(|symbol| symbol == "C" || COLOR_SYMBOLS.contains(&symbol)),
                Some("chosenColor") => true,
                _ => false,
            }
            && matches!(modifier["quantity"].as_str(), Some("unchanged" | "one"))
            && modifier
                .get("minimumAmount")
                .is_none_or(|minimum| minimum.as_u64().is_some_and(|minimum| minimum >= 2))
    })
}

/// The production of one choice after the replacement.
fn replaced_symbols(modifier: &Value, produced: usize) -> Vec<Vec<String>> {
    let count = if modifier["quantity"].as_str() == Some("one") {
        1
    } else {
        produced
    };
    let symbols: Vec<&str> = match value_kind(&modifier["mana"]) {
        Some("type") => modifier["mana"]["symbol"].as_str().into_iter().collect(),
        _ => COLOR_SYMBOLS.to_vec(),
    };
    symbols
        .into_iter()
        .map(|symbol| vec![symbol.to_string(); count])
        .collect()
}

impl GameEngine {
    /// Applies every active land mana replacement to the choices of a
    /// permanent's mana abilities, in the order of the modifier sites.
    pub(super) fn apply_land_mana_replacements(
        &self,
        permanent: &CardInstance,
        ability_controller: &str,
        choices: Vec<ManaChoice>,
    ) -> Vec<ManaChoice> {
        if !is_land(&permanent.definition) {
            return choices;
        }
        let replacements = self
            .battlefield_static_modifiers()
            .into_iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some(REPLACE_LAND_MANA_TYPE)
                    && (modifier["tapper"].as_str() == Some("anyPlayer")
                        || (tapper_is_controller(&modifier["tapper"])
                            && source.controller == ability_controller))
                    && Self::static_selector_matches(source, &modifier["objects"], permanent)
            })
            .map(|(_, modifier)| modifier)
            .collect::<Vec<_>>();
        replacements.iter().fold(choices, |choices, modifier| {
            choices
                .into_iter()
                .flat_map(|choice| {
                    let taps_permanent = choice.program(permanent).is_none_or(|rule| {
                        rule["costs"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .any(|cost| value_kind(cost) == Some("tap"))
                    });
                    // `tapped for N or more mana`: a smaller production is
                    // not replaced.
                    let below_minimum = modifier["minimumAmount"]
                        .as_u64()
                        .is_some_and(|minimum| (choice.symbols.len() as u64) < minimum);
                    if !taps_permanent || choice.symbols.is_empty() || below_minimum {
                        return vec![choice];
                    }
                    replaced_symbols(modifier, choice.symbols.len())
                        .into_iter()
                        .map(|symbols| {
                            let mut replaced = choice.clone();
                            replaced.symbols = symbols;
                            replaced
                        })
                        .collect()
                })
                .collect()
        })
    }
}
