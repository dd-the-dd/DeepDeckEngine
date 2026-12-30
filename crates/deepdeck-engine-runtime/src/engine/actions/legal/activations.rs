//! Legal activations of keyword and granted abilities.

use super::super::super::*;

impl GameEngine {
    /// Cycles a card from hand.
    pub(super) fn push_cycling_actions(
        &self,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        player: &EnginePlayer,
        card: &CardInstance,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
        for (rule_index, rule) in card.definition.printed_rules().iter().enumerate() {
            if value_kind(rule) != Some("keywordAbility")
                || !cycling_ability_supported(&rule["ability"])
            {
                continue;
            }
            let mana_cost = rule["ability"]["cost"]["manaCost"]
                .as_str()
                .expect("supported cycling has a mana cost");
            let Some(payment) = session.payment_for_mana_costs(
                player_index,
                &self.cycling_activation_mana_costs(&player.id, card, mana_cost),
                &CostReservations::new(),
                None,
            )?
            else {
                continue;
            };
            let mut decisions = BTreeMap::new();
            decisions.insert("cycling".to_string(), Value::Bool(true));
            decisions.insert(
                "abilityRuleIndex".to_string(),
                Value::from(rule_index as u64),
            );
            decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
            if !payment.pool_indices.is_empty() {
                decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
            }
            actions.push(LegalAction {
                id: format!("cycle:{}:{rule_index}", card.instance_id),
                kind: ActionKind::ActivateAbility,
                player_id: player.id.clone(),
                label: format!("Cycle {} ({mana_cost})", card.definition.name),
                card_instance_id: Some(card.instance_id.clone()),
                payment_sources: payment
                    .activations
                    .iter()
                    .map(|activation| activation.source_id.clone())
                    .collect(),
                decisions,
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            });
        }
        Ok(())
    }

    /// Cycles a card from hand by landcycling or typecycling.
    pub(super) fn push_typed_cycling_actions(
        &self,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        player: &EnginePlayer,
        card: &CardInstance,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
        for (rule_index, rule) in card.definition.printed_rules().iter().enumerate() {
            if value_kind(rule) != Some("keywordAbility") {
                continue;
            }
            let cycling_kind = if paid_hand_keyword_supported(&rule["ability"], "basicLandcycling")
            {
                "basicLandcycling"
            } else if typecycling_ability_supported(&rule["ability"]) {
                "typecycling"
            } else {
                continue;
            };
            let mana_cost = rule["ability"]["cost"]["manaCost"]
                .as_str()
                .expect("supported typed cycling has a mana cost");
            let Some(payment) = session.payment_for_mana_costs(
                player_index,
                &self.cycling_activation_mana_costs(&player.id, card, mana_cost),
                &CostReservations::new(),
                None,
            )?
            else {
                continue;
            };
            let mut decisions = BTreeMap::from([
                (cycling_kind.to_string(), Value::Bool(true)),
                (
                    "abilityRuleIndex".to_string(),
                    Value::from(rule_index as u64),
                ),
                ("manaPayment".to_string(), mana_payment_decision(&payment)),
            ]);
            if !payment.pool_indices.is_empty() {
                decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
            }
            actions.push(LegalAction {
                id: format!("{cycling_kind}:{}:{rule_index}", card.instance_id),
                kind: ActionKind::ActivateAbility,
                player_id: player.id.clone(),
                label: format!("Cycle {} by type ({mana_cost})", card.definition.name),
                card_instance_id: Some(card.instance_id.clone()),
                payment_sources: payment
                    .activations
                    .iter()
                    .map(|activation| activation.source_id.clone())
                    .collect(),
                decisions,
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            });
        }
        Ok(())
    }

