use super::super::*;

pub(in crate::engine) fn replacement_operation_supported(operation: &Value) -> bool {
    match value_kind(operation) {
        Some("setEnteringState") => operation["tapped"].is_boolean(),
        Some("setEnteringFlag") => operation["flag"].is_string(),
        Some("setBasicLandType") => {
            value_kind(&operation["object"]) == Some("self") && operation["decisionId"].is_string()
        }
        Some("setPrepared") => operation["value"].is_boolean(),
        Some("putEnteringCounters") => {
            operation["counter"].is_string()
                && (numeric_expression_supported(&operation["count"])
                    || value_kind(&operation["count"]) == Some("decisionResult")
                        && operation["count"]["decisionId"].is_string())
        }
        Some("storeDecision") => operation["decisionId"].is_string(),
        Some("applyRiotChoice") => operation["decisionId"].is_string(),
        Some("grantEnteringKeywords") => {
            entering_keywords::grant_entering_keywords_supported(operation)
        }
        Some("grantEnteringAbilities") => {
            entering_keywords::grant_entering_abilities_supported(operation)
        }
        Some("discardChosenCardOrReplaceEntry") => {
            operation["decisionId"].is_string()
                && operation["destination"].as_str() == Some("graveyard")
        }
        Some("putEnteringCountersForChosenType") => {
            operation["counter"].is_string() && operation["decisionId"].is_string()
        }
        Some("copyEnteringGraveyardCard") => {
            operation["decisionId"].is_string()
                && operation["name"].is_string()
                && integer_value(&operation["basePower"]).is_some()
                && integer_value(&operation["baseToughness"]).is_some()
                && operation["addTypes"]
                    .as_array()
                    .is_some_and(|types| !types.is_empty() && types.iter().all(Value::is_string))
                && operation["exileChosenCard"].is_boolean()
        }
        Some("copyEnteringPermanent") => {
            operation["decisionId"].is_string()
                && operation["tapped"].is_boolean()
                && operation
                    .get("removeLegendary")
                    .is_none_or(Value::is_boolean)
                && operation.get("retainName").is_none_or(Value::is_boolean)
                && operation.get("copyCounters").is_none_or(Value::is_boolean)
                && operation.get("grantKeywords").is_none_or(|keywords| {
                    keywords.as_array().is_some_and(|keywords| {
                        keywords.iter().all(|keyword| {
                            keyword.as_str().is_some_and(|kind| {
                                keyword_kind_supported(&json!({ "kind": kind }))
                            })
                        })
                    })
                })
        }
        Some("copyEnteringEquipment") => true,
        Some("conditional") => {
            condition_supported(&operation["condition"])
                && operation["then"].as_array().is_some_and(|operations| {
                    operations.iter().all(replacement_operation_supported)
                })
                && operation["else"]
                    .as_array()
                    .is_none_or(|operations| operations.iter().all(replacement_operation_supported))
        }
        _ => false,
    }
}

pub(in crate::engine) fn replacement_rule_supported(rule: &Value) -> bool {
    value_kind(rule) == Some("replacementEffect")
        && value_kind(&rule["event"]) == Some("wouldEnterBattlefield")
        && rule.get("condition").is_none_or(condition_supported)
        && nominal_choices::validate_entry_creature_choice_scope(rule).is_ok()
        && rule["decisions"].as_array().is_none_or(|decisions| {
            decisions.iter().all(|decision| {
                decision["id"].is_string()
                    && match value_kind(decision) {
                        Some("chooseWhetherToPay") => {
                            value_kind(&decision["cost"]) == Some("payLife")
                                && integer_value(&decision["cost"]["amount"]).is_some()
                        }
                        Some("chooseBasicLandType") => {
                            decision["options"].as_array().is_some_and(|options| {
                                options
                                    == &[
                                        json!("Plains"),
                                        json!("Island"),
                                        json!("Swamp"),
                                        json!("Mountain"),
                                        json!("Forest"),
                                    ]
                            })
                        }
                        Some("chooseCreatureType") => {
                            decision.get("options").is_none_or(|options| {
                                nominal_choices::creature_type_options(Some(options)).is_ok()
                            })
                        }
                        Some("chooseCardType") => {
                            decision["options"].as_array().is_some_and(|options| {
                                !options.is_empty() && options.iter().all(Value::is_string)
                            })
                        }
                        Some("chooseOpponentHand" | "chooseWhether") => true,
                        Some("chooseOption") => {
                            decision["options"].as_array().is_some_and(|options| {
                                options.len() >= 2 && options.iter().all(Value::is_string)
                            })
                        }
                        Some("chooseCardName") => card_filter_supported(&decision["where"]),
                        Some("chooseColor") => {
                            decision["options"].as_array().is_some_and(|options| {
                                !options.is_empty()
                                    && options.iter().all(|option| {
                                        option.as_str().is_some_and(|color| {
                                            matches!(color, "W" | "U" | "B" | "R" | "G")
                                        })
                                    })
                            })
                        }
                        Some("chooseUntappedLands") => {
                            integer_value(&decision["minimum"]).is_some_and(|minimum| minimum >= 0)
                                && integer_value(&decision["maximum"])
                                    .is_some_and(|maximum| maximum >= 0)
                        }
                        Some("chooseBattlefieldCreature") => {
                            decision["optional"].as_bool().is_some()
                        }
                        Some("chooseBattlefieldPermanent") => {
                            decision["optional"].as_bool().is_some()
                                && card_filter_supported(&decision["where"])
                                && decision
                                    .get("controlledByEnteringController")
                                    .is_none_or(Value::is_boolean)
                        }
                        Some("chooseGraveyardCard") => {
                            decision["optional"].as_bool().is_some()
                                && card_filter_supported(&decision["where"])
                        }
                        Some("chooseCardForReplacement") => {
                            card_filter_supported(&decision["where"])
                                && integer_value(&decision["minimum"])
                                    .is_some_and(|minimum| minimum == 0)
                                && integer_value(&decision["maximum"])
                                    .is_some_and(|maximum| maximum == 1)
                        }
                        Some("chooseRevealCard") => {
                            card_filter_supported(&decision["where"])
                                && integer_value(&decision["minimum"])
                                    .is_some_and(|minimum| minimum == 0)
                                && integer_value(&decision["maximum"])
                                    .is_some_and(|maximum| maximum == 1)
                        }
                        Some("chooseBehold") => card_filter_supported(&decision["where"]),
                        _ => false,
                    }
            })
        })
        && rule["replacement"].as_array().is_some_and(|operations| {
            !operations.is_empty() && operations.iter().all(replacement_operation_supported)
        })
}
