//! Legal activations of permanents' activated abilities.

use super::super::super::*;

impl GameEngine {
    /// Activates activated abilities of permanents the player may activate.
    pub(super) fn push_permanent_activation_actions(
        &self,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        player: &EnginePlayer,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
        let activatable_permanents = self
            .state
            .players
            .iter()
            .flat_map(|candidate_player| candidate_player.battlefield.iter())
            .filter(|permanent| {
                action_selection_frame::source_open(self, &permanent.instance_id)
                    && !permanent.flags.get("phasedOut").copied().unwrap_or(false)
            })
            .filter(|permanent| {
                permanent.controller == player.id
                    || self.effective_rules(permanent).iter().any(|rule| {
                        value_kind(rule) == Some("activatedAbility")
                            && rule["anyPlayerMayActivate"].as_bool() == Some(true)
                    })
            })
            .cloned()
            .collect::<Vec<_>>();
        for permanent in &activatable_permanents {
            if self.player_activations_prohibited(&player.id) {
                continue;
            }
            if self.activation_prohibited(permanent, false) {
                continue;
            }
            let printed_rule_count = permanent.definition.printed_rules().len();
            // Printed indices address the printed layer; granted abilities
            // follow it in grant order (see `granted_activated_abilities`).
            let ability_rules = self
                .effective_rules(permanent)
                .printed()
                .map(|(index, rule)| (index, rule.clone(), false))
                .chain(
                    self.granted_activated_abilities(permanent)
                        .into_iter()
                        .enumerate()
                        .map(|(index, rule)| (printed_rule_count + index, rule, true)),
                )
                .collect::<Vec<_>>();
            // Once a permanent has gained an activated ability, each of its
            // activations names what it does, so a printed `{T}:` and a
            // gained `{T}:` never read alike.
            let gained_activation = ability_rules.iter().any(|(_, rule, granted)| {
                value_kind(rule) == Some("activatedAbility") && (*granted || rule_was_gained(rule))
            });
            for (rule_index, rule, granted) in ability_rules {
                if !activated_rule_supported(&rule)
                    || !activated_rule_usable_from_zone(&rule, "battlefield")
                    || !self.rule_active_for_source(permanent, &rule)
                    || self.activation_limit_reached(permanent, &rule, rule_index)
                    || self.ability_class_activation_prohibited(&rule)
                    || rule.get("activationCondition").is_some_and(|condition| {
                        value_kind(condition) != Some("targetsShareCreatureType")
                            && !self.rule_sorcery_timing_waived(permanent, &rule, &player.id)
                            && !self.condition_value_with_source(
                                condition,
                                &player.id,
                                &BTreeMap::new(),
                                Some(permanent),
                            )
                    })
                {
                    continue;
                }
                let Some(mut declarations) = session.declarations_for_activated_rule(
                    &rule,
                    &player.id,
                    &permanent.instance_id,
                )?
                else {
                    continue;
                };
                if let Some(cost) =
                    rule["costs"].as_array().into_iter().flatten().find(|cost| {
                        value_kind(cost) == Some("removeCountersFromControlledPermanents")
                    })
                {
                    let required = integer_value(&cost["count"])
                        .and_then(|count| usize::try_from(count).ok())
                        .unwrap_or(0);
                    // One unit per removable counter: holder, kind, ordinal.
                    let only_source = value_kind(&cost["permanent"]) == Some("self");
                    let other_than_source = cost["excludeSource"].as_bool() == Some(true);
                    let mut counter_units = Vec::new();
                    for candidate in player.battlefield.iter().filter(|candidate| {
                        candidate.controller == player.id
                            && !(other_than_source
                                && candidate.instance_id == permanent.instance_id)
                            && if only_source {
                                candidate.instance_id == permanent.instance_id
                            } else {
                                self.permanent_matches_effective_filter(candidate, &cost["where"])
                            }
                    }) {
                        for (kind, available) in &candidate.counters {
                            if cost["counter"]
                                .as_str()
                                .is_some_and(|counter| counter != kind)
                            {
                                continue;
                            }
                            for ordinal in 0..*available {
                                counter_units.push(format!(
                                    "{}\u{1f}{kind}\u{1f}{ordinal}",
                                    candidate.instance_id
                                ));
                            }
                        }
                    }
                    // Units of one holder and kind are interchangeable: keep
                    // each distinct distribution once.
                    let mut distributions = BTreeSet::new();
                    for selection in Self::resolution_selections(
                        &counter_units,
                        required,
                        MAX_DECLARATION_OPTIONS,
                    ) {
                        let mut counts = BTreeMap::<(String, String), i32>::new();
                        for unit in selection {
                            let mut parts = unit.split('\u{1f}');
                            let instance_id = parts.next().unwrap_or_default().to_string();
                            let kind = parts.next().unwrap_or_default().to_string();
                            *counts.entry((instance_id, kind)).or_default() += 1;
                        }
                        distributions.insert(counts);
                    }
                    declarations = declarations
                        .into_iter()
                        .flat_map(|declaration| {
                            distributions.iter().map(move |counts| {
                                let mut expanded = declaration.clone();
                                expanded.decisions.insert(
                                    "activatedCounterRemoval".to_string(),
                                    Value::Array(
                                        counts
                                            .iter()
                                            .map(|((card_instance_id, counter), count)| {
                                                json!({
                                                    "cardInstanceId": card_instance_id,
                                                    "count": count,
                                                    "counter": counter,
                                                })
                                            })
                                            .collect(),
                                    ),
                                );
                                expanded
                            })
                        })
                        .take(MAX_DECLARATION_OPTIONS)
                        .collect();
                    if declarations.is_empty() {
                        continue;
                    }
                }
                if rule["costs"].as_array().into_iter().flatten().any(|cost| {
                    value_kind(cost) == Some("payLoyalty")
                        && minus_announced_decision(&cost["amount"]) == Some("xValue")
                }) {
                    let maximum = permanent
                        .counters
                        .get("loyalty")
                        .copied()
                        .unwrap_or(0)
                        .max(0);
                    declarations = declarations
                        .into_iter()
                        .flat_map(|declaration| {
                            action_selection_frame::open_numbers(
                                self,
                                &permanent.definition,
                                "xValue",
                                0,
                                maximum,
                            )
                            .map(move |x_value| {
                                let mut expanded = declaration.clone();
                                expanded
                                    .decisions
                                    .insert("xValue".to_string(), Value::from(x_value));
                                expanded
                            })
                        })
                        .take(MAX_DECLARATION_OPTIONS)
                        .collect();
                }
                if let Some(minimum) = rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|cost| value_kind(cost) == Some("exileHistoricManaValue"))
                    .and_then(|cost| integer_value(&cost["minimum"]))
                {
                    let historic_ids = player
                        .graveyard
                        .iter()
                        .filter(|card| {
                            matches_card_filter(&card.definition, &json!({ "kind": "historic" }))
                        })
                        .map(|card| card.instance_id.clone())
                        .collect::<Vec<_>>();
                    let mut selections = Vec::new();
                    for count in 1..=historic_ids.len() {
                        for selection in Self::resolution_selections(&historic_ids, count, 4096) {
                            let total = selection
                                .iter()
                                .filter_map(|instance_id| {
                                    player
                                        .graveyard
                                        .iter()
                                        .find(|card| card.instance_id == *instance_id)
                                })
                                .map(|card| mana_value(&card.definition))
                                .sum::<i32>();
                            if total >= minimum {
                                selections.push(selection);
                                if selections.len() >= MAX_DECLARATION_OPTIONS {
                                    break;
                                }
                            }
                        }
                        if selections.len() >= MAX_DECLARATION_OPTIONS {
                            break;
                        }
                    }
                    declarations = declarations
                        .into_iter()
                        .flat_map(|declaration| {
                            selections.iter().map(move |selection| {
                                let mut expanded = declaration.clone();
                                expanded.decisions.insert(
                                    "historicExileCost".to_string(),
                                    Value::Array(
                                        selection.iter().cloned().map(Value::String).collect(),
                                    ),
                                );
                                expanded
                            })
                        })
                        .collect();
                    if declarations.is_empty() {
                        continue;
                    }
                }
                // CR 701.59a, 701.61a: collect evidence and forage costs.
                if !self.expand_keyword_action_activation_costs(
                    player_index,
                    &rule,
                    &mut declarations,
                ) {
                    continue;
                }
                if let Some(cost) = rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|cost| value_kind(cost) == Some("exileTopMatchingGraveyardCard"))
                    && !player
                        .graveyard
                        .iter()
                        .rev()
                        .any(|card| matches_card_filter(&card.definition, &cost["where"]))
                {
                    continue;
                }
                let has_tap_cost = rule["costs"].as_array().into_iter().flatten().any(|cost| {
                    value_kind(cost) == Some("tap")
                        && matches!(value_kind(&cost["object"]), Some("self" | "abilitySource"))
                });
                if has_tap_cost && self.permanent_cannot_pay_tap_symbol(permanent) {
                    continue;
                }
                // CR 107.6: `{Q}` needs the source tapped.
                let has_untap_cost = rule["costs"].as_array().into_iter().flatten().any(|cost| {
                    value_kind(cost) == Some("untap")
                        && matches!(value_kind(&cost["object"]), Some("self" | "abilitySource"))
                });
                if has_untap_cost
                    && (self.permanent_cannot_pay_untap_symbol(permanent)
                        || self.static_untap_prohibited(permanent)
                        || permanent.counters.get("stun").copied().unwrap_or(0) > 0)
                {
                    continue;
                }
                let life_cost = rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|cost| value_kind(cost) == Some("payLife"))
                    .filter_map(|cost| {
                        self.numeric_expression_with_source(
                            &cost["amount"],
                            &player.id,
                            Some(permanent),
                        )
                    })
                    .sum::<i32>();
                if player.life < life_cost {
                    continue;
                }
                let loyalty_change = rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|cost| value_kind(cost) == Some("payLoyalty"))
                    .filter_map(|cost| integer_value(&cost["amount"]))
                    .sum::<i32>();
                if loyalty_change < 0
                    && permanent.counters.get("loyalty").copied().unwrap_or(0) < -loyalty_change
                {
                    continue;
                }
                let can_remove_counters = rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|cost| value_kind(cost) == Some("removeCounters"))
                    .all(|cost| Self::remove_counter_cost_has_option(permanent, cost));
                if !can_remove_counters {
                    continue;
                }
                for (declaration_index, declaration) in declarations.into_iter().enumerate() {
                    if !action_selection_frame::declaration_open(
                        self,
                        &declaration.decisions,
                        &declaration.targets,
                    ) {
                        continue;
                    }
                    if !self.activated_nonmana_costs_are_payable(
                        &rule,
                        &player.id,
                        &permanent.instance_id,
                        &declaration.targets,
                    ) {
                        continue;
                    }
                    let loyalty_change = rule["costs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|cost| value_kind(cost) == Some("payLoyalty"))
                        .filter_map(|cost| {
                            integer_value(&cost["amount"]).or_else(|| {
                                minus_announced_decision(&cost["amount"])
                                    .and_then(|id| declaration.decisions.get(id))
                                    .and_then(Value::as_i64)
                                    .and_then(|value| i32::try_from(value).ok())
                                    .map(|value| -value)
                            })
                        })
                        .sum::<i32>();
                    if loyalty_change < 0
                        && permanent.counters.get("loyalty").copied().unwrap_or(0) < -loyalty_change
                    {
                        continue;
                    }
                    let selected_remove_counter_costs_are_payable = rule["costs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|cost| value_kind(cost) == Some("removeCounters"))
                        .all(|cost| {
                            Self::remove_counter_cost_is_payable(
                                permanent,
                                cost,
                                &declaration.decisions,
                            )
                        });
                    if !selected_remove_counter_costs_are_payable {
                        continue;
                    }
                    let selected_tap_costs_are_payable = rule["costs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|cost| {
                            value_kind(cost) == Some("tap")
                                && value_kind(&cost["object"]) == Some("chosenTarget")
                        })
                        .all(|cost| {
                            cost["object"]["id"]
                                .as_str()
                                .and_then(|target_id| declaration.targets.get(target_id))
                                .and_then(|target| match target {
                                    TargetRef::Permanent { instance_id } => {
                                        self.permanent_position(instance_id)
                                    }
                                    _ => None,
                                })
                                .is_some_and(|(target_player, target_index)| {
                                    let candidate = &self.state.players[target_player].battlefield
                                        [target_index];
                                    candidate.controller == player.id && !candidate.tapped
                                })
                        });
                    if !selected_tap_costs_are_payable {
                        continue;
                    }
                    if rule.get("activationCondition").is_some_and(|condition| {
                        !self.rule_sorcery_timing_waived(permanent, &rule, &player.id)
                            && !self.condition_value_with_source(
                                condition,
                                &player.id,
                                &declaration.decisions,
                                Some(permanent),
                            )
                    }) {
                        continue;
                    }
                    let mut mana_costs = rule["costs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|cost| value_kind(cost) == Some("payMana"))
                        .filter_map(|cost| {
                            let x_value = declaration
                                .decisions
                                .get("xValue")
                                .and_then(Value::as_i64)
                                .unwrap_or(0)
                                .max(0);
                            cost["manaCost"].as_str().map(|mana_cost| {
                                mana_spending_policy::bind_activation_mana_cost_x(
                                    &rule,
                                    mana_cost,
                                    Some(x_value),
                                )
                                .unwrap_or_else(|| {
                                    mana_cost.replace("{X}", &format!("{{{x_value}}}"))
                                })
                            })
                        })
                        .collect::<Vec<_>>();
                    mana_costs.extend(
                        self.additional_activation_mana_costs(permanent, &player.id, false),
                    );
                    if let Some(reduction) = rule
                        .get("manaCostReduction")
                        .and_then(|expression| {
                            // The amount reads its source (`other`, its counters).
                            self.numeric_expression_with_source_and_decisions(
                                expression,
                                &player.id,
                                Some(permanent),
                                &declaration.decisions,
                            )
                        })
                        .filter(|reduction| *reduction > 0)
                        && let Some(first_cost) = mana_costs.first_mut()
                    {
                        *first_cost = reduce_generic_mana_cost(first_cost, reduction);
                    }
                    for modifier in rule["activationCostModifiers"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|modifier| {
                            modifier.get("condition").is_none_or(|condition| {
                                self.condition_value_with_source(
                                    condition,
                                    &player.id,
                                    &declaration.decisions,
                                    Some(permanent),
                                )
                            }) && modifier.get("targetCondition").is_none_or(|condition| {
                                let Some(decision_id) = condition["decisionId"].as_str() else {
                                    return false;
                                };
                                declaration.targets.iter().any(|(target_id, target)| {
                                    (target_id == decision_id
                                        || target_id.starts_with(&format!("{decision_id}:")))
                                        && match target {
                                            TargetRef::Permanent { instance_id } => self
                                                .permanent_position(instance_id)
                                                .is_some_and(|(player_index, card_index)| {
                                                    self.permanent_matches_effective_filter(
                                                        &self.state.players[player_index]
                                                            .battlefield[card_index],
                                                        &condition["where"],
                                                    )
                                                }),
                                            TargetRef::Card { instance_id } => self
                                                .card_outside_battlefield(instance_id)
                                                .is_some_and(|card| {
                                                    matches_card_filter(
                                                        &card.definition,
                                                        &condition["where"],
                                                    )
                                                }),
                                            TargetRef::Player { .. }
                                            | TargetRef::StackObject { .. } => false,
                                        }
                                })
                            })
                        })
                    {
                        let Some(first_cost) = mana_costs.first_mut() else {
                            continue;
                        };
                        if value_kind(&modifier["amount"]) == Some("manaCostOf") {
                            *first_cost = reduce_mana_cost_by_mana_cost(
                                first_cost,
                                &permanent.definition.mana_cost,
                            );
                        } else if let Some(reduction) =
                            self.numeric_expression(&modifier["amount"], &player.id)
                        {
                            *first_cost = reduce_generic_mana_cost(first_cost, reduction);
                        }
                    }
                    let activation_reduction = self.activation_class_modifier_amount(
                        "reduceActivationCost",
                        permanent,
                        &rule,
                    );
                    if activation_reduction > 0
                        && let Some(first_cost) = mana_costs.first_mut()
                    {
                        *first_cost = reduce_generic_mana_cost(first_cost, activation_reduction);
                    }
                    self.adjust_activation_mana_costs(
                        &mut mana_costs,
                        &casting_cost::ActivationCostSubject {
                            activator: &player.id,
                            source: permanent,
                            on_battlefield: true,
                            class: casting_cost::activation_rule_class(&rule, loyalty_change != 0),
                            targets: &declaration.targets,
                        },
                    );
                    if loyalty_change != 0 && has_card_type(&permanent.definition, "Planeswalker") {
                        let loyalty_tax = self
                            .shared_battlefield_static_modifiers()
                            .iter()
                            .filter(|(source, modifier)| {
                                source.controller != player.id
                                    && value_kind(modifier)
                                        == Some("increaseOpponentPlaneswalkerLoyaltyActivationCost")
                            })
                            .filter_map(|(_, modifier)| integer_value(&modifier["amount"]))
                            .sum::<i32>();
                        if loyalty_tax > 0 {
                            mana_costs.push(format!("{{{loyalty_tax}}}"));
                        }
                    }
                    if type_line_contains(&permanent.definition.type_line, "Equipment") {
                        let reduction = self.targeting_cost_reduction(
                            &player.id,
                            "reduceEquipmentTargetingActivation",
                            &declaration.targets,
                            Some("activated"),
                        );
                        if reduction > 0
                            && let Some(first_cost) = mana_costs.first_mut()
                        {
                            *first_cost = reduce_generic_mana_cost(first_cost, reduction);
                        }
                    }
                    let waterbend_amount = rule["costs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|cost| value_kind(cost) == Some("payWaterbend"))
                        .filter_map(|cost| {
                            integer_value(&cost["amount"]).or_else(|| {
                                (value_kind(&cost["amount"]) == Some("decisionResult"))
                                    .then(|| {
                                        declaration
                                            .decisions
                                            .get("xValue")
                                            .and_then(Value::as_i64)
                                            .and_then(|value| i32::try_from(value).ok())
                                    })
                                    .flatten()
                            })
                        })
                        .sum::<i32>()
                        .max(0) as usize;
                    let sacrifice_target_ids = Self::activated_cost_target_ids(&rule);
                    let mut excluded_sources = sacrifice_target_ids
                        .iter()
                        .filter_map(|target_id| declaration.targets.get(target_id))
                        .filter_map(|target| match target {
                            TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                            _ => None,
                        })
                        .collect::<BTreeSet<_>>();
                    if has_tap_cost {
                        excluded_sources.insert(permanent.instance_id.clone());
                    }
                    let waterbend_sources = player
                        .battlefield
                        .iter()
                        .filter(|candidate| {
                            candidate.controller == player.id
                                && !candidate.tapped
                                && !excluded_sources.contains(&candidate.instance_id)
                                && (has_card_type(&candidate.definition, "Artifact")
                                    || self.permanent_is_creature(candidate))
                        })
                        .take(waterbend_amount)
                        .map(|candidate| candidate.instance_id.clone())
                        .collect::<Vec<_>>();
                    excluded_sources.extend(waterbend_sources.iter().cloned());
                    let mut payable_mana_costs = mana_costs.clone();
                    let remaining_waterbend =
                        waterbend_amount.saturating_sub(waterbend_sources.len());
                    if remaining_waterbend > 0 {
                        payable_mana_costs.push(format!("{{{remaining_waterbend}}}"));
                    }
                    if self.activation_mana_can_be_spent_as_any_color(&player.id, permanent) {
                        payable_mana_costs = payable_mana_costs
                            .iter()
                            .map(|cost| mana_cost_as_generic(cost))
                            .collect();
                    }
                    // CR 609.4b: static spending allowances over this
                    // permanent's abilities or over every payment.
                    payable_mana_costs = self.apply_activation_mana_spending_allowances(
                        &player.id,
                        Some(permanent),
                        payable_mana_costs,
                    );
                    let Some(payment) = session.payment_for_activation_mana_costs(
                        player_index,
                        &payable_mana_costs,
                        &excluded_sources,
                        &permanent.definition,
                    )?
                    else {
                        continue;
                    };
                    let mut decisions = declaration.decisions;
                    decisions.insert(
                        "abilityRuleIndex".to_string(),
                        Value::from(rule_index as u64),
                    );
                    if granted {
                        decisions.insert("grantedAbilityRule".to_string(), rule.clone());
                    }
                    decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
                    if !payment.pool_indices.is_empty() {
                        decisions
                            .insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                    }
                    decisions.insert("tapSource".to_string(), Value::Bool(has_tap_cost));
                    decisions.insert("activatedLifePayment".to_string(), Value::from(life_cost));
                    decisions.insert("loyaltyChange".to_string(), Value::from(loyalty_change));
                    let name = if gained_activation {
                        activation_name(
                            &permanent.definition.name,
                            &rule,
                            rule["grantedByInstanceId"]
                                .as_str()
                                .and_then(|grantor| self.card_name_in_any_zone(grantor)),
                        )
                    } else {
                        permanent.definition.name.clone()
                    };
                    let label = if payable_mana_costs.is_empty() && waterbend_sources.is_empty() {
                        format!("Activate {name}")
                    } else {
                        format!(
                            "Activate {} ({})",
                            name,
                            if waterbend_amount > 0 {
                                format!("waterbend {waterbend_amount}")
                            } else {
                                payable_mana_costs.join(" + ")
                            }
                        )
                    };
                    let mut payment_sources = waterbend_sources;
                    payment_sources.extend(
                        payment
                            .activations
                            .iter()
                            .map(|activation| activation.source_id.clone()),
                    );
                    actions.push(LegalAction {
                        id: format!(
                            "activate:{}:{rule_index}:{declaration_index}",
                            permanent.instance_id
                        ),
                        kind: ActionKind::ActivateAbility,
                        player_id: player.id.clone(),
                        label,
                        card_instance_id: Some(permanent.instance_id.clone()),
                        payment_sources,
                        decisions,
                        targets: declaration.targets,
                        target_order: declaration.target_order,
                        attacker_id: None,
                        blocker_id: None,
                    });
                    if action_selection_frame::answered_by(self, actions.last()) {
                        return Ok(());
                    }
                }
            }
        }
        Ok(())
    }
}

