use serde_json::Value;

use super::super::{
    numeric_expression_supported, object_expression_supported, player_reference_supported,
    target_reference_supported, value_kind,
};

/// Validates direct-damage IR nodes.
///
/// `None` means this validator does not own the effect kind. `Some(false)`
/// means it owns the kind but its schema is invalid.
pub(in super::super) fn damage_effect_supported(effect: &Value) -> Option<bool> {
    let supported = match value_kind(effect) {
        Some("dealDamage") => {
            numeric_expression_supported(&effect["amount"])
                && (target_reference_supported(&effect["recipient"])
                    // Each chosen target of a slot of several (CR 601.2c).
                    || (value_kind(&effect["recipient"]) == Some("chosenTargets")
                        && effect["recipient"]["id"].is_string())
                    // The entering object, resolved only while it is the
                    // incarnation the entry event observed (CR 400.7).
                    || super::super::entry_observation::observed_object_reference_supported(
                        &effect["recipient"],
                    )
                    || player_reference_supported(&effect["recipient"])
                    // `each of those creatures` of a batch event, or the
                    // permanents an earlier instruction bound (CR 603.2c).
                    || super::super::effect_domains::event_object_set::named_permanent_set_reference(
                        &effect["recipient"],
                    )
                    // The source itself, while it is the same permanent.
                    || value_kind(&effect["recipient"]) == Some("self")
                    || (value_kind(&effect["recipient"]) == Some("eachPermanent")
                        && (object_expression_supported(&effect["recipient"])
                            || super::super::object_relation_eval::related_collection_supported(
                                &effect["recipient"],
                            ))))
                && effect.get("source").is_none_or(damage_source_supported)
                && effect.get("bindExcessAs").is_none_or(Value::is_string)
                // `Excess damage is dealt to that creature's controller
                // instead` (CR 120.4a): the player dealt the damage beyond lethal.
                && effect.get("excessRecipient").is_none_or(player_reference_supported)
                && effect.get("bindDealtAs").is_none_or(Value::is_string)
                && effect.get("bindDamagedPlayersAs").is_none_or(Value::is_string)
                && effect.get("bindRecipientAs").is_none_or(Value::is_string)
                && effect.get("cantBePrevented").is_none_or(Value::is_boolean)
        }
        // CR 601.2d: shares announced with the targets, or an amount
        // divided evenly among them, rounded down.
        Some("dealDividedDamage") => {
            effect["targetsDecisionId"].is_string()
                && match effect.get("divisionDecisionId") {
                    Some(division) => {
                        division.is_string()
                            && effect.get("amount").is_none()
                            && effect.get("division").is_none()
                    }
                    None => {
                        effect["division"].as_str() == Some("evenlyRoundedDown")
                            && numeric_expression_supported(&effect["amount"])
                    }
                }
                && effect.get("source").is_none_or(damage_source_supported)
                && effect.get("cantBePrevented").is_none_or(Value::is_boolean)
        }

        Some("chosenPermanentsDealPowerDamage") => {
            object_expression_supported(&effect["sources"])
                && target_reference_supported(&effect["recipient"])
        }
        _ => return None,
    };
    Some(supported)
}

/// The typed object dealing an effect's damage (CR 120.1): the ability
/// source, a declared or bound object, or the entering object as it was
/// observed (CR 400.7).
fn damage_source_supported(source: &Value) -> bool {
    matches!(value_kind(source), Some("self" | "abilitySource"))
        || target_reference_supported(source)
        || super::super::entry_observation::observed_object_reference_supported(source)
}