    /// Activates abilities of cards in hand or graveyard, of the player's
    /// vanguards and conspiracies in the command zone (CR 902.6), and of the
    /// other cards there whose ability functions in it (CR 702.49d).
    pub(super) fn push_off_battlefield_activation_actions(
        &self,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        player: &EnginePlayer,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
        let command_cards = self.command_zone_activation_sources(&player.id);
        for (zone_name, cards) in [
            ("hand", player.hand.as_slice()),
            ("graveyard", player.graveyard.as_slice()),
            ("command", command_cards.as_slice()),
        ] {
            if self.player_activations_prohibited(&player.id) {
                continue;
            }
            for card in cards {
                for (rule_index, rule) in card.definition.printed_rules().iter().enumerate() {
                    let is_mana_ability = mana_rule_supported(rule);
                    if !(activated_rule_supported(rule) || is_mana_ability)
                        || !activated_rule_usable_from_zone(rule, zone_name)
                        || self.activation_limit_reached(card, rule, rule_index)
                        || rule.get("activationCondition").is_some_and(|condition| {
                            !self.condition_value_with_source(
                                condition,
                                &player.id,
                                &BTreeMap::new(),
                                Some(card),
                            )
                        })
                    {
                        continue;
                    }
                    if is_mana_ability
                        && rule["effects"]
                            .as_array()
                            .is_none_or(|effects| effects.len() != 1)
                    {
                        return Err(EngineError::new(
                            "unsupported checked mana discovery: state=mana.discovery.off-battlefield-followup off-battlefield executor requires one direct production instruction",
                        ));
                    }
                    let Some(declarations) = session.declarations_for_activated_rule(
                        rule,
                        &player.id,
                        &card.instance_id,
                    )?
                    else {
                        continue;
                    };
                    let mut mana_costs = rule["costs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|cost| value_kind(cost) == Some("payMana"))
                        .filter_map(|cost| cost["manaCost"].as_str().map(ToOwned::to_owned))
                        .collect::<Vec<_>>();
                    mana_costs.extend(self.additional_activation_mana_costs(
                        card,
                        &player.id,
                        is_mana_ability,
                    ));
                    let Some(life_cost) = self.activated_life_cost_total(rule, &player.id, card)
                    else {
                        continue;
                    };
                    if !self.can_pay_life_for(&player.id, life_cost, Self::life_payment_use(rule)) {
                        continue;
                    }
                    let mana_outputs = if is_mana_ability {
                        session
                            .mana_choices_for_permanent(card, None, true, true)?
                            .into_iter()
                            .filter(|choice| choice.native_rule_index() == Some(rule_index))
                            .map(|choice| (Some(choice.symbols), choice.spend_restriction))
                            .collect::<Vec<_>>()
                    } else {
                        vec![(None, None)]
                    };
                    if mana_outputs.is_empty() {
                        continue;
                    }
                    for (declaration_index, declaration) in declarations.into_iter().enumerate() {
                        if !self.activated_nonmana_costs_are_payable(
                            rule,
                            &player.id,
                            &card.instance_id,
                            &declaration.targets,
                            &declaration.decisions,
                        ) {
                            continue;
                        }
                        let x_value = declaration.decisions.get("xValue").and_then(Value::as_i64);
                        let Some(mut payable_mana_costs) = mana_costs
                            .iter()
                            .map(|mana_cost| {
                                mana_spending_policy::bind_activation_mana_cost_x(
                                    rule, mana_cost, x_value,
                                )
                            })
                            .collect::<Option<Vec<_>>>()
                        else {
                            continue;
                        };
                        if let Some(reduction) = rule
                            .get("manaCostReduction")
                            .and_then(|expression| {
                                // The amount reads its source (`other`, its counters).
                                self.numeric_expression_with_source_and_decisions(
                                    expression,
                                    &player.id,
                                    Some(card),
                                    &declaration.decisions,
                                )
                            })
                            .filter(|reduction| *reduction > 0)
                            && let Some(first_cost) = payable_mana_costs.first_mut()
                        {
                            *first_cost = reduce_generic_mana_cost(first_cost, reduction);
                        }
                        if !is_mana_ability {
                            self.adjust_activation_mana_costs(
                                &mut payable_mana_costs,
                                &casting_cost::ActivationCostSubject {
                                    activator: &player.id,
                                    source: card,
                                    on_battlefield: false,
                                    class: casting_cost::activation_rule_class(rule, false),
                                    targets: &declaration.targets,
                                },
                            );
                        }
                        // CR 609.4b: an allowance over every payment also
                        // covers an ability of a card off the battlefield.
                        let payable_mana_costs = self.apply_activation_mana_spending_allowances(
                            &player.id,
                            None,
                            payable_mana_costs,
                        );
                        // Off the battlefield, some of these costs are paid
                        // before the mana is made.
                        let excluded_sources = CostReservations::paid_before_mana(
                            Self::activation_reserved_costs(rule, None, &declaration.targets),
                        );
                        for (mana_output_index, (mana_symbols, spend_restriction)) in
                            mana_outputs.iter().enumerate()
                        {
                            let Some(payment) = session.payment_for_activation_mana_costs(
                                player_index,
                                &payable_mana_costs,
                                &excluded_sources,
                                &card.definition,
                            )?
                            else {
                                continue;
                            };
                            let mut decisions = declaration.decisions.clone();
                            decisions
                                .insert("activatedLifePayment".to_string(), Value::from(life_cost));
                            decisions
                                .insert("offBattlefieldActivation".to_string(), Value::Bool(true));
                            decisions.insert(
                                "activationSourceZone".to_string(),
                                Value::String(zone_name.to_string()),
                            );
                            decisions.insert(
                                "abilityRuleIndex".to_string(),
                                Value::from(rule_index as u64),
                            );
                            decisions
                                .insert("manaPayment".to_string(), mana_payment_decision(&payment));
                            if !payment.pool_indices.is_empty() {
                                decisions.insert(
                                    "manaPoolPayment".to_string(),
                                    json!(payment.pool_indices),
                                );
                            }
                            if let Some(mana_symbols) = mana_symbols {
                                decisions.insert(
                                    "offBattlefieldManaProduced".to_string(),
                                    json!(mana_symbols),
                                );
                            }
                            if let Some(spend_restriction) = spend_restriction {
                                decisions.insert(
                                    "offBattlefieldManaSpendRestriction".to_string(),
                                    spend_restriction.clone(),
                                );
                            }
                            actions.push(LegalAction {
                                id: format!(
                                    "activate:{zone_name}:{}:{rule_index}:{declaration_index}:{mana_output_index}",
                                    card.instance_id
                                ),
                                kind: ActionKind::ActivateAbility,
                                player_id: player.id.clone(),
                                label: format!(
                                    "Activate {} from {zone_name}",
                                    card.definition.name
                                ),
                                card_instance_id: Some(card.instance_id.clone()),
                                payment_sources: payment
                                    .activations
                                    .iter()
                                    .map(|activation| activation.source_id.clone())
                                    .collect(),
                                decisions,
                                targets: declaration.targets.clone(),
                                target_order: declaration.target_order.clone(),
                                attacker_id: None,
                                blocker_id: None,
                            });
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Activates equip abilities.
    pub(super) fn push_equip_actions(
        &self,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        player: &EnginePlayer,
        active_main: bool,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
        // CR 702.6a: equip only as a sorcery, unless a static allowance lets
        // the player activate the permanent's equip abilities any time they
        // could cast an instant.
        let sorcery_timing = active_main && self.state.stack.is_empty();
        {
            for permanent in &player.battlefield {
                if !action_selection_frame::source_open(self, &permanent.instance_id)
                    || self.player_activations_prohibited(&player.id)
                    || self.activation_prohibited(permanent, false)
                    || (!sorcery_timing
                        && !self.activation_instant_timing_allowed(
                            permanent,
                            Some("equip"),
                            &player.id,
                        ))
                {
                    continue;
                }
                // CR 702.6a, 613.1f: printed equip abilities and equip
                // abilities a static ability grants (`Equipment you control
                // have equip {1}`). A granted one is named by its rule, which
                // the activation re-reads from the granted layer.
                let effective = self.effective_rules(permanent);
                let equip_rules =
                    effective
                        .printed()
                        .map(|(rule_index, rule)| (rule_index, None, rule.clone()))
                        .chain(effective.granted().iter().enumerate().map(
                            |(granted_index, rule)| {
                                (granted_index, Some(rule.clone()), rule.clone())
                            },
                        ))
                        .collect::<Vec<_>>();
                for (rule_index, granted_rule, rule) in &equip_rules {
                    let rule_index = *rule_index;
                    if value_kind(rule) != Some("keywordAbility")
                        || !equip_ability_supported(&rule["ability"])
                    {
                        continue;
                    }
                    let ability = &rule["ability"];
                    let equip_targets = player
                        .battlefield
                        .iter()
                        .filter(|candidate| self.permanent_is_creature(candidate))
                        .filter(|candidate| {
                            self.permanent_is_legal_target_for_source(
                                candidate,
                                &player.id,
                                &permanent.definition,
                            ) && !self.static_targeting_prohibited(
                                candidate,
                                &player.id,
                                &permanent.definition,
                                false,
                            )
                        })
                        .filter(|candidate| {
                            ability.get("where").is_none_or(|filter| {
                                self.permanent_state_matches(candidate, filter)
                            })
                        })
                        .map(|candidate| candidate.instance_id.clone())
                        .collect::<Vec<_>>();
                    // One mana payment, then the keyword-cost payments (life,
                    // chosen permanents or cards) of the shared cost lowering.
                    // A lone sacrifice keeps its dedicated decision.
                    let equip_costs = ability["costs"].as_array().cloned().unwrap_or_default();
                    let legacy_sacrifice = equip_costs.len() == 1
                        && value_kind(&equip_costs[0]) == Some("sacrificePermanent");
                    let Some(cost) = equip_costs
                        .iter()
                        .find(|cost| value_kind(cost) == Some("payMana"))
                        .or_else(|| equip_costs.first())
                    else {
                        continue;
                    };
                    let keyword_parts = if legacy_sacrifice {
                        Vec::new()
                    } else {
                        equip_costs
                            .iter()
                            .filter(|cost| value_kind(cost) != Some("payMana"))
                            .cloned()
                            .collect::<Vec<_>>()
                    };
                    let keyword_cost = (!keyword_parts.is_empty())
                        .then(|| json!({ "kind": "compositeCost", "costs": keyword_parts }));
                    for target_id in &equip_targets {
                        // CR 601.2h: every chosen object of the keyword cost is
                        // declared before the payment; the equipped creature
                        // itself is never one of them.
                        let empty_assignment = CastingDeclaration {
                            decisions: BTreeMap::new(),
                            targets: BTreeMap::new(),
                            target_order: Vec::new(),
                        };
                        let keyword_assignments = match &keyword_cost {
                            Some(keyword_cost) => {
                                let Some(assignments) = self.declarations_for_keyword_cost(
                                    vec![empty_assignment],
                                    keyword_cost,
                                    &player.id,
                                    "equipCost",
                                ) else {
                                    continue;
                                };
                                assignments
                                    .into_iter()
                                    .filter(|assignment| {
                                        !assignment.targets.values().any(|chosen| {
                                            matches!(
                                                chosen,
                                                TargetRef::Permanent { instance_id }
                                                    if instance_id == target_id
                                            )
                                        })
                                    })
                                    .collect::<Vec<_>>()
                            }
                            None => vec![empty_assignment],
                        };
                        let sacrifice_options = if legacy_sacrifice {
                            player
                                .battlefield
                                .iter()
                                .filter(|candidate| candidate.instance_id != *target_id)
                                .filter(|candidate| {
                                    self.permanent_state_matches(candidate, &cost["where"])
                                })
                                .map(|candidate| Some(candidate.instance_id.clone()))
                                .collect::<Vec<_>>()
                        } else {
                            vec![None]
                        };
                        let base_mana_costs = cost["manaCost"]
                            .as_str()
                            .map(|mana_cost| {
                                let targets = BTreeMap::from([(
                                    "equipTarget".to_string(),
                                    TargetRef::Permanent {
                                        instance_id: target_id.clone(),
                                    },
                                )]);
                                let reduction = self.targeting_cost_reduction(
                                    &player.id,
                                    "reduceEquipmentTargetingActivation",
                                    &targets,
                                    Some("equip"),
                                );
                                let counter_reduction = ability
                                    .get("targetCounterCostReduction")
                                    .and_then(|reduction| {
                                        let counter = reduction["counter"].as_str()?;
                                        let amount = integer_value(&reduction["amountPerCounter"])?;
                                        let (target_player, target_card) =
                                            self.permanent_position(target_id)?;
                                        Some(
                                            self.state.players[target_player].battlefield
                                                [target_card]
                                                .counters
                                                .get(counter)
                                                .copied()
                                                .unwrap_or(0)
                                                .saturating_mul(amount),
                                        )
                                    })
                                    .unwrap_or(0);
                                let mut costs = vec![reduce_generic_mana_cost(
                                    mana_cost,
                                    reduction.saturating_add(counter_reduction).saturating_add(
                                        self.equip_own_cost_reduction(
                                            ability, permanent, &player.id, target_id,
                                        ),
                                    ),
                                )];
                                self.adjust_activation_mana_costs(
                                    &mut costs,
                                    &casting_cost::ActivationCostSubject {
                                        activator: &player.id,
                                        source: permanent,
                                        on_battlefield: true,
                                        class: Some("equip"),
                                        targets: &targets,
                                    },
                                );
                                costs
                            })
                            .unwrap_or_default();
                        let cost_options = sacrifice_options
                            .into_iter()
                            .flat_map(|sacrifice_id| {
                                keyword_assignments
                                    .iter()
                                    .map(|assignment| {
                                        (
                                            sacrifice_id.clone(),
                                            base_mana_costs.clone(),
                                            assignment.clone(),
                                        )
                                    })
                                    .collect::<Vec<_>>()
                            })
                            .collect::<Vec<_>>();
                        for (sacrifice_id, mana_costs, keyword_assignment) in cost_options {
                            let mut reserved = sacrifice_id
                                .iter()
                                .map(|instance_id| cost_reservations::ReservedCost {
                                    instance_id: instance_id.clone(),
                                    taps: false,
                                })
                                .collect::<Vec<_>>();
                            if let Some(keyword_cost) = &keyword_cost {
                                cost_reservations::reserve_keyword_cost(
                                    keyword_cost,
                                    "equipCost",
                                    &keyword_assignment.decisions,
                                    &keyword_assignment.targets,
                                    &mut reserved,
                                );
                            }
                            let excluded = self.cost_reservations(reserved);
                            let Some(payment) = session.payment_for_mana_costs(
                                player_index,
                                &mana_costs,
                                &excluded,
                                None,
                            )?
                            else {
                                continue;
                            };
                            let mut decisions = BTreeMap::from([
                                ("equip".to_string(), Value::Bool(true)),
                                (
                                    "abilityRuleIndex".to_string(),
                                    Value::from(rule_index as u64),
                                ),
                                ("manaPayment".to_string(), mana_payment_decision(&payment)),
                            ]);
                            if !payment.pool_indices.is_empty() {
                                decisions.insert(
                                    "manaPoolPayment".to_string(),
                                    json!(payment.pool_indices),
                                );
                            }
                            if let Some(sacrifice_id) = sacrifice_id {
                                decisions.insert(
                                    "equipSacrifice".to_string(),
                                    Value::String(sacrifice_id),
                                );
                            }
                            if let Some(granted_rule) = granted_rule {
                                decisions
                                    .insert("grantedEquipRule".to_string(), granted_rule.clone());
                            }
                            decisions.extend(keyword_assignment.decisions.clone());
                            // The legal action commits a target designation before
                            // any payment. Equip's public stack producer preserves
                            // these decisions; resolution must never mint identity.
                            self.capture_target_incarnation(
                                &mut decisions,
                                "equipTarget",
                                &TargetRef::Permanent {
                                    instance_id: target_id.clone(),
                                },
                            )?;
                            let mut action_targets = BTreeMap::from([(
                                "equipTarget".to_string(),
                                TargetRef::Permanent {
                                    instance_id: target_id.clone(),
                                },
                            )]);
                            action_targets.extend(keyword_assignment.targets.clone());
                            let mut action_target_order = vec!["equipTarget".to_string()];
                            action_target_order.extend(keyword_assignment.target_order.clone());
                            // Distinct chosen cost objects are distinct actions.
                            let cost_choice = keyword_assignment
                                .target_order
                                .iter()
                                .filter_map(|id| keyword_assignment.targets.get(id))
                                .filter_map(|chosen| match chosen {
                                    TargetRef::Permanent { instance_id }
                                    | TargetRef::Card { instance_id } => Some(instance_id.as_str()),
                                    _ => None,
                                })
                                .collect::<Vec<_>>()
                                .join(",");
                            actions.push(LegalAction {
                                id: format!(
                                    "equip:{}:{}{rule_index}:{target_id}{}",
                                    permanent.instance_id,
                                    if granted_rule.is_some() {
                                        "granted"
                                    } else {
                                        ""
                                    },
                                    if cost_choice.is_empty() {
                                        String::new()
                                    } else {
                                        format!(":{cost_choice}")
                                    },
                                ),
                                kind: ActionKind::ActivateAbility,
                                player_id: player.id.clone(),
                                label: format!(
                                    "Equip {} to {}",
                                    permanent.definition.name,
                                    self.card_name_for_instance(target_id),
                                ),
                                card_instance_id: Some(permanent.instance_id.clone()),
                                payment_sources: payment
                                    .activations
                                    .iter()
                                    .map(|activation| activation.source_id.clone())
                                    .collect(),
                                decisions,
                                targets: action_targets,
                                target_order: action_target_order,
                                attacker_id: None,
                                blocker_id: None,
                            });
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Activates abilities granted by Splinter Twin auras.
    pub(super) fn push_splinter_twin_actions(
        &self,
        player: &EnginePlayer,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
        for (aura, modifier) in self
            .battlefield_static_modifiers()
            .into_iter()
            .filter(|(_, modifier)| value_kind(modifier) == Some("grantSplinterTwinAbility"))
        {
            let Some(creature_id) = aura.attached_to.as_deref() else {
                continue;
            };
            let Some((creature_player, creature_index)) = self.permanent_position(creature_id)
            else {
                continue;
            };
            let creature = &self.state.players[creature_player].battlefield[creature_index];
            if creature.controller != player.id
                || creature.tapped
                || creature.summoning_sick
                || !self.permanent_is_creature(creature)
            {
                continue;
            }
            let _ = modifier;
            actions.push(LegalAction {
                id: format!("splinterTwin:{creature_id}"),
                kind: ActionKind::ActivateAbility,
                player_id: player.id.clone(),
                label: format!("Create a token copy of {}", creature.definition.name),
                card_instance_id: Some(creature_id.to_string()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([("splinterTwin".to_string(), Value::Bool(true))]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            });
        }
        Ok(())
    }

    /// Activates abilities granted by Dragon Throne equipment.
    pub(super) fn push_dragon_throne_actions(
        &self,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        player: &EnginePlayer,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
        for (equipment, _) in self
            .battlefield_static_modifiers()
            .into_iter()
            .filter(|(_, modifier)| value_kind(modifier) == Some("grantDragonThroneAbility"))
        {
            let Some(creature_id) = equipment.attached_to.as_deref() else {
                continue;
            };
            let Some((creature_player, creature_index)) = self.permanent_position(creature_id)
            else {
                continue;
            };
            let creature = &self.state.players[creature_player].battlefield[creature_index];
            if creature.controller != player.id
                || creature.tapped
                || creature.summoning_sick
                || !self.permanent_is_creature(creature)
            {
                continue;
            }
            let excluded = CostReservations::from([creature_id.to_string()]);
            let Some(payment) = session.payment_for_mana_costs(
                player_index,
                &["{2}".to_string()],
                &excluded,
                None,
            )?
            else {
                continue;
            };
            let mut decisions = BTreeMap::from([
                ("dragonThroneAbility".to_string(), Value::Bool(true)),
                (
                    "dragonThroneEquipment".to_string(),
                    Value::String(equipment.instance_id.clone()),
                ),
                ("manaPayment".to_string(), mana_payment_decision(&payment)),
            ]);
            if !payment.pool_indices.is_empty() {
                decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
            }
            actions.push(LegalAction {
                id: format!("dragonThrone:{creature_id}"),
                kind: ActionKind::ActivateAbility,
                player_id: player.id.clone(),
                label: format!("Activate Dragon Throne with {}", creature.definition.name),
                card_instance_id: Some(creature_id.to_string()),
                payment_sources: payment
                    .activations
                    .iter()
                    .map(|activation| activation.source_id.clone())
                    .collect(),
                decisions,
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            });
        }
        Ok(())
    }
}
