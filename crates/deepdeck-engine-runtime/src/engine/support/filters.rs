use super::super::*;

pub(in crate::engine) fn card_filter_supported(filter: &Value) -> bool {
    match value_kind(filter) {
        Some(
            "cardTypeContains"
            | "subtypeContains"
            | "typeLineContains"
            | "nameEquals"
            | "nameStartsWith"
            | "colorContains"
            | "colorDoesNotContain",
        ) => filter["value"].is_string(),
        Some("manaCostEquals") => filter["value"]
            .as_str()
            .is_some_and(|value| parse_mana_requirement(value).is_some()),
        Some("chosenCreatureType" | "chosenCardType" | "chosenColor" | "chosenCardName") => {
            filter["decisionId"].is_string()
        }
        Some(
            "isToken"
            | "isCommander"
            | "isLegendary"
            | "isBasic"
            | "isPermanentCard"
            | "manaCostContainsX"
            | "historic"
            | "hasActivatedAbility",
        ) => true,
        Some("totalPowerAndToughnessAtMost") => {
            integer_value(&filter["value"]).is_some_and(|value| value >= 0)
        }
        Some("manaValueParity") => {
            value_kind(&filter["parity"]) == Some("decisionResult")
                && filter["parity"]["decisionId"].is_string()
        }
        Some("hasKeyword") => filter["value"].is_string(),
        Some("dealtDamageToPlayerThisTurn") => {
            event_history::dealt_damage_to_player_supported(filter)
        }
        Some("compare") => {
            matches!(
                value_kind(&filter["left"]),
                Some("manaValueOf" | "powerOf" | "toughnessOf" | "colorCountOf")
            ) && value_kind(&filter["left"]["object"]) == Some("candidate")
                && numeric_expression_supported(&filter["right"])
                // Only target-candidate domains bind the source's value.
                && !source_bound_operands::contains_source_operand(filter)
                && matches!(
                    filter["operator"].as_str(),
                    Some(">=" | ">" | "<=" | "<" | "==")
                )
        }
        Some(
            "isTapped"
            | "enteredThisTurn"
            | "isAttacking"
            | "isAttackingAlone"
            | "isUnblockedAttacker"
            | "isBlocked"
            | "isBlocking"
            | "isEquipped"
            | "isModified"
            | "hasAttachedAura"
            | "dealtDamageThisTurn"
            | "enteredGraveyardThisTurn"
            | object_event_history::PUT_THERE_FROM_BATTLEFIELD
            | object_event_history::PUT_THERE_THIS_TURN
            | object_event_history::MILLED_THIS_TURN
            | "dealtDamageToControllerThisTurn"
            | "wasDealtDamageThisTurn"
            | "attackedThisTurn"
            | "blockedThisTurn"
            | "wasBlockedThisTurn",
        ) => true,
        Some(kind) if combat_history::is_combat_history_kind(kind) => true,
        Some("or" | "and") => filter["operands"]
            .as_array()
            .is_some_and(|values| !values.is_empty() && values.iter().all(card_filter_supported)),
        Some("not") => card_filter_supported(&filter["operand"]),
        None => filter.is_null(),
        _ => false,
    }
}

pub(in crate::engine) fn permanent_filter_supported(filter: &Value) -> bool {
    match value_kind(filter) {
        Some("hasDesignation") => matches!(
            filter["designation"].as_str(),
            Some("monstrous" | "renowned" | "suspected" | "kicked" | "faceDown" | "prepared")
        ),
        Some("hasCounter") => {
            filter.get("counter").is_none_or(Value::is_string)
                && filter
                    .get("minimum")
                    .is_none_or(|minimum| integer_value(minimum).is_some_and(|value| value >= 0))
                && filter
                    .get("maximum")
                    .is_none_or(|maximum| integer_value(maximum).is_some_and(|value| value >= 0))
        }
        Some("or" | "and") => filter["operands"].as_array().is_some_and(|values| {
            !values.is_empty() && values.iter().all(permanent_filter_supported)
        }),
        Some("not") => permanent_filter_supported(&filter["operand"]),
        _ => card_filter_supported(filter),
    }
}

pub(in crate::engine) fn stack_filter_supported(filter: &Value) -> bool {
    match value_kind(filter) {
        Some("cardTypeContains") => filter["value"].is_string(),
        Some("subtypeContains") => card_filter_supported(filter),
        Some("isLegendary") => true,
        Some("colorContains") => filter["value"].is_string(),
        Some("compare") => {
            matches!(
                value_kind(&filter["left"]),
                Some("manaValueOf" | "powerOf" | "toughnessOf" | "colorCountOf")
            ) && value_kind(&filter["left"]["object"]) == Some("candidate")
                && integer_value(&filter["right"]).is_some()
                && matches!(
                    filter["operator"].as_str(),
                    Some(">=" | ">" | "<=" | "<" | "==")
                )
        }
        Some("or" | "and") => filter["operands"].as_array().is_some_and(|operands| {
            !operands.is_empty() && operands.iter().all(stack_filter_supported)
        }),
        Some("not") => stack_filter_supported(&filter["operand"]),
        None => filter.is_null(),
        _ => false,
    }
}

pub(in crate::engine) fn stack_item_filter_supported(filter: &Value) -> bool {
    match value_kind(filter) {
        Some("isSpell" | "isActivatedAbility" | "isTriggeredAbility" | "isColorless") => true,
        Some("cardTypeContains") => filter["value"].is_string(),
        Some("or" | "and") => filter["operands"].as_array().is_some_and(|operands| {
            !operands.is_empty() && operands.iter().all(stack_item_filter_supported)
        }),
        Some("compare") => {
            value_kind(&filter["left"]) == Some("targetCountOf")
                && value_kind(&filter["left"]["object"]) == Some("candidate")
                && matches!(
                    filter["operator"].as_str(),
                    Some(">=" | ">" | "<=" | "<" | "==")
                )
                && integer_value(&filter["right"]).is_some()
        }
        None => filter.is_null(),
        _ => false,
    }
}
