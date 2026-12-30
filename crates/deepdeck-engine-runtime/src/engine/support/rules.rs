use super::super::*;

/// `for as long as you control SOURCE and SOURCE remains tapped | on the
/// battlefield` (CR 611.2b): the control window and one source-state window,
/// in that order, conjoined by `whileAll`.
pub(in crate::engine) fn source_control_conjunction_supported(duration: &Value) -> bool {
    value_kind(duration) == Some("whileAll")
        && duration["windows"].as_array().is_some_and(|windows| {
            matches!(
                windows
                    .iter()
                    .map(value_kind)
                    .collect::<Vec<_>>()
                    .as_slice(),
                [
                    Some("whileSourceControlled"),
                    Some("whileSourceTapped" | "whileSourceOnBattlefield")
                ]
            )
        })
}

pub(in crate::engine) fn move_operation_supported(operation: &Value) -> bool {
    let from_supported = matches!(value_kind(&operation["from"]), Some("graveyard" | "hand"))
        && player_reference_supported(&operation["from"]["player"]);
    let objects_supported = object_expression_supported(&operation["objects"])
        || target_reference_supported(&operation["objects"]);
    from_supported && objects_supported && value_kind(&operation["to"]) == Some("exile")
}

pub(in crate::engine) fn exile_from_top_until_supported(effect: &Value) -> bool {
    library_zone_supported(&effect["zone"])
        && effect["bind"].is_string()
        && effect.get("stopCardBind").is_none_or(Value::is_string)
        && effect["faceDown"].as_bool() == Some(false)
        && (value_kind(&effect["stopWhen"]) == Some("compare")
            && effect["stopWhen"]["operator"].as_str() == Some(">=")
            && value_kind(&effect["stopWhen"]["left"]) == Some("sumManaValues")
            && object_expression_supported(&effect["stopWhen"]["left"]["objects"])
            && effect["stopWhen"]["left"]["variableManaSymbolsEqual"].as_i64() == Some(0)
            && matches!(
                integer_value(&effect["stopWhen"]["right"]),
                Some(value) if value >= 0
            )
            || effect
                .get("stopWhere")
                .is_some_and(prepared_card_atoms::card_filter_with_prepared_atoms_supported))
        && value_kind(&effect["alsoStopsWhen"]) == Some("sourceZoneEmpty")
}

pub fn effect_supported(effect: &Value) -> bool {
    if let Some(supported) = effect_performer::performer_effect_supported(effect) {
        return supported;
    }
    if let Some(supported) = offered_action::offered_action_supported(effect) {
        return supported;
    }
    if let Some(supported) = player_iteration::player_iteration_supported(effect) {
        return supported;
    }
    if let Some(supported) = program_iteration::program_iteration_supported(effect) {
        return supported;
    }
    if let Some(supported) = myriad::myriad_effect_supported(effect) {
        return supported;
    }
    if let Some(supported) = random_outcome::random_outcome_effect_supported(effect) {
        return supported;
    }
    if let Some(supported) = choice_procedures::choice_procedure_effect_supported(effect) {
        return supported;
    }
    if let Some(supported) = city_blessing::ascend_effect_supported(effect) {
        return supported;
    }
    if let Some(supported) = ability_signals::ability_signal_effect_supported(effect) {
        return supported;
    }
    if let Some(supported) = life::direct_life_effect_supported(effect) {
        return supported;
    }
    if let Some(supported) = validation::damage_effect_supported(effect) {
        return supported;
    }
    if let Some(supported) = validation::token_copy_effect_supported(effect) {
        return supported;
    }
    if let Some(supported) = sacrifice::explicit_object_sacrifice_supported(effect) {
        return supported;
    }
    if let Some(supported) = effect_created_rules::created_rule_effect_supported(effect) {
        return supported;
    }
    if let Some(supported) = zone_change_triggers::zone_change_effect_supported(effect) {
        return supported;
    }
    if let Some(supported) = subtypes::effect_supported(effect) {
        return supported;
    }

    effect_domains::effect_domain_supported(effect).unwrap_or(false)
}

pub(in crate::engine) fn spell_rule_supported(rule: &Value) -> bool {
    if !entry_observation::reference_scope_supported(rule) {
        return false;
    }
    value_kind(rule) == Some("spellAbility")
        && declaration_shape_supported(rule)
        && rule.get("castingInstruction").is_none_or(|instruction| {
            matches!(
                value_kind(instruction),
                Some("sacrificeHalfControlledLands")
            )
        })
        && rule["effects"]
            .as_array()
            .is_some_and(|effects| effects.iter().all(effect_supported))
}

pub(in crate::engine) fn prepare_spell_rule_supported(rule: &Value) -> bool {
    value_kind(rule) == Some("prepareSpell")
        && linked_spell_part::linked_spell_part_supported(&rule["spell"], None)
}

/// Activated abilities normally function on the battlefield. Explicit zone
/// permissions (Channel, graveyard abilities, etc.) do not also grant permission
/// on the battlefield. A self-discard cost can only be paid from the hand.
pub(in crate::engine) fn activated_rule_usable_from_zone(rule: &Value, zone: &str) -> bool {
    let permitted = match rule.get("activationZone") {
        None | Some(Value::Null) => zone == "battlefield",
        Some(Value::String(required)) => required == zone,
        _ => false,
    };
    permitted
        && (zone == "hand"
            || !rule["costs"].as_array().is_some_and(|costs| {
                costs.iter().any(|cost| {
                    value_kind(cost) == Some("discardCard")
                        && value_kind(&cost["card"]) == Some("self")
                })
            }))
}

pub(in crate::engine) fn activated_rule_supported(rule: &Value) -> bool {
    if !entry_observation::reference_scope_supported(rule) {
        return false;
    }
    value_kind(rule) == Some("activatedAbility")
        && rule["costs"]
            .as_array()
            .is_some_and(|costs| !costs.is_empty() && costs.iter().all(activated_cost_supported))
        && off_battlefield_activation_costs_supported(rule)
        && single_counter_distribution_cost(rule)
        && announced_player_counters_buy_no_mana(rule)
        && declaration_shape_supported(rule)
        && rule
            .get("activationCondition")
            .is_none_or(condition_supported)
        && rule
            .get("manaCostReduction")
            .is_none_or(numeric_expression_supported)
        && rule
            .get("activationXValue")
            .is_none_or(numeric_expression_supported)
        && mana_spending_policy::activated_x_mana_restriction_supported(rule)
        && rule.get("activationCostModifiers").is_none_or(|modifiers| {
            modifiers.as_array().is_some_and(|modifiers| {
                !modifiers.is_empty() && modifiers.iter().all(activation_cost_modifier_supported)
            })
        })
        && activated_rule_execution::activated_rule_limit_supported(rule)
        && rule["effects"]
            .as_array()
            .is_some_and(|effects| !effects.is_empty() && effects.iter().all(effect_supported))
}

pub(in crate::engine) fn rule_kind_for_coverage(rule: &Value) -> String {
    value_kind(rule).unwrap_or("missingKind").to_string()
}

pub(in crate::engine) fn rule_supported(rule: &Value) -> bool {
    rule_executability::rule_supported(rule)
}

pub fn rule_is_executable(rule: &Value) -> bool {
    rule_executability::rule_supported(rule)
}
