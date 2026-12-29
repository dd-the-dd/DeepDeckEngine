//! A card's own characteristics outside the battlefield.
//!
//! `As long as Grist isn't on the battlefield, it's a 1/1 Insect creature in
//! addition to its other types.` (CR 604.3, 113.6b): a characteristic-
//! defining ability of the card itself that functions in every zone except
//! the battlefield. While the card is in a library, a hand, a graveyard,
//! exile or on the stack its definition carries the added card types,
//! subtypes, power and toughness; on the battlefield the printed definition
//! applies. The rule changes only its own card: it is no effect on other
//! objects, and it states no colour (CR 105.2).
//!
//! IR: `{"kind": "characteristicsOutsideBattlefield", "source": {"kind":
//! "self"}, "cardTypes": [..], "subtypes": [..], "power": N, "toughness":
//! N}`. `cardTypes` and `subtypes` are added to the printed ones; `power`
//! and `toughness` are optional and replace the printed values.
use super::*;

pub(super) const CHARACTERISTICS_OUTSIDE_BATTLEFIELD: &str = "characteristicsOutsideBattlefield";

/// Whether a compiled rule is this characteristic-defining ability.
pub(super) fn off_battlefield_rule_supported(rule: &Value) -> bool {
    let names = |field: &str| {
        rule[field].as_array().is_some_and(|names| {
            names
                .iter()
                .all(|name| name.as_str().is_some_and(|name| !name.trim().is_empty()))
        })
    };
    let stat = |field: &str| rule.get(field).is_none_or(|value| value.as_i64().is_some());
    value_kind(rule) == Some(CHARACTERISTICS_OUTSIDE_BATTLEFIELD)
        && value_kind(&rule["source"]) == Some("self")
        && names("cardTypes")
        && names("subtypes")
        && (rule["cardTypes"]
            .as_array()
            .is_some_and(|types| !types.is_empty())
            || rule["subtypes"]
                .as_array()
                .is_some_and(|types| !types.is_empty()))
        && stat("power")
        && stat("toughness")
}

fn printed(card: &CardInstance) -> &CardDefinition {
    card.printed_definition.as_ref().unwrap_or(&card.definition)
}

fn off_battlefield_rule(definition: &CardDefinition) -> Option<&Value> {
    definition
        .rules
        .iter()
        .find(|rule| off_battlefield_rule_supported(rule))
}

/// The definition the card has outside the battlefield, or `None` when its
/// printed definition has no such ability.
fn off_battlefield_definition(printed: &CardDefinition) -> Option<CardDefinition> {
    let rule = off_battlefield_rule(printed)?;
    let mut definition = printed.clone();
    let (types, subtypes) = match printed.type_line.split_once('\u{2014}') {
        Some((types, subtypes)) => (types.trim().to_string(), subtypes.trim().to_string()),
        None => (printed.type_line.trim().to_string(), String::new()),
    };
    let added = |current: &str, field: &str| {
        let mut words = current
            .split_whitespace()
            .map(ToOwned::to_owned)
            .collect::<Vec<_>>();
        for name in rule[field].as_array().into_iter().flatten() {
            let name = name.as_str().unwrap_or_default();
            if !words.iter().any(|word| word.eq_ignore_ascii_case(name)) {
                words.push(name.to_string());
            }
        }
        words.join(" ")
    };
    let types = added(&types, "cardTypes");
    let subtypes = added(&subtypes, "subtypes");
    definition.type_line = if subtypes.is_empty() {
        types
    } else {
        format!("{types} \u{2014} {subtypes}")
    };
    if let Some(power) = rule["power"].as_i64() {
        definition.power = Some(power.to_string());
    }
    if let Some(toughness) = rule["toughness"].as_i64() {
        definition.toughness = Some(toughness.to_string());
    }
    Some(definition)
}

/// Gives a card outside the battlefield the characteristics its own
/// ability defines there; a card without that ability is unchanged.
pub(in crate::engine) fn apply_off_battlefield_characteristics(card: &mut CardInstance) {
    if let Some(definition) = off_battlefield_definition(printed(card)) {
        card.definition = definition.into();
    }
}

/// As the card enters the battlefield, the ability stops functioning: the
/// printed definition applies again before any entry modification.
pub(in crate::engine) fn restore_battlefield_characteristics(card: &mut CardInstance) {
    if off_battlefield_rule(printed(card)).is_some() {
        card.definition = printed(card).clone().into();
    }
}

#[cfg(test)]
#[path = "off_battlefield_characteristics_tests.rs"]
mod tests;
