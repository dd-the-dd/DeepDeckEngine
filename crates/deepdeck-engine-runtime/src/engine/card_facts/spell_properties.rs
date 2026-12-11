use super::super::*;

pub(in crate::engine) fn spell_cant_be_countered(card: &CardDefinition) -> bool {
    card.printed_rules().iter().any(|rule| {
        value_kind(rule) == Some("staticAbility")
            && rule_supported(rule)
            && zone_of_function::static_zone_of_function(rule) == Some(ZoneOfFunction::Stack)
            && rule["modifiers"].as_array().is_some_and(|modifiers| {
                modifiers.iter().any(|modifier| {
                    value_kind(modifier) == Some("cantBeCountered")
                        && value_kind(&modifier["object"]) == Some("self")
                })
            })
    })
}

/// `This spell can't be copied.` (CR 707.10): the spell's own static
/// ability functioning on the stack; an effect that would copy it creates no
/// copy.
pub(in crate::engine) fn spell_cant_be_copied(card: &CardDefinition) -> bool {
    card.printed_rules().iter().any(|rule| {
        value_kind(rule) == Some("staticAbility")
            && rule_supported(rule)
            && zone_of_function::static_zone_of_function(rule) == Some(ZoneOfFunction::Stack)
            && rule["modifiers"].as_array().is_some_and(|modifiers| {
                modifiers.iter().any(|modifier| {
                    value_kind(modifier) == Some("cantBeCopied")
                        && value_kind(&modifier["object"]) == Some("self")
                })
            })
    })
}

pub(in crate::engine) fn spell_exiles_after_resolution(card: &CardDefinition) -> bool {
    card.printed_rules().iter().any(|rule| {
        matches!(value_kind(rule), Some("rulesMarker" | "spellAbility"))
            && rule["exileAfterResolution"].as_bool() == Some(true)
    })
}

pub(in crate::engine) fn spell_is_adventure(card: &CardDefinition) -> bool {
    card.printed_rules().iter().any(|rule| {
        value_kind(rule) == Some("spellAbility")
            && rule["adventureAfterResolution"].as_bool() == Some(true)
    })
}

pub(in crate::engine) fn spell_suspend_after_resolution(card: &CardDefinition) -> Option<i32> {
    card.printed_rules().iter().find_map(|rule| {
        (value_kind(rule) == Some("spellAbility"))
            .then(|| integer_value(&rule["suspendAfterResolution"]))
            .flatten()
    })
}

pub(in crate::engine) fn spell_shuffles_into_library_after_resolution(
    card: &CardDefinition,
) -> bool {
    card.printed_rules().iter().any(|rule| {
        value_kind(rule) == Some("spellAbility")
            && rule["destinationAfterResolution"].as_str() == Some("library")
    })
}

pub(in crate::engine) fn paradigm_spell_name(card: &CardDefinition) -> Option<String> {
    card.printed_rules().iter().find_map(|rule| {
        (value_kind(rule) == Some("keywordAbility") && paradigm_ability_supported(&rule["ability"]))
            .then(|| {
                rule["ability"]["spellName"]
                    .as_str()
                    .unwrap_or(&card.name)
                    .to_string()
            })
    })
}

pub(in crate::engine) fn prepared_spell_definition(
    card: &CardDefinition,
) -> Option<CardDefinition> {
    card.printed_rules().iter().find_map(|rule| {
        (value_kind(rule) == Some("prepareSpell"))
            .then(|| serde_json::from_value(rule["spell"].clone()).ok())
            .flatten()
    })
}

pub(in crate::engine) fn is_spell_copy(card: &CardInstance) -> bool {
    card.flags.get("isSpellCopy").copied().unwrap_or(false)
}
