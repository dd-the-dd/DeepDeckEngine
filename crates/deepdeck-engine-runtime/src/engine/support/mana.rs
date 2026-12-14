use super::super::*;

pub(in crate::engine) fn mana_value_supported(value: &Value) -> bool {
    if let Some(mana) = value.as_str() {
        return !mana_options_from_value(&Value::String(mana.to_string())).is_empty();
    }
    match value_kind(value) {
        Some("chooseColor" | "chooseColors") => {
            value["amount"]
                .as_i64()
                .or_else(|| integer_value(&value["amount"]).map(i64::from))
                .is_none_or(|amount| (1..=10).contains(&amount))
                && value
                    .get("spendRestriction")
                    .is_none_or(mana_spend_restriction_supported)
        }
        Some(super::super::mana_production::CHOOSE_MANA_GROUPS) => {
            super::super::mana_production::mana_groups_supported(value)
        }
        Some("chooseCommanderColor") => value["amount"]
            .as_i64()
            .is_none_or(|amount| (1..=10).contains(&amount)),
        Some("chooseOne") => value["options"]
            .as_array()
            .is_some_and(|options| !options.is_empty() && options.iter().all(mana_value_supported)),
        // `ADD. If COND, add M instead.` (CR 608.2c).
        Some("conditionalMana") => {
            condition_supported(&value["condition"])
                && mana_value_supported(&value["then"])
                && mana_value_supported(&value["else"])
        }
        Some("eachColorAmongPermanents") => {
            player_reference_supported(&value["player"])
                && value.get("where").is_none_or(card_filter_supported)
        }
        Some("fixedMana") => {
            matches!(
                value["symbol"].as_str(),
                Some("W" | "U" | "B" | "R" | "G" | "C")
            ) && numeric_expression_supported(&value["amount"])
        }
        Some("linkedExiledCardColors") => {
            integer_value(&value["amount"]).is_some_and(|amount| (1..=10).contains(&amount))
        }
        // `any of this creature's colors`: only the source itself is read.
        Some("objectColors") => {
            value_kind(&value["object"]) == Some("self")
                && integer_value(&value["amount"]).is_some_and(|amount| (1..=10).contains(&amount))
        }
        Some("manaColorsLandsOpponentsControlCouldProduce") => {
            integer_value(&value["amount"]).is_some_and(|amount| (1..=10).contains(&amount))
        }
        Some("manaTypesLandsYouControlCouldProduce" | "manaTypesProducedByEvent") => {
            integer_value(&value["amount"]).is_some_and(|amount| (1..=10).contains(&amount))
        }
        Some("manaTypesOfSacrificedPermanent") => {
            value["decisionId"].is_string()
                && integer_value(&value["amount"]).is_some_and(|amount| (1..=10).contains(&amount))
        }
        Some("storedColor") => {
            value["decisionId"].is_string()
                && integer_value(&value["amount"]).is_some_and(|amount| (1..=10).contains(&amount))
        }
        _ => false,
    }
}

pub(in crate::engine) fn mana_spend_restriction_supported(restriction: &Value) -> bool {
    mana_retention::unit_attributes_supported(restriction)
        && (mana_retention::unit_attributes_only(restriction)
            || mana_spend_use_supported(restriction))
}

pub(in crate::engine) fn mana_spend_use_supported(restriction: &Value) -> bool {
    mana_spending_policy::use_union_supported(restriction)
        || (matches!(
            value_kind(restriction),
            Some(
                "castSpell"
                    | "castSpellOrActivateAbility"
                    | mana_spend_prohibition::CAST_SPELL_PROHIBITED
            )
        ) && card_filter_supported(&restriction["where"]))
        || mana_spending_policy::cast_from_zone_supported(restriction)
}

pub(in crate::engine) fn mana_rule_supported(rule: &Value) -> bool {
    if !entry_observation::reference_scope_supported(rule) {
        return false;
    }
    if value_kind(rule) != Some("manaAbility") {
        return false;
    }
    // The mana activation path pays neither a counter distribution nor a
    // chosen-card move, so those costs would be silently free there.
    let costs_supported = rule["costs"].as_array().is_some_and(|costs| {
        !costs.is_empty()
            && costs.iter().all(activated_cost_supported)
            && !costs.iter().any(|cost| {
                matches!(
                    value_kind(cost),
                    Some(
                        "removeCountersFromControlledPermanents"
                            | "move"
                            | "discardCards"
                            | "exileCardsWithTotalManaValue"
                            | "forage"
                    )
                )
            })
    });
    let effects_supported = rule["effects"].as_array().is_some_and(|effects| {
        !effects.is_empty()
            && effects.iter().all(|effect| {
                if value_kind(effect) == Some("addMana") {
                    mana_value_supported(&effect["mana"])
                } else {
                    effect_supported(effect)
                }
            })
            && effects
                .iter()
                .any(|effect| rule_contains_kind(effect, "addMana"))
            && !effects
                .iter()
                .any(|effect| rule_contains_kind(effect, "chosenTarget"))
    });
    let activation_supported = rule
        .get("activationCondition")
        .is_none_or(condition_supported);
    let activation_limit_supported = rule.get("activationLimit").is_none_or(|limit| {
        matches!(value_kind(limit), Some("oncePerGameObject" | "oncePerTurn"))
            && limit["id"].is_string()
    });
    costs_supported
        && declaration_shape_supported(rule)
        && effects_supported
        && activation_supported
        && activation_limit_supported
}
