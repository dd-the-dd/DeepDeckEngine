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
        Some(
            "chosenCreatureType" | "chosenCardType" | "chosenLandType" | "chosenColor"
            | "chosenCardName",
        ) => filter["decisionId"].is_string(),
        Some("manaCostEquals") => filter["value"]
            .as_str()
            .is_some_and(|value| parse_mana_requirement(value).is_some()),
        Some(
            "isToken"
            | "isCommander"
            | "isLegendary"
            | "isBasic"
            | "isPermanentCard"
            | "manaCostContainsX"
            | "historic"
            | "hasAbility"
            | "hasManaAbility"
            | "hasActivatedAbility",
        ) => true,
        Some("compare") => {
            matches!(
                value_kind(&filter["left"]),
                Some("manaValueOf" | "powerOf" | "toughnessOf" | "colorCountOf")
            ) && value_kind(&filter["left"]["object"]) == Some("candidate")
                // A number the source stores as it enters is bound into its
                // rules as an integer (CR 614.12).
                && (numeric_expression_supported(&filter["right"])
                    || value_kind(&filter["right"]) == Some("chosenNumber")
                        && filter["right"]["decisionId"].is_string())
                // Only target-candidate domains bind the source's value.
                && !source_bound_operands::contains_source_operand(filter)
                && matches!(
                    filter["operator"].as_str(),
                    Some(">=" | ">" | "<=" | "<" | "==")
                )
        }
        Some("dealtDamageToPlayerThisTurn") => {
            event_history::dealt_damage_to_player_supported(filter)
        }
        Some("hasKeyword") => filter["value"].is_string(),
        Some("manaValueParity") => {
            object_predicate::literal_parity(filter).is_some()
                || (value_kind(&filter["parity"]) == Some("decisionResult")
                    && filter["parity"]["decisionId"].is_string())
        }
        Some("totalPowerAndToughnessAtMost") => {
            integer_value(&filter["value"]).is_some_and(|value| value >= 0)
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
            | object_event_history::DISCARDED_THIS_TURN
            | object_event_history::CYCLED_THIS_TURN
            | "dealtDamageToControllerThisTurn"
            | "wasDealtDamageThisTurn"
            | "attackedThisTurn"
            | "blockedThisTurn"
            | "wasBlockedThisTurn",
        ) => true,
        // A printed layout fact of the card (CR 712.1).
        Some(object_predicate_eval::IS_DOUBLE_FACED) => true,
        // An adventurer card (CR 715.1): a printed fact of the card.
        Some(object_predicate::HAS_ADVENTURE) => true,
        Some(kind) if combat_history::is_combat_history_kind(kind) => true,
        Some("not") => card_filter_supported(&filter["operand"]),
        Some("or" | "and") => filter["operands"]
            .as_array()
            .is_some_and(|values| !values.is_empty() && values.iter().all(card_filter_supported)),
        None => filter.is_null(),
        _ => false,
    }
}

pub(in crate::engine) fn permanent_filter_supported(filter: &Value) -> bool {
    match value_kind(filter) {
        Some("hasCounter") => {
            filter.get("counter").is_none_or(Value::is_string)
                && filter
                    .get("minimum")
                    .is_none_or(|minimum| integer_value(minimum).is_some_and(|value| value >= 0))
                && filter
                    .get("maximum")
                    .is_none_or(|maximum| integer_value(maximum).is_some_and(|value| value >= 0))
        }
        Some("hasDesignation") => matches!(
            filter["designation"].as_str(),
            Some(
                "monstrous"
                    | "renowned"
                    | "suspected"
                    | "kicked"
                    | "faceDown"
                    | "prepared"
                    | "saddled"
                    | "solved"
            )
        ),
        // Battlefield states read from the permanent itself (CR 701.15b
        // goaded, 712.3 transformed, 708.2 face-up).
        Some(
            object_predicate_eval::IS_GOADED
            | object_predicate_eval::IS_TRANSFORMED
            | object_predicate_eval::IS_FACE_UP,
        ) => true,
        Some("not") => permanent_filter_supported(&filter["operand"]),
        Some("or" | "and") => filter["operands"].as_array().is_some_and(|values| {
            !values.is_empty() && values.iter().all(permanent_filter_supported)
        }),
        _ => card_filter_supported(filter),
    }
}

pub(in crate::engine) fn stack_filter_supported(filter: &Value) -> bool {
    match value_kind(filter) {
        Some("cardTypeContains") => filter["value"].is_string(),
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
        Some("isLegendary" | "isCommander") => true,
        Some("not") => stack_filter_supported(&filter["operand"]),
        Some("or" | "and") => filter["operands"].as_array().is_some_and(|operands| {
            !operands.is_empty() && operands.iter().all(stack_filter_supported)
        }),
        Some("subtypeContains") => card_filter_supported(filter),
        None => filter.is_null(),
        _ => false,
    }
}

/// A comparison the static stack filter does not read, whose right operand
/// is an amount the resolving ability evaluates without the candidate.
pub(in crate::engine) fn compares_with_resolution_amount(filter: &Value) -> bool {
    value_kind(filter) == Some("compare")
        && !stack_filter_supported(filter)
        && numeric_expression_supported(&filter["right"])
        && !rule_contains_kind(&filter["right"], "candidate")
}

/// A resolution cast limit (`spellWhere`) whose comparisons may read a
/// number the resolution bound earlier (`discover X`, CR 701.57a): the
/// executor reads each bound operand into an integer before the static
/// stack filter evaluates it (`materialize_bound_filter_operands`), so the
/// limit is supported when it is a supported stack filter once each bound
/// operand stands for an integer. An amount of the resolving ability that
/// does not read the candidate (`less than the number of Mountains you
/// control`) is bound the same way.
pub(in crate::engine) fn bound_stack_filter_supported(filter: &Value) -> bool {
    fn bind(value: &mut Value) {
        if (value_kind(value) == Some("compare")
            && value_kind(&value["right"]) == Some("boundValue")
            && value["right"]["id"].is_string())
            || compares_with_resolution_amount(value)
        {
            value["right"] = json!({ "kind": "integer", "value": 0 });
            return;
        }
        match value {
            Value::Object(map) => map.values_mut().for_each(bind),
            Value::Array(items) => items.iter_mut().for_each(bind),
            _ => {}
        }
    }
    let mut bound = filter.clone();
    bind(&mut bound);
    stack_filter_supported(&bound)
}

pub(in crate::engine) fn stack_item_filter_supported(filter: &Value) -> bool {
    match value_kind(filter) {
        Some("cardTypeContains" | "subtypeContains" | "colorContains") => {
            filter["value"].is_string()
        }
        Some("not") => stack_item_filter_supported(&filter["operand"]),
        Some("compare") => {
            value_kind(&filter["left"]) == Some("targetCountOf")
                && value_kind(&filter["left"]["object"]) == Some("candidate")
                && matches!(
                    filter["operator"].as_str(),
                    Some(">=" | ">" | "<=" | "<" | "==")
                )
                && integer_value(&filter["right"]).is_some()
        }
        Some("isSpell" | "isActivatedAbility" | "isTriggeredAbility" | "isColorless") => true,
        Some("or" | "and") => filter["operands"].as_array().is_some_and(|operands| {
            !operands.is_empty() && operands.iter().all(stack_item_filter_supported)
        }),
        None => filter.is_null(),
        _ => false,
    }
}
