//! Keyword abilities a permanent enters with (CR 614.1c: `it enters with
//! two +1/+1 counters on it and with haste`).
//!
//! The entering replacement gives the new object the keyword abilities as
//! part of the object that enters; they stay with that object while it is on
//! the battlefield and leave with it (CR 400.7). They are written into the
//! entering object's own rules, like the keywords an entering copy grants.

use super::*;

/// `grantEnteringKeywords {keywords}`: a non-empty list of runtime keyword
/// kinds.
pub(super) fn grant_entering_keywords_supported(operation: &Value) -> bool {
    operation["keywords"].as_array().is_some_and(|keywords| {
        !keywords.is_empty()
            && keywords.iter().all(|keyword| {
                keyword
                    .as_str()
                    .is_some_and(|kind| keyword_kind_supported(&json!({ "kind": kind })))
            })
    })
}

/// `grantEnteringAbilities {abilities}`: complete compiled abilities the
/// object enters with (`and with "Pay 3 life: Regenerate this creature."`),
/// each one an executable rule of its own.
pub(super) fn grant_entering_abilities_supported(operation: &Value) -> bool {
    operation["abilities"].as_array().is_some_and(|abilities| {
        !abilities.is_empty()
            && abilities.iter().all(|ability| {
                matches!(
                    value_kind(ability),
                    Some("triggeredAbility" | "activatedAbility" | "manaAbility" | "staticAbility")
                ) && rule_supported(ability)
            })
    })
}

/// Writes the quoted abilities into the entering object's rules.
pub(super) fn grant_entering_abilities(card: &mut CardInstance, operation: &Value) {
    for ability in operation["abilities"].as_array().into_iter().flatten() {
        card.definition.printed_rules_mut().push(ability.clone());
    }
}

/// Writes the keyword abilities into the entering object's rules.
pub(super) fn grant_entering_keywords(card: &mut CardInstance, operation: &Value) {
    for keyword in operation["keywords"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        card.definition.printed_rules_mut().push(json!({
            "kind": "keywordAbility",
            "source": { "kind": "self" },
            "ability": { "kind": keyword },
        }));
    }
}
