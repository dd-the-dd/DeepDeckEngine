use super::super::*;

pub(in crate::engine) fn sacrifice_creature_alternative_cost_supported(value: &Value) -> bool {
    value_kind(value) == Some("sacrificeCreatureAlternativeCost")
        && card_filter_supported(&value["where"])
}

pub(in crate::engine) fn alternative_cost_supported(value: &Value) -> bool {
    value_kind(value) == Some("alternativeCost")
        && value.get("mode").is_none_or(Value::is_string)
        // The one timing an alternative cost grants: instant timing.
        && value.get("timing").is_none_or(|timing| timing.as_str() == Some("instant"))
        && value.get("condition").is_none_or(condition_supported)
        && value["costs"].as_array().is_some_and(|costs| {
            costs.iter().all(|cost| match value_kind(cost) {
                Some("exileCard") => {
                    value_kind(&cost["zone"]) == Some("hand")
                        && player_reference_supported(&cost["zone"]["player"])
                        && card_filter_supported(&cost["where"])
                        && casting_cost::alternative_exile_fields_supported(cost)
                }
                Some("payMana" | "payLife") => cost_supported(cost),
                Some("returnPermanentToOwnersHand") => card_filter_supported(&cost["where"]),
                Some("sacrificePermanent" | "tap" | "discardCard") => {
                    keyword_programs::alternative_object_cost_supported(cost)
                }
                _ => false,
            })
        })
}

/// Whether paying the costs of `rule` taps its source: a `{T}` symbol. A cost
/// that taps a permanent its controller chooses (`Tap three untapped Elves
/// you control`) taps that one, leaves the source alone and obeys none of the
/// rules of `{T}` (CR 107.5, 302.6).
pub(in crate::engine) fn rule_taps_its_source(rule: &Value) -> bool {
    rule["costs"].as_array().into_iter().flatten().any(|cost| {
        value_kind(cost) == Some("tap")
            && matches!(
                value_kind(&cost["object"]),
                None | Some("self" | "abilitySource")
            )
    })
}

/// The choice of each cost of `rule` that taps a chosen permanent.
pub(in crate::engine) fn chosen_tap_cost_ids(rule: &Value) -> impl Iterator<Item = &str> {
    rule["costs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|cost| {
            value_kind(cost) == Some("tap") && value_kind(&cost["object"]) == Some("chosenTarget")
        })
        .map(|cost| cost["object"]["id"].as_str().unwrap_or_default())
}

