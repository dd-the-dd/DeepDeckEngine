use super::super::*;

pub(in crate::engine) fn replacement_operation_supported(operation: &Value) -> bool {
    match value_kind(operation) {
        Some("applyRiotChoice") => operation["decisionId"].is_string(),
        Some("conditional") => {
            condition_supported(&operation["condition"])
                && operation["then"].as_array().is_some_and(|operations| {
                    operations.iter().all(replacement_operation_supported)
                })
                && operation["else"]
                    .as_array()
                    .is_none_or(|operations| operations.iter().all(replacement_operation_supported))
        }
        Some("copyEnteringEquipment") => true,
        // CR 707.2, 707.9b: a graveyard card's copiable values, with the
        // stated exceptions: a name, literal base power and toughness (both
        // or neither), added subtypes and keywords; each is optional.
        Some("copyEnteringGraveyardCard") => {
            operation["decisionId"].is_string()
                && operation.get("name").is_none_or(Value::is_string)
                && (operation.get("basePower").is_some()
                    == operation.get("baseToughness").is_some())
                && operation
                    .get("basePower")
                    .is_none_or(|value| integer_value(value).is_some())
                && operation
                    .get("baseToughness")
                    .is_none_or(|value| integer_value(value).is_some())
                && operation.get("addTypes").is_none_or(|types| {
                    types.as_array().is_some_and(|types| {
                        !types.is_empty() && types.iter().all(Value::is_string)
                    })
                })
                && operation
                    .get("exileChosenCard")
                    .is_none_or(Value::is_boolean)
                && operation.get("tapped").is_none_or(Value::is_boolean)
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
        Some("copyEnteringPermanent") => {
            operation["decisionId"].is_string()
                && operation["tapped"].is_boolean()
                && operation
                    .get("removeLegendary")
                    .is_none_or(Value::is_boolean)
                && operation.get("retainName").is_none_or(Value::is_boolean)
                && operation.get("copyCounters").is_none_or(Value::is_boolean)
                // CR 614.12: the counters the copy enters with, each for a
                // copy with the stated characteristics.
                && operation.get("counters").is_none_or(|counters| {
                    counters.as_array().is_some_and(|counters| {
                        !counters.is_empty()
                            && counters.iter().all(|counter| {
                                counter["counter"].is_string()
                                    && numeric_expression_supported(&counter["count"])
                                    && counter.get("where").is_none_or(card_filter_supported)
                            })
                    })
                })
                // CR 707.9b: the shared copiable-value exception list.
                && operation.get("except").is_none_or(|exceptions| {
                    exceptions.as_array().is_some_and(|exceptions| {
                        !exceptions.is_empty()
                            && exceptions
                                .iter()
                                .all(super::super::validation::copy_exception_supported)
                    })
                })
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
        // CR 603.12: the reflexive ability an optional entry choice creates.
        // It declares nothing; `eventCards` names the decision whose chosen
        // cards are the cards of its event (`triggeringCard`).
        Some("createReflexiveTrigger") => {
            value_kind(&operation["source"]) == Some("self")
                // The entering permanent's controller (CR 603.3a).
                && value_kind(&operation["controller"]) == Some("controllerOf")
                && value_kind(&operation["controller"]["object"]) == Some("self")
                && operation.get("ability").is_some_and(|ability| {
                    triggered_rule_supported(ability)
                        && ability["declaration"]["decisions"]
                            .as_array()
                            .is_none_or(Vec::is_empty)
                })
                && operation.get("eventCards").is_none_or(|cards| {
                    value_kind(cards) == Some("decisionResult") && cards["decisionId"].is_string()
                })
        }
        Some("discardChosenCardOrReplaceEntry") => {
            operation["decisionId"].is_string()
                && operation["destination"].as_str() == Some("graveyard")
        }
        Some("discardEntryChoices" | "revealEntryChoices" | "sacrificeEntryChoices") => {
            entering_keywords::entry_counted_action_supported(operation)
        }
        Some("grantEnteringAbilities") => {
            entering_keywords::grant_entering_abilities_supported(operation)
        }
        Some("grantEnteringKeywords") => {
            entering_keywords::grant_entering_keywords_supported(operation)
        }
        Some("putEnteringCounters") => {
            operation["counter"].is_string()
                && (numeric_expression_supported(&operation["count"])
                    || value_kind(&operation["count"]) == Some("decisionResult")
                        && operation["count"]["decisionId"].is_string())
        }
        Some("putEnteringCountersForChosenType") => {
            operation["counter"].is_string() && operation["decisionId"].is_string()
        }
        // CR 614.1c, 614.12: the entry is replaced by the owner's graveyard.
        Some("replaceEntryDestination") => operation["destination"].as_str() == Some("graveyard"),
        Some("setBasicLandType") => {
            value_kind(&operation["object"]) == Some("self") && operation["decisionId"].is_string()
        }
        Some("setEnteringFlag") => operation["flag"].is_string(),
        Some("setEnteringState") => operation["tapped"].is_boolean(),
        Some("setPrepared") => operation["value"].is_boolean(),
        Some("storeDecision") => operation["decisionId"].is_string(),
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
                        Some("chooseBehold") => card_filter_supported(&decision["where"]),
                        Some("chooseCardForReplacement") => {
                            card_filter_supported(&decision["where"])
                                && integer_value(&decision["minimum"])
                                    .is_some_and(|minimum| minimum == 0)
                                && integer_value(&decision["maximum"])
                                    .is_some_and(|maximum| maximum == 1)
                        }
                        Some("chooseCardName") => card_filter_supported(&decision["where"]),
                        Some("chooseCardType") => {
                            decision["options"].as_array().is_some_and(|options| {
                                !options.is_empty() && options.iter().all(Value::is_string)
                            })
                        }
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
                        Some("chooseCreatureType") => {
                            decision.get("options").is_none_or(|options| {
                                nominal_choices::creature_type_options(Some(options)).is_ok()
                            })
                        }
                        Some("chooseGraveyardCard") => {
                            decision["optional"].as_bool().is_some()
                                && card_filter_supported(&decision["where"])
                                && decision
                                    .get("graveyardOf")
                                    .is_none_or(|holder| holder == "enteringController")
                        }
                        Some("chooseOpponentHand" | "chooseWhether") => true,
                        Some("chooseEntryPlayer" | "chooseEntryNumber") => {
                            entry_player_number::decision_supported(decision)
                        }
                        Some("chooseOption") => {
                            decision["options"].as_array().is_some_and(|options| {
                                options.len() >= 2 && options.iter().all(Value::is_string)
                            })
                        }
                        Some("chooseRevealCard") => {
                            card_filter_supported(&decision["where"])
                                && integer_value(&decision["minimum"])
                                    .is_some_and(|minimum| minimum == 0)
                                && integer_value(&decision["maximum"])
                                    .is_some_and(|maximum| maximum == 1)
                        }
                        Some("chooseEntryObjects") => {
                            entering_keywords::choose_entry_objects_supported(decision)
                        }
                        Some("chooseUntappedLands") => {
                            integer_value(&decision["minimum"]).is_some_and(|minimum| minimum >= 0)
                                && integer_value(&decision["maximum"])
                                    .is_some_and(|maximum| maximum >= 0)
                        }
                        Some("chooseWhetherToPay") => {
                            value_kind(&decision["cost"]) == Some("payLife")
                                && integer_value(&decision["cost"]["amount"]).is_some()
                        }
                        // CR 614.1c, 614.12: the shared resolution cost paid
                        // instead of entering; `optional` offers a decline.
                        Some("payEntryCost") => {
                            crate::engine::resolution_costs::cost_program_supported(
                                &decision["cost"],
                            ) && decision["optional"].is_boolean()
                        }
                        _ => false,
                    }
            })
        })
        && rule["replacement"].as_array().is_some_and(|operations| {
            !operations.is_empty() && operations.iter().all(replacement_operation_supported)
        })
}