/// The declared decision whose announced value a loyalty cost removes
/// (`−X`, CR 107.3a, 606.4): zero minus a decision result, or its negation.
fn minus_announced_decision(amount: &Value) -> Option<&str> {
    let operand = match value_kind(amount) {
        Some("negate") => &amount["operand"],
        Some("subtract") if integer_value(&amount["left"]) == Some(0) => &amount["right"],
        _ => return None,
    };
    (value_kind(operand) == Some("decisionResult"))
        .then(|| operand["decisionId"].as_str())
        .flatten()
}

impl GameEngine {
    /// The name of the card `instance_id` in any zone or on the stack.
    fn card_name_in_any_zone(&self, instance_id: &str) -> Option<String> {
        self.state
            .players
            .iter()
            .flat_map(|player| {
                player
                    .battlefield
                    .iter()
                    .chain(&player.graveyard)
                    .chain(&player.exile)
                    .chain(&player.hand)
                    .chain(&player.command_zone)
                    .chain(&player.library)
            })
            .chain(self.state.stack.iter().map(|object| &object.card))
            .find(|card| card.instance_id == instance_id)
            .map(|card| card.definition.name.clone())
    }
}

/// A rule an effect added to the object rather than one it was printed with.
fn rule_was_gained(rule: &Value) -> bool {
    rule.get("temporaryUntilTurn").is_some() || rule.get("grantedByInstanceId").is_some()
}

/// `Izzet Staticaster: Deal damage`, `Izzet Staticaster: Return to hand
/// (gained)`, `Llanowar Elves: Add mana (from Cryptolith Rite)`.
fn activation_name(permanent: &str, rule: &Value, grantor: Option<String>) -> String {
    let mut name = match crate::engine::target_prompts::ability_summary(rule) {
        Some(summary) => format!("{permanent}: {summary}"),
        None => permanent.to_string(),
    };
    if let Some(grantor) = grantor {
        name.push_str(&format!(" (from {grantor})"));
    } else if rule_was_gained(rule) {
        name.push_str(" (gained)");
    }
    name
}