pub(in crate::engine) fn cost_supported(cost: &Value) -> bool {
    match value_kind(cost) {
        Some("behold") => {
            card_filter_supported(&cost["where"])
                && integer_value(&cost["count"]).is_some_and(|count| count > 0)
        }
        Some("conditional") => {
            condition_supported(&cost["condition"])
                && cost["then"]
                    .as_array()
                    .is_some_and(|costs| !costs.is_empty() && costs.iter().all(cost_supported))
                && cost["else"]
                    .as_array()
                    .is_none_or(|costs| costs.iter().all(cost_supported))
        }
        Some("payLife") => {
            cost["player"]
                .as_object()
                .is_none_or(|_| player_reference_supported(&cost["player"]))
                && (numeric_expression_supported(&cost["amount"])
                    || value_kind(&cost["amount"]) == Some("sourceCastXValue"))
        }
        Some("payMana") => optional_payment::mana_cost_supported(
            cost,
            |mana_cost| parse_mana_requirement(mana_cost).is_some(),
            numeric_expression_supported,
        ),
        Some("payPlayerCounters") => {
            cost.get("player").is_none_or(player_reference_supported)
                && cost["counter"].is_string()
                && integer_value(&cost["count"]).is_some_and(|count| count > 0)
        }
        Some("payWaterbend") => numeric_expression_supported(&cost["amount"]),
        Some("removeCountersFromControlledCreatures") => {
            integer_value(&cost["count"]).is_some_and(|count| count > 0)
        }
        // N counters distributed while paying over permanents the payer
        // controls (`where`) or over the source alone (`permanent: self`).
        // Without `counter`, each removed counter may be of any kind.
        Some("removeCountersFromControlledPermanents") => {
            (if cost.get("permanent").is_some() {
                value_kind(&cost["permanent"]) == Some("self")
                    && cost.get("where").is_none()
                    && cost.get("excludeSource").is_none()
            } else {
                card_filter_supported(&cost["where"])
                    && cost.get("excludeSource").is_none_or(Value::is_boolean)
            }) && cost.get("counter").is_none_or(Value::is_string)
                && integer_value(&cost["count"]).is_some_and(|count| count > 0)
        }
        Some("sacrificePermanent") => {
            card_filter_supported(&cost["where"])
                || (value_kind(&cost["where"]) == Some("sharesCardTypeWithBoundObject")
                    && cost["where"]["binding"].is_string())
                || target_reference_supported(&cost["permanent"])
                || value_kind(&cost["permanent"]) == Some("self")
        }
        Some("tap") => {
            matches!(value_kind(&cost["object"]), Some("self" | "abilitySource"))
                || target_reference_supported(&cost["object"])
                || cost.get("where").is_some_and(permanent_filter_supported)
        }
        // CR 107.6: `{Q}` untaps the ability's tapped source as a cost.
        Some("untap") => matches!(value_kind(&cost["object"]), Some("self" | "abilitySource")),
        Some("tapPermanents") => {
            card_filter_supported(&cost["where"])
                && integer_value(&cost["count"]).is_some_and(|count| count > 0)
        }
        Some(creature_tap_cost::TOTAL_POWER_TAP_COST) => {
            creature_tap_cost::total_power_tap_cost_supported(cost)
        }
        Some("discardCard") => {
            target_reference_supported(&cost["card"])
                || value_kind(&cost["card"]) == Some("self")
                || cost.get("where").is_some_and(|where_filter| {
                    where_filter.is_null() || card_filter_supported(where_filter)
                })
        }
        Some("discardCards") => cost_payment::random_discard_cost_supported(cost),
        // `Discard X cards` of a casting keyword (CR 107.3, 601.2h): exactly
        // the X the spell announces, chosen from the caster's hand.
        Some("discardChosenCards") => {
            card_filter_supported(&cost["where"])
                && value_kind(&cost["count"]) == Some("decisionResult")
                && cost["count"]["decisionId"].as_str() == Some("xValue")
        }
        Some("exileGraveyardCard") => target_reference_supported(&cost["card"]),
        Some("exileHistoricManaValue") => {
            integer_value(&cost["minimum"]).is_some_and(|minimum| minimum > 0)
        }
        Some("exileObject") => target_reference_supported(&cost["object"]),
        Some("exileSource") => {
            value_kind(&cost["object"]) == Some("self")
                && matches!(
                    cost["zone"].as_str(),
                    Some("hand" | "battlefield" | "graveyard")
                )
        }
        Some("exileTopMatchingGraveyardCard") => {
            player_reference_supported(&cost["player"]) && card_filter_supported(&cost["where"])
        }
        Some("move") => move_operation_supported(cost),
        Some("payLoyalty") => {
            matches!(value_kind(&cost["object"]), Some("self" | "abilitySource"))
                && numeric_expression_supported(&cost["amount"])
        }
        Some("putCounters") => {
            (target_reference_supported(&cost["permanent"])
                || cost.get("where").is_some_and(permanent_filter_supported))
                && cost
                    .get("controller")
                    .is_none_or(player_reference_supported)
                && cost["counter"].is_string()
                && (integer_value(&cost["count"]).is_some_and(|count| count > 0)
                    || value_kind(&cost["count"]) == Some("decisionResult")
                        && cost["count"]["decisionId"].is_string())
        }
        Some("putCountersOnSource") => {
            cost["counter"].is_string()
                && integer_value(&cost["count"]).is_some_and(|count| count > 0)
        }
        Some("removeCounters") => {
            matches!(
                value_kind(&cost["permanent"]),
                Some("self" | "abilitySource")
            ) && (cost["counter"].is_string()
                || (value_kind(&cost["counter"]) == Some("decisionResult")
                    && cost["counter"]["decisionId"].is_string()))
                && cost_payment::activated_cost_count_supported(&cost["count"])
        }
        // A chosen permanent, or the source itself (`return this PERMANENT
        // to its owner's hand`), paid after the activation is announced.
        Some("returnPermanentToOwnersHand") => {
            target_reference_supported(&cost["permanent"])
                || value_kind(&cost["permanent"]) == Some("self")
        }
        _ => chosen_object_costs::chosen_object_cost_supported(cost) == Some(true),
    }
}

