use super::super::*;

pub(in crate::engine) fn condition_supported(condition: &Value) -> bool {
    match value_kind(condition) {
        Some("bindingNotEmpty") => condition["binding"].is_string(),
        // `if both targets are still legal as this ability resolves` (CR
        // 608.2b): one declared target of the resolving object.
        Some("targetLegal") => condition["target"].is_string(),
        Some("compare") => {
            matches!(
                condition["operator"].as_str(),
                Some(">=" | ">" | "<=" | "<" | "==")
            ) && numeric_expression_supported(&condition["left"])
                && numeric_expression_supported(&condition["right"])
        }
        Some("controlsPermanent") => {
            card_filter_supported(&condition["where"])
                && condition.get("excludeSource").is_none_or(Value::is_boolean)
                && condition.get("excludeName").is_none_or(Value::is_string)
        }
        Some("decisionWas" | "costWasPaid") => {
            condition["decisionId"].is_string()
                && condition.get("required").is_none_or(Value::is_boolean)
                && condition
                    .get("value")
                    .is_none_or(|value| value.is_boolean())
        }
        Some("departedObjectMatches") => {
            event_history::departed_object_condition_supported(condition)
        }
        Some("hasEnduringStory" | "hasCityBlessing") => {
            player_reference_supported(&condition["player"])
        }
        Some("kickerCostWasPaid") => {
            value_kind(&condition["spell"]) == Some("self") && condition["cost"].is_string()
        }
        Some("manaSymbolsSpentToCastSource") => {
            condition["symbols"].as_array().is_some_and(|symbols| {
                !symbols.is_empty()
                    && symbols.iter().all(|symbol| {
                        symbol
                            .as_str()
                            .is_some_and(|symbol| matches!(symbol, "W" | "U" | "B" | "R" | "G"))
                    })
            })
        }
        Some("noManaSpentToCastTargetSpell") => target_reference_supported(&condition["spell"]),
        Some("not") => condition_supported(&condition["operand"]),
        Some("notYourTurn") => true,
        Some("objectIsAttacking") => target_reference_supported(&condition["object"]),
        Some("objectOnBattlefield") => {
            object_context::object_context_reference_supported(&condition["object"])
        }
        Some("or" | "and") => condition["operands"]
            .as_array()
            .is_some_and(|values| !values.is_empty() && values.iter().all(condition_supported)),
        Some("playerQuantifier") => player_quantifier::player_quantifier_supported(condition),
        Some("playersEqual") => {
            player_reference_supported(&condition["left"])
                && player_reference_supported(&condition["right"])
        }
        Some("selectionContains") => {
            value_kind(&condition["selection"]) == Some("decisionResult")
                && condition["selection"]["decisionId"].is_string()
                && condition["value"].is_string()
        }
        Some("selectionCountAtLeast") => {
            value_kind(&condition["selection"]) == Some("decisionResult")
                && condition["selection"]["decisionId"].is_string()
                && condition["value"].is_string()
                && integer_value(&condition["minimum"]).is_some_and(|minimum| minimum >= 1)
        }
        Some("selectionNotEmpty") => {
            value_kind(&condition["selection"]) == Some("decisionResult")
                && condition["selection"]["decisionId"].is_string()
        }
        Some("sourceFlagSet") => condition["flag"].is_string(),
        Some("sourceInZone") => matches!(condition["zone"].as_str(), Some("exile" | "battlefield")),
        Some("sourceIsCreature") => true,
        Some("sourceIsModified") => true,
        Some("sourceIsSuspended") => true,
        Some("sourceOnBattlefield") => true,
        Some("triggeringSpellManaSourceMatches") => card_filter_supported(&condition["where"]),
        Some("wasCast") => value_kind(&condition["object"]) == Some("self"),
        Some("wasCastFromHand") => value_kind(&condition["object"]) == Some("self"),
        Some("wasCastWithAlternativeCost") => condition["mode"].is_string(),
        Some("wasKicked") => value_kind(&condition["spell"]) == Some("self"),
        Some(cast_events::CAST_DURING_MAIN_PHASE_FLAG) => {
            value_kind(&condition["object"]) == Some("self")
        }
        Some("classLevelIs") => {
            matches!(
                value_kind(&condition["object"]),
                Some("self" | "abilitySource")
            ) && integer_value(&condition["value"]).is_some_and(|level| (1..=3).contains(&level))
        }
        Some("completedDungeon") => {
            player_reference_supported(&condition["player"])
                && condition.get("name").is_none_or(Value::is_string)
        }
        Some("controlledCreatureAttackingAlone") => {
            player_reference_supported(&condition["player"])
        }
        Some("controllerIsBeingAttacked") => true,
        Some("delirium") => player_reference_supported(&condition["player"]),
        Some("duringControllerMainPhase") => player_reference_supported(&condition["player"]),
        Some("duringControllerTurn") => player_reference_supported(&condition["player"]),
        Some("duringSteps") => activated_rule_execution::during_steps_supported(condition),
        Some("hasCardType") => {
            matches!(
                value_kind(&condition["object"]),
                Some("self" | "abilitySource")
            ) && condition["value"].is_string()
        }
        Some("isAttacking") => {
            matches!(
                value_kind(&condition["object"]),
                Some("self" | "abilitySource")
            )
        }
        Some("isPrepared") => matches!(
            value_kind(&condition["object"]),
            Some("self" | "abilitySource")
        ),
        Some("isTapped" | "isBlocking") => {
            matches!(
                value_kind(&condition["object"]),
                Some("self" | "abilitySource")
            )
        }
        Some("objectMatchesFilter") => {
            object_condition::object_condition_reference_supported(&condition["object"])
                && object_condition::object_condition_filter_supported(&condition["where"])
        }
        Some("sorceryTiming" | "ninjutsuTiming") => true,
        Some("sourceAttackingAlone") => true,
        Some("sourceNeedsEcho") => true,
        Some("targetsShareCreatureType") => condition["targets"]
            .as_array()
            .is_some_and(|targets| targets.len() == 2 && targets.iter().all(Value::is_string)),
        Some("wasCastFromZone") => {
            value_kind(&condition["object"]) == Some("self")
                && matches!(
                    condition["zone"].as_str(),
                    Some("graveyard" | "hand" | "exile" | "commandZone")
                )
        }
        Some(kind) if state_condition_atoms::owns(kind) => {
            state_condition_atoms::supported(condition)
        }
        _ => false,
    }
}

pub(in crate::engine) fn attack_defender_predicate_supported(predicate: &Value) -> bool {
    match value_kind(predicate) {
        Some("permanent") => {
            player_reference_supported(&predicate["controller"])
                && card_filter_supported(&predicate["where"])
        }
        Some("player") => player_reference_supported(&predicate["player"]),
        Some("union") => predicate["operands"].as_array().is_some_and(|operands| {
            !operands.is_empty() && operands.iter().all(attack_defender_predicate_supported)
        }),
        _ => false,
    }
}
