use super::super::*;

pub(in crate::engine) fn declaration_shape_supported(rule: &Value) -> bool {
    let Some(declaration) = rule.get("declaration") else {
        return true;
    };
    if value_kind(declaration) != Some("castingDeclaration") {
        return false;
    }
    let decisions_supported = declaration["decisions"].as_array().is_none_or(|decisions| {
        decisions.iter().all(|decision| match value_kind(decision) {
            Some("chooseCreatureType") => {
                decision["id"].is_string()
                    && decision.get("condition").is_none_or(condition_supported)
                    && decision.get("options").is_none_or(|options| {
                        nominal_choices::creature_type_options(Some(options)).is_ok()
                    })
            }
            Some("chooseModes") => {
                let minimum = integer_value(&decision["minimum"]);
                // CR 700.2: `choose up to N` / `any number` allow zero modes;
                // the declaration enumerates the empty selection too.
                decision["id"].is_string()
                    && decision.get("allowRepeated").is_none_or(Value::is_boolean)
                    && (matches!(minimum, Some(value) if value >= 0)
                        || target_chooser::conditional_mode_minimum_supported(&decision["minimum"]))
                    && numeric_expression_supported(&decision["maximum"])
                    && integer_value(&decision["maximum"]).is_none_or(|maximum| {
                        maximum >= 1 && minimum.is_some_and(|minimum| maximum >= minimum)
                    })
                    && decision["options"].as_array().is_some_and(|options| {
                        !options.is_empty() && options.iter().all(Value::is_string)
                    })
                    // CR 700.2i: one positive pawprint weight per option and
                    // a positive budget, or no weighting at all.
                    && match decision.get("optionWeights") {
                        None => decision.get("maximumWeight").is_none(),
                        Some(weights) => {
                            weights.as_array().is_some_and(|weights| {
                                decision["options"]
                                    .as_array()
                                    .is_some_and(|options| options.len() == weights.len())
                                    && weights
                                        .iter()
                                        .all(|weight| weight.as_u64().is_some_and(|w| w >= 1))
                            }) && decision["maximumWeight"]
                                .as_u64()
                                .is_some_and(|budget| budget >= 1)
                        }
                    }
            }
            Some("chooseNumber") => {
                decision["id"].is_string()
                    && (matches!(
                        integer_value(&decision["minimum"]),
                        Some(minimum) if minimum >= 0
                    ) || integer_value(&decision["minimum"]).is_none()
                        && numeric_expression_supported(&decision["minimum"]))
                    && decision
                        .get("maximum")
                        .is_none_or(numeric_expression_supported)
            }
            Some("chooseObjects") => {
                decision["id"].is_string()
                    && chosen_object_costs::chosen_quantity_supported(&decision["quantity"])
                    && target_candidates_supported(&decision["candidates"])
                    && decision.get("condition").is_none_or(condition_supported)
            }
            Some("chooseOption") => {
                decision["id"].is_string()
                    && decision["options"].as_array().is_some_and(|options| {
                        options.len() >= 2 && options.iter().all(Value::is_string)
                    })
                    && decision.get("condition").is_none_or(condition_supported)
            }
            Some("chooseTargets") => {
                decision["id"].is_string()
                    && decision.get("condition").is_none_or(condition_supported)
                    && decision
                        .get("selectionConstraint")
                        .is_none_or(target_selection_constraint_supported)
                    && (integer_value(&decision["minimum"]).is_some_and(|minimum| minimum >= 0)
                        || integer_value(&decision["minimum"]).is_none()
                            && numeric_expression_supported(&decision["minimum"]))
                    && (integer_value(&decision["maximum"]).is_some_and(|maximum| {
                        maximum >= integer_value(&decision["minimum"]).unwrap_or(0)
                    }) || value_kind(&decision["maximum"]) == Some("decisionResult")
                        && decision["maximum"]["decisionId"].is_string()
                        || integer_value(&decision["maximum"]).is_none()
                            && numeric_expression_supported(&decision["maximum"]))
                    && target_candidates_supported(&decision["candidates"])
            }
            Some("divideQuantityAmongTargets") => {
                decision["id"].is_string()
                    && decision["targetsDecisionId"].is_string()
                    && numeric_expression_supported(&decision["quantity"])
                    && integer_value(&decision["minimumPerTarget"])
                        .is_some_and(|minimum| minimum >= 1)
            }
            _ => false,
        })
    });
    let additional_costs_supported = declaration["additionalCosts"]
        .as_array()
        .is_none_or(|costs| costs.iter().all(additional_cost_supported));
    // `distinctFrom` (CR 115.3) names earlier target slots of this same
    // declaration; anything else is refused, not ignored.
    let distinct_relations_supported =
        declaration["decisions"].as_array().is_none_or(|decisions| {
            decisions.iter().enumerate().all(|(index, decision)| {
                decision.get("distinctFrom").is_none_or(|slots| {
                    value_kind(decision) == Some("chooseTargets")
                        && slots.as_array().is_some_and(|slots| {
                            !slots.is_empty()
                                && slots.iter().all(|slot| {
                                    decisions[..index].iter().any(|earlier| {
                                        value_kind(earlier) == Some("chooseTargets")
                                            && earlier["id"].is_string()
                                            && earlier["id"] == *slot
                                    })
                                })
                        })
                })
            })
        });
    decisions_supported
        && distinct_relations_supported
        && additional_costs_supported
        && casting_payment_schema::declared_cost_reductions_supported(declaration)
}
