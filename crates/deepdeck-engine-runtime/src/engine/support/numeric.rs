use super::super::*;

pub(in crate::engine) fn numeric_expression_supported(expression: &Value) -> bool {
    if integer_value(expression).is_some() {
        return true;
    }
    if let Some(supported) = random_outcome::random_outcome_value_supported(expression) {
        return supported;
    }
    if let Some(supported) = choice_procedures::vote_reader_supported(expression) {
        return supported;
    }
    if let Some(supported) = player_iteration::member_record_value_supported(expression) {
        return supported;
    }
    if let Some(supported) = object_relation_eval::related_count_supported(expression) {
        return supported;
    }
    if let Some(supported) = numeric_quantities::numeric_quantity_supported(expression) {
        return supported;
    }
    if let Some(supported) = numeric_aggregate::aggregate_objects_supported(expression) {
        return supported;
    }
    match value_kind(expression) {
        Some("add" | "subtract" | "multiply" | "absoluteDifference") => {
            numeric_expression_supported(&expression["left"])
                && numeric_expression_supported(&expression["right"])
                || value_kind(expression) == Some("multiply")
                    && numeric_expression_supported(&expression["value"])
                    && numeric_expression_supported(&expression["factor"])
        }
        Some("cardsDiscardedThisTurn") => true,
        Some("countAttachedPermanents") => {
            value_kind(&expression["attachmentSource"]) == Some("self")
                && card_filter_supported(&expression["where"])
                && expression
                    .get("excludeSource")
                    .is_none_or(Value::is_boolean)
        }
        Some("countAttachments") => {
            matches!(
                value_kind(&expression["object"]),
                Some("self" | "abilitySource")
            ) && card_filter_supported(&expression["where"])
        }
        Some("countAttackingCreatures") => player_reference_supported(&expression["player"]),
        Some("countBoundObjects") => {
            expression["binding"].is_string()
                && expression.get("absentIsZero").is_none_or(Value::is_boolean)
        }
        Some("countDecisionCardsMatching") => {
            expression["decisionId"].is_string() && card_filter_supported(&expression["where"])
        }
        Some("countDistinctCardTypes") => {
            object_predicate::distinct_card_type_filter_supported(&expression["where"])
                && match value_kind(&expression["zone"]) {
                    Some("anyGraveyard") => true,
                    Some("graveyard") => player_reference_supported(&expression["zone"]["player"]),
                    _ => false,
                }
        }
        Some("countDistinctPermanentNames") => {
            player_reference_supported(&expression["player"])
                && card_filter_supported(&expression["where"])
        }
        Some("countDistinctPowers" | "countDistinctColors") => {
            player_reference_supported(&expression["player"])
                && card_filter_supported(&expression["where"])
                && expression
                    .get("excludeSource")
                    .is_none_or(Value::is_boolean)
        }
        Some("countOpponents" | "countOpponentsAttackedThisCombat") => {
            player_reference_supported(&expression["player"])
        }
        Some("countOpponentsWithPermanent") => {
            player_reference_supported(&expression["player"])
                && card_filter_supported(&expression["where"])
        }
        Some("countPermanents") => {
            permanent_filter_supported(&expression["where"])
                && expression
                    .get("player")
                    .is_none_or(player_reference_supported)
                && expression.get("allPlayers").is_none_or(Value::is_boolean)
                && expression
                    .get("excludeSource")
                    .is_none_or(Value::is_boolean)
                && expression
                    .get("excludeEventObject")
                    .is_none_or(Value::is_boolean)
                && expression
                    .get("ownership")
                    .is_none_or(|value| matches!(value.as_str(), Some("owned" | "notOwned")))
        }
        Some("countPermanentsControlledByOpponents") => {
            player_reference_supported(&expression["player"])
                && permanent_filter_supported(&expression["where"])
        }
        Some("divide") => {
            numeric_expression_supported(&expression["left"])
                && numeric_expression_supported(&expression["right"])
                && matches!(expression["round"].as_str(), Some("up" | "down"))
        }
        Some("domainCount") => player_reference_supported(&expression["player"]),
        Some("eachColorAmongPermanents") => {
            player_reference_supported(&expression["player"])
                && expression.get("where").is_none_or(card_filter_supported)
        }
        Some("greatestOpponentPermanentCount") => {
            expression
                .get("player")
                .is_none_or(player_reference_supported)
                && card_filter_supported(&expression["where"])
        }
        Some("greatestPower" | "greatestToughness") => {
            player_reference_supported(&expression["player"])
                && card_filter_supported(&expression["where"])
        }
        Some("greatestPowerAmongCards") => {
            value_kind(&expression["zone"]) == Some("graveyard")
                && player_reference_supported(&expression["zone"]["player"])
                && card_filter_supported(&expression["where"])
        }
        Some("greatestSharedCreatureTypeCount") => {
            player_reference_supported(&expression["player"])
        }
        Some("powerDifferenceOfChosenObjects") => expression["decisionId"].is_string(),
        Some("startingDeckSizeAtLeast") => {
            integer_value(&expression["threshold"]).is_some_and(|threshold| threshold > 0)
                && integer_value(&expression["amount"]).is_some_and(|amount| amount >= 0)
        }
        Some("sumPowers") => {
            player_reference_supported(&expression["player"])
                && card_filter_supported(&expression["where"])
        }
        Some(
            "countPlayers" | "minimumHandSize" | "greatestHandSize" | "greatestOpponentHandSize",
        ) => expression.get("where").is_none_or(card_filter_supported),
        Some("countCounters") => {
            (matches!(
                value_kind(&expression["object"]),
                Some("self" | "abilitySource")
            ) || target_reference_supported(&expression["object"]))
                && expression.get("counter").is_none_or(Value::is_string)
        }
        Some("countCountersOnPermanents") => {
            player_reference_supported(&expression["player"])
                && card_filter_supported(&expression["where"])
                && expression["counter"].is_string()
        }
        Some("countPlayerZonesByCardCount") => {
            matches!(
                expression["zone"].as_str(),
                Some("graveyard" | "hand" | "library")
            ) && matches!(expression["operator"].as_str(), Some(">=" | "<="))
                && integer_value(&expression["count"]).is_some_and(|count| count >= 0)
        }
        Some("devotion") => {
            player_reference_supported(&expression["player"])
                && devotion_symbols(&expression["colors"]).is_some()
        }
        Some("devotionToChosenColor" | "commanderColorIdentityCount") => {
            player_reference_supported(&expression["player"])
        }
        Some("triggeringPermanentCounterCount" | "deadPermanentPower") => true,
        Some("countCards")
            if value_kind(&expression["zone"]) == Some("exile")
                && expression["zone"].get("linkedSource").is_some() =>
        {
            // CR 607.2a: the cards exiled with a linked source.
            matches!(
                value_kind(&expression["zone"]["linkedSource"]),
                Some("self" | "abilitySource")
            ) && expression.get("where").is_none_or(card_filter_supported)
                && expression.get("allPlayers").is_none()
        }
        Some("abilitySourceLastKnownPower") => true,
        Some("additionalCostPaymentCount") => {
            casting_cost::additional_cost_payment_count_supported(expression)
        }
        Some("boundValue") => expression["id"].is_string(),
        Some("conditionalValue") => {
            condition_supported(&expression["condition"])
                && numeric_expression_supported(&expression["ifTrue"])
                && numeric_expression_supported(&expression["ifFalse"])
        }
        Some("countCards") => {
            matches!(
                value_kind(&expression["zone"]),
                Some("exile" | "graveyard" | "hand" | "library")
            ) && player_reference_supported(&expression["zone"]["player"])
                && card_filter_supported(&expression["where"])
                && (value_kind(&expression["zone"]) != Some("exile")
                    || expression.get("allPlayers").is_none())
                && expression.get("allPlayers").is_none_or(Value::is_boolean)
        }
        Some("countDefendingPlayerPermanents") => {
            value_kind(&expression["attacker"]) == Some("self")
                && card_filter_supported(&expression["where"])
        }
        Some("countEvents" | "countEventsThisTurn" | "countEventsPreviousTurn") => {
            event_history::event_history_supported(expression)
        }
        Some("countManaSymbolsInTriggeringSpell") => expression["symbol"]
            .as_str()
            .is_some_and(|symbol| matches!(symbol, "W" | "U" | "B" | "R" | "G")),
        Some("countObjects") => object_expression_supported(&expression["objects"]),
        Some("countPlaneswalkerTypes") => player_reference_supported(&expression["player"]),
        Some("countPlayerCounters") => {
            player_reference_supported(&expression["player"]) && expression["counter"].is_string()
        }
        // Every object on the stack: the bound of `any number of target spells`.
        Some("countStackObjects") => true,
        Some("countTurnsTaken") => singular_player_reference_supported(&expression["player"]),
        Some("counterCountOf") => {
            (matches!(
                value_kind(&expression["object"]),
                Some("self" | "abilitySource")
            ) || target_reference_supported(&expression["object"]))
                && expression["counter"].is_string()
        }
        Some("decisionResult") => expression["decisionId"].is_string(),
        Some("greatestManaValue") => {
            (matches!(
                value_kind(&expression["zone"]),
                Some("graveyard" | "hand" | "library")
            ) && player_reference_supported(&expression["zone"]["player"])
                || expression.get("zone").is_none()
                    && player_reference_supported(&expression["player"]))
                && card_filter_supported(&expression["where"])
        }
        Some("kickCount") => casting_cost::kick_count_supported(expression),
        Some("lifeGainedThisTurn" | "lifeLostThisTurn") => {
            player_reference_supported(&expression["player"])
        }
        Some("lifeTotal") => player_reference_supported(&expression["player"]),
        Some("manaPoolSize") => player_reference_supported(&expression["player"]),
        Some("manaPoolSymbolCount") => {
            player_reference_supported(&expression["player"])
                && matches!(
                    expression["symbol"].as_str(),
                    Some("W" | "U" | "B" | "R" | "G" | "C")
                )
        }
        Some("manaSpentToCast") => mana_payment::mana_spent_to_cast_supported(expression),
        Some("manaSpentToCastSource" | "colorsOfManaSpentToCastSource") => true,
        Some("manaValueOf") => {
            target_reference_supported(&expression["object"])
                || entry_observation::observed_object_reference_supported(&expression["object"])
                || (value_kind(&expression["object"]) == Some("boundObject")
                    && expression["object"]["binding"].is_string())
        }
        Some("maximumManaValue") => {
            object_expression_supported(&expression["collection"])
                && expression
                    .get("variableManaSymbolsEqual")
                    .is_none_or(|value| integer_value(value).is_some() || value.is_i64())
        }
        Some("minimum" | "maximum") => expression["operands"].as_array().is_some_and(|operands| {
            !operands.is_empty() && operands.iter().all(numeric_expression_supported)
        }),
        Some("negate") => numeric_expression_supported(&expression["operand"]),
        Some("opponentExtremum") => opponent_extremum::opponent_extremum_supported(expression),
        Some("powerOf" | "toughnessOf") => {
            matches!(
                value_kind(&expression["object"]),
                Some("self" | "abilitySource" | "candidate")
            ) || target_reference_supported(&expression["object"])
                || entry_observation::observed_object_reference_supported(&expression["object"])
        }
        Some("sourceCastXValue") => true,
        Some("sumEventValuesThisTurn") => {
            // The recorded field of each summed event kind: the mana value
            // of a cast spell, the amount of a damage record (CR 120.1),
            // optionally only of the damage the ability's source dealt.
            let summed = match (
                expression["eventKind"].as_str(),
                expression["detailField"].as_str(),
            ) {
                (Some("spellCast"), Some("manaValue")) => expression.get("sourceObject").is_none(),
                (Some("damageDealt"), Some("amount")) => expression
                    .get("sourceObject")
                    .is_none_or(|object| value_kind(object) == Some("self")),
                _ => false,
            };
            summed
                && player_reference_supported(&expression["player"])
                && expression
                    .get("excludeSource")
                    .is_none_or(Value::is_boolean)
        }
        Some("sumManaValues") => {
            matches!(
                value_kind(&expression["zone"]),
                Some("battlefield" | "graveyard" | "hand")
            ) && player_reference_supported(&expression["zone"]["player"])
                && card_filter_supported(&expression["where"])
        }
        Some("triggeringSpellManaValue" | "triggeringSpellManaSpent") => true,
        _ => false,
    }
}

/// The mana-symbol letters of a devotion's color list (CR 700.5a): a
/// non-empty list of distinct color names. `None` for an empty, repeated or
/// unknown color, so a malformed devotion is unsupported, not zero.
pub(in crate::engine) fn devotion_symbols(colors: &Value) -> Option<Vec<&'static str>> {
    let colors = colors.as_array().filter(|colors| !colors.is_empty())?;
    let mut symbols = Vec::with_capacity(colors.len());
    for color in colors {
        let symbol = match color.as_str()?.to_ascii_lowercase().as_str() {
            "white" => "W",
            "blue" => "U",
            "black" => "B",
            "red" => "R",
            "green" => "G",
            _ => return None,
        };
        if symbols.contains(&symbol) {
            return None;
        }
        symbols.push(symbol);
    }
    Some(symbols)
}