pub(in crate::engine) fn resolution_optional_card_cost_supported(cost: &Value) -> bool {
    matches!(
        value_kind(cost),
        Some("discardCard" | "sacrificePermanent" | "removeCountersFromControlledCreatures")
    ) && cost_supported(cost)
}

pub(in crate::engine) fn additional_cost_supported(cost: &Value) -> bool {
    cost_supported(cost)
        || (value_kind(cost) == Some("repeat") && casting_cost::repeated_cost_supported(cost))
        // CR 601.2h: every payable object, evaluated when the spell's costs
        // are paid (`casting/costs.rs`); never an activation cost.
        || crate::engine::casting::fixed_set_cost_supported(cost)
}

pub(in crate::engine) fn activated_cost_supported(cost: &Value) -> bool {
    // Keyword-action costs (collect evidence, forage) are paid only by the
    // battlefield activation path; `cost_supported` keeps them out of
    // additional and resolution costs, where they would be free.
    crate::engine::keyword_actions::keyword_action_activation_cost_supported(cost)
        .unwrap_or_else(|| cost_supported(cost) || announced_player_counter_cost_supported(cost))
}

/// `Pay X {E}` of an activation: the X it announces (CR 107.3a, 602.2b).
fn announced_player_counter_cost_supported(cost: &Value) -> bool {
    value_kind(cost) == Some("payPlayerCounters")
        && cost.get("player").is_none_or(player_reference_supported)
        && cost["counter"].is_string()
        && value_kind(&cost["count"]) == Some("decisionResult")
        && cost["count"]["decisionId"].as_str() == Some("xValue")
}

/// A mana ability announces no X, so it can't pay X player counters.
pub(in crate::engine) fn announced_player_counters_buy_no_mana(rule: &Value) -> bool {
    !rule["costs"]
        .as_array()
        .into_iter()
        .flatten()
        .any(announced_player_counter_cost_supported)
        || !rule["effects"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|effect| value_kind(effect) == Some("addMana"))
}

/// Hand and graveyard activations pay their costs through a path without
/// counter removal or keyword-action costs, so such a cost there would be
/// silently free.
pub(in crate::engine) fn off_battlefield_activation_costs_supported(rule: &Value) -> bool {
    rule.get("activationZone")
        .and_then(Value::as_str)
        .is_none_or(|zone| zone == "battlefield")
        || !rule["costs"].as_array().into_iter().flatten().any(|cost| {
            matches!(
                value_kind(cost),
                Some(
                    "removeCounters"
                        | "removeCountersFromControlledPermanents"
                        | "exileCardsWithTotalManaValue"
                        | "forage"
                )
            )
        })
}

/// The activation declares one `activatedCounterRemoval` distribution.
pub(in crate::engine) fn single_counter_distribution_cost(rule: &Value) -> bool {
    rule["costs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|cost| value_kind(cost) == Some("removeCountersFromControlledPermanents"))
        .count()
        <= 1
}

pub(in crate::engine) fn activation_cost_modifier_supported(modifier: &Value) -> bool {
    value_kind(modifier) == Some("reduceManaCost")
        && (numeric_expression_supported(&modifier["amount"])
            || value_kind(&modifier["amount"]) == Some("manaCostOf")
                && value_kind(&modifier["amount"]["object"]) == Some("self"))
        && modifier.get("condition").is_none_or(condition_supported)
        && modifier.get("targetCondition").is_none_or(|condition| {
            condition["decisionId"].is_string() && card_filter_supported(&condition["where"])
        })
}
