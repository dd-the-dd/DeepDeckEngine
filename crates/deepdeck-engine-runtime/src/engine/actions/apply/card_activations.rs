//! Applying special actions taken from a card outside the battlefield.

use super::super::super::*;

impl GameEngine {
    /// Puts a companion into its owner's hand from the sideboard.
    pub(super) fn apply_companion_to_hand(
        &mut self,
        action: &LegalAction,
        player_index: usize,
        mut provider: Option<&mut dyn super::DecisionProvider>,
    ) -> Result<(), EngineError> {
        if player_index != self.state.active_player
            || !matches!(
                self.state.step,
                GameStep::PrecombatMain | GameStep::PostcombatMain
            )
            || !self.state.stack.is_empty()
            || self.state.events.iter().any(|event| {
                event.kind == "companionMovedToHand"
                    && event.player_id.as_deref() == Some(action.player_id.as_str())
            })
        {
            return Err(EngineError::new(
                "a companion can only be put into hand once at sorcery timing",
            ));
        }
        let instance_id = action
            .card_instance_id
            .as_deref()
            .ok_or_else(|| EngineError::new("companion action has no source card"))?;
        let card_index = self.state.players[player_index]
            .sideboard
            .iter()
            .position(|card| {
                card.instance_id == instance_id
                    && card
                        .flags
                        .get("companionEligible")
                        .copied()
                        .unwrap_or(false)
                    && companion_ability(&card.definition).is_some()
            })
            .ok_or_else(|| EngineError::new("companion is not eligible or available"))?;
        let companion_cost =
            companion_ability(&self.state.players[player_index].sideboard[card_index].definition)
                .and_then(|ability| ability["acquisitionCost"]["manaCost"].as_str())
                .unwrap_or_default()
                .to_string();
        let tapped_sources = self.apply_payment(
            player_index,
            action,
            super::replacement_pipeline::reborrow_chooser(&mut provider),
        )?;
        let mut card = self.state.players[player_index]
            .sideboard
            .remove(card_index);
        card.flags.remove("companionEligible");
        self.admit_new_card_carrier(&mut card)?;
        self.state.players[player_index].hand.push(card);
        for source in tapped_sources {
            self.enqueue_permanent_tapped_triggers(&source);
        }
        self.record_event(
            "companionMovedToHand",
            Some(action.player_id.clone()),
            Some(instance_id.to_string()),
            json!({ "cost": companion_cost, "timing": "sorcery" }),
        );
        Ok(())
    }

    /// Pays life for mana under a life-for-mana permission.
    pub(super) fn apply_life_for_mana(
        &mut self,
        action: &LegalAction,
        provider: &mut dyn DecisionProvider,
        player_index: usize,
    ) -> Result<(), EngineError> {
        let life = action.decisions["lifePaid"]
            .as_i64()
            .and_then(|value| i32::try_from(value).ok())
            .unwrap_or(1)
            .max(1);
        if self.state.players[player_index].life < life {
            return Err(EngineError::new("player cannot pay life for mana"));
        }
        let symbol = action.decisions["manaProduced"]
            .as_array()
            .and_then(|values| values.first())
            .and_then(Value::as_str)
            .unwrap_or("C")
            .to_string();
        self.lose_life(&action.player_id, life, "lifeForManaPermission")?;
        self.drain_linked_exile_returns(provider)?;
        self.state.players[player_index]
            .mana_pool
            .push(FloatingMana {
                symbol: symbol.clone(),
                spend_restriction: None,
            });
        self.drain_linked_exile_returns(provider)?;
        self.record_event(
            "manaAbilityActivated",
            Some(action.player_id.clone()),
            None,
            json!({ "lifePaid": life, "mana": [symbol] }),
        );
        Ok(())
    }

    /// Foretells a card from hand.
    pub(super) fn apply_foretell(
        &mut self,
        action: &LegalAction,
        provider: &mut dyn DecisionProvider,
        player_index: usize,
    ) -> Result<(), EngineError> {
        let instance_id = action
            .card_instance_id
            .as_deref()
            .ok_or_else(|| EngineError::new("foretell has no source card"))?;
        let card_index = self.hand_position(player_index, instance_id)?;
        let source = self.state.players[player_index].hand[card_index].clone();
        let rule_index = action
            .decisions
            .get("abilityRuleIndex")
            .and_then(Value::as_u64)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| EngineError::new("foretell has no rule index"))?;
        let foretell_cost = source
            .definition
            .printed_rules()
            .get(rule_index)
            .filter(|rule| {
                value_kind(rule) == Some("keywordAbility")
                    && foretell_ability_supported(&rule["ability"])
            })
            .and_then(|rule| rule["ability"]["cost"]["manaCost"].as_str())
            .map(ToOwned::to_owned)
            .ok_or_else(|| EngineError::new("foretell rule is not executable"))?;
        if player_index != self.state.active_player {
            return Err(EngineError::new(
                "foretell can only be taken during your turn",
            ));
        }
        let tapped_sources = self.apply_payment(player_index, action, Some(&mut *provider))?;
        let mut card = self.take_zone_card_for_movement(player_index, "hand", card_index)?;
        card.flags.insert("foretoldFaceDown".to_string(), true);
        self.put_owned_card_into_exile(player_index, card)?;
        self.state.permissions.push(json!({
            "kind": "foretoldCardPermission",
            "playerId": action.player_id,
            "cardInstanceId": instance_id,
            "foretellManaCost": foretell_cost,
            "exiledTurn": self.state.turn_number,
        }));
        for source in tapped_sources {
            self.enqueue_permanent_tapped_triggers(&source);
        }
        self.record_event(
            "cardForetold",
            Some(action.player_id.clone()),
            Some(instance_id.to_string()),
            json!({ "faceDown": true }),
        );
        self.check_state_based_actions_with_provider(Some(provider))?;
        Ok(())
    }

    /// Suspends a card from hand.
    pub(super) fn apply_suspend(
        &mut self,
        action: &LegalAction,
        provider: &mut dyn DecisionProvider,
        player_index: usize,
    ) -> Result<(), EngineError> {
        let instance_id = action
            .card_instance_id
            .as_deref()
            .ok_or_else(|| EngineError::new("suspend has no source card"))?;
        let card_index = self.hand_position(player_index, instance_id)?;
        let source = self.state.players[player_index].hand[card_index].clone();
        let rule_index = action
            .decisions
            .get("abilityRuleIndex")
            .and_then(Value::as_u64)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| EngineError::new("suspend has no rule index"))?;
        let time_counters = source
            .definition
            .printed_rules()
            .get(rule_index)
            .filter(|rule| {
                value_kind(rule) == Some("keywordAbility")
                    && suspend_ability_supported(&rule["ability"])
            })
            .and_then(|rule| integer_value(&rule["ability"]["timeCounters"]))
            .ok_or_else(|| EngineError::new("suspend rule is not executable"))?;
        let tapped_sources = self.apply_payment(player_index, action, Some(&mut *provider))?;
        let mut card = self.take_zone_card_for_movement(player_index, "hand", card_index)?;
        card.flags.insert("suspended".to_string(), true);
        card.counters.insert("time".to_string(), time_counters);
        self.put_owned_card_into_exile(player_index, card)?;
        for source in tapped_sources {
            self.enqueue_permanent_tapped_triggers(&source);
        }
        self.record_event(
            "cardSuspended",
            Some(action.player_id.clone()),
            Some(instance_id.to_string()),
            json!({ "timeCounters": time_counters }),
        );
        self.check_state_based_actions_with_provider(Some(provider))?;
        Ok(())
    }

    /// Plots a card from hand.
    pub(super) fn apply_plot(
        &mut self,
        action: &LegalAction,
        provider: &mut dyn DecisionProvider,
        player_index: usize,
    ) -> Result<(), EngineError> {
        let instance_id = action
            .card_instance_id
            .as_deref()
            .ok_or_else(|| EngineError::new("plot has no source card"))?;
        let card_index = self.hand_position(player_index, instance_id)?;
        let source = self.state.players[player_index].hand[card_index].clone();
        let rule_index = action
            .decisions
            .get("abilityRuleIndex")
            .and_then(Value::as_u64)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| EngineError::new("plot has no rule index"))?;
        if !source
            .definition
            .printed_rules()
            .get(rule_index)
            .is_some_and(|rule| {
                value_kind(rule) == Some("keywordAbility")
                    && plot_ability_supported(&rule["ability"])
            })
        {
            return Err(EngineError::new("plot rule is not executable"));
        }
        if player_index != self.state.active_player
            || !matches!(
                self.state.step,
                GameStep::PrecombatMain | GameStep::PostcombatMain
            )
            || !self.state.stack.is_empty()
        {
            return Err(EngineError::new("plot can only be taken as a sorcery"));
        }
        let tapped_sources = self.apply_payment(player_index, action, Some(&mut *provider))?;
        let card = self.take_zone_card_for_movement(player_index, "hand", card_index)?;
        self.put_owned_card_into_exile(player_index, card)?;
        let permission = json!({
            "kind": "plottedCardPermission",
            "playerId": action.player_id,
            "cardInstanceId": instance_id,
            "plottedTurn": self.state.turn_number,
        });
        self.state.permissions.push(permission);
        for source in tapped_sources {
            self.enqueue_permanent_tapped_triggers(&source);
        }
        self.record_event(
            "cardPlotted",
            Some(action.player_id.clone()),
            Some(instance_id.to_string()),
            json!({ "from": "hand", "to": "exile" }),
        );
        self.enqueue_card_plotted_triggers(&source);
        self.check_state_based_actions_with_provider(Some(provider))?;
        Ok(())
    }

    /// Activates an ability of a card in hand, graveyard or command zone.
    pub(super) fn apply_off_battlefield_activation(
        &mut self,
        action: &LegalAction,
        provider: &mut dyn DecisionProvider,
        player_index: usize,
    ) -> Result<(), EngineError> {
        let instance_id = action
            .card_instance_id
            .as_deref()
            .ok_or_else(|| EngineError::new("activation has no source"))?;
        let zone_name = action
            .decisions
            .get("activationSourceZone")
            .and_then(Value::as_str)
            .ok_or_else(|| EngineError::new("activation has no source zone"))?;
        let source = match zone_name {
            "hand" => self.state.players[player_index]
                .hand
                .iter()
                .find(|card| card.instance_id == instance_id)
                .cloned(),
            "graveyard" => self.state.players[player_index]
                .graveyard
                .iter()
                .find(|card| card.instance_id == instance_id)
                .cloned(),
            "command" => self
                .command_zone_activation_sources(&self.state.players[player_index].id)
                .into_iter()
                .find(|card| card.instance_id == instance_id),
            _ => None,
        }
        .ok_or_else(|| EngineError::new("activation source is no longer in its declared zone"))?;
        let rule_index = action
            .decisions
            .get("abilityRuleIndex")
            .and_then(Value::as_u64)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| EngineError::new("activation has no rule index"))?;
        let rule = source
            .definition
            .printed_rules()
            .get(rule_index)
            .filter(|rule| {
                (activated_rule_supported(rule) || mana_rule_supported(rule))
                    && activated_rule_usable_from_zone(rule, zone_name)
            })
            .cloned()
            .ok_or_else(|| EngineError::new("off-battlefield activation is not executable"))?;
        let prepared_cost_payment = self.prepare_activated_cost_payment(action, &rule)?;
        self.with_activated_cost_rollback(&prepared_cost_payment, |engine| {
            let cost_stack_start = engine.state.stack.len();
            if mana_rule_supported(&rule) {
                engine.apply_activated_discard_costs(action, &rule, Some(&mut *provider))?;
                engine.apply_activated_exile_source_costs(action, &rule)?;
                engine.apply_activated_chosen_object_costs(action, &rule, Some(&mut *provider))?;
                let tapped_sources =
                    engine.apply_payment(player_index, action, Some(&mut *provider))?;
                engine.pay_activated_counter_costs(action, &rule, provider)?;
                let pending_cost_triggers = engine.state.stack.split_off(cost_stack_start);
                let committed_cost_payment = engine
                    .commit_activated_cost_payment(&prepared_cost_payment, Some(&mut *provider))?;
                let mana_symbols = action
                    .decisions
                    .get("offBattlefieldManaProduced")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>();
                let spend_restriction = action
                    .decisions
                    .get("offBattlefieldManaSpendRestriction")
                    .cloned();
                for symbol in &mana_symbols {
                    engine.drain_linked_exile_returns(provider)?;
                    engine.state.players[player_index]
                        .mana_pool
                        .push(FloatingMana {
                            symbol: symbol.clone(),
                            spend_restriction: spend_restriction.clone(),
                        });
                }
                engine.state.stack.extend(pending_cost_triggers);
                engine.publish_activated_cost_payment(committed_cost_payment);
                engine.drain_linked_exile_returns(provider)?;
                engine.record_event(
                    "manaAbilityActivated",
                    Some(action.player_id.clone()),
                    Some(source.instance_id.clone()),
                    json!({
                        "mana": mana_symbols,
                        "sourceZone": zone_name,
                        "spendRestriction": spend_restriction,
                    }),
                );
                engine.enqueue_mana_ability_activated_triggers(&source, &mana_symbols, false);
                for tapped_source in tapped_sources {
                    engine.enqueue_permanent_tapped_triggers(&tapped_source);
                }
                engine.check_state_based_actions_with_provider(Some(provider))?;
                return Ok(());
            }
            // Activation costs may be paid in any order. Move an
            // off-battlefield source out of its declared zone before
            // activating mana sources so a nested mana activation or
            // trigger cannot invalidate the source halfway through
            // paying Channel-style costs.
            engine.apply_activated_discard_costs(action, &rule, Some(&mut *provider))?;
            engine.apply_activated_exile_source_costs(action, &rule)?;
            engine.apply_activated_return_costs(action, &rule)?;
            engine.apply_activated_move_costs(action, &rule)?;
            engine.apply_activated_chosen_object_costs(action, &rule, Some(&mut *provider))?;
            let tapped_sources =
                engine.apply_payment(player_index, action, Some(&mut *provider))?;
            engine.pay_activated_counter_costs(action, &rule, provider)?;
            engine.record_hand_activation_use(
                player_index,
                zone_name,
                instance_id,
                &rule,
                rule_index,
            );
            let pending_cost_triggers = engine.state.stack.split_off(cost_stack_start);
            let committed_cost_payment = engine
                .commit_activated_cost_payment(&prepared_cost_payment, Some(&mut *provider))?;
            engine.stack_sequence += 1;
            let stack_id = format!("stack:{}", engine.stack_sequence);
            let stack_targets = Self::activated_effect_targets(&rule, &action.targets);
            let stack_targets = engine.settle_activation_choosers(
                provider,
                &rule,
                &source,
                &action.player_id,
                &stack_id,
                stack_targets,
            )?;
            engine.state.stack.push(StackObject {
                id: stack_id.clone(),
                controller: action.player_id.clone(),
                card: source.clone(),
                cant_be_countered: false,
                exile_on_leave_stack: false,
                ability_kind: Some("activatedAbility".to_string()),
                ability_rule: Some(rule.clone()),
                decisions: attacking_entry::with_cost_attack_references(
                    action.decisions.clone(),
                    &rule,
                    &action.targets,
                ),
                targets: stack_targets.clone(),
            });
            engine.state.stack.extend(pending_cost_triggers);
            engine.publish_activated_cost_payment(committed_cost_payment);
            for source in tapped_sources {
                engine.enqueue_permanent_tapped_triggers(&source);
            }
            engine.drain_linked_exile_returns(provider)?;
            let mut activation_detail = json!({
                "cardName": source.definition.name,
                "objectKind": "activatedAbility",
                "sourceZone": zone_name,
                "stackId": stack_id,
                "abilityDigest": resolution_records::ability_digest(&rule),
            });
            resolution_records::add_announced_choices(
                &mut activation_detail,
                &stack_targets,
                &action.decisions,
            );
            engine.record_event(
                "activatedAbilityPutOnStack",
                Some(action.player_id.clone()),
                Some(source.instance_id.clone()),
                activation_detail,
            );
            engine.enqueue_nonmana_ability_activated_triggers(&action.player_id, &stack_id);
            engine.publish_committed_crime(&stack_id, &stack_targets);
            engine.enqueue_targeting_triggers(&stack_id, &stack_targets)?;
            if cycling_activation(&rule) {
                // A cycling ability with nonmana costs (CR 702.29a) is
                // activated like any hand ability; its discard is the cycle.
                engine.publish_cycle(action, &source, &stack_id)?;
                engine.check_state_based_actions_with_provider(Some(provider))?;
            }
            return Ok(());
        })
    }

    /// Cycles a card from hand.
    pub(super) fn apply_cycling(
        &mut self,
        action: &LegalAction,
        provider: &mut dyn DecisionProvider,
        player_index: usize,
    ) -> Result<(), EngineError> {
        let instance_id = action
            .card_instance_id
            .as_deref()
            .ok_or_else(|| EngineError::new("cycling has no source card"))?;
        let card_index = self.hand_position(player_index, instance_id)?;
        let source = self.state.players[player_index].hand[card_index].clone();
        let rule_index = action
            .decisions
            .get("abilityRuleIndex")
            .and_then(Value::as_u64)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| EngineError::new("cycling has no rule index"))?;
        let ability = source
            .definition
            .printed_rules()
            .get(rule_index)
            .filter(|rule| {
                value_kind(rule) == Some("keywordAbility")
                    && cycling_ability_supported(&rule["ability"])
            })
            .map(|rule| rule["ability"].clone())
            .ok_or_else(|| EngineError::new("cycling rule is not executable"))?;
        let tapped_sources = self.apply_payment(player_index, action, Some(&mut *provider))?;
        let (card, graveyard_destination) = self.take_hand_card_for_discard_with(
            player_index,
            card_index,
            Some(&mut *provider as &mut dyn DecisionProvider),
        )?;
        self.put_owned_card_into_prepared_graveyard(player_index, card, graveyard_destination)?;
        self.stack_sequence += 1;
        let stack_id = format!("stack:{}", self.stack_sequence);
        self.state.stack.push(StackObject {
            id: stack_id.clone(),
            controller: action.player_id.clone(),
            card: source.clone(),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: Some("activatedAbility".to_string()),
            ability_rule: Some(json!({
                "kind": "activatedAbility",
                "source": { "kind": "self" },
                "effects": ability["effects"].clone(),
            })),
            decisions: action.decisions.clone(),
            targets: BTreeMap::new(),
        });
        for source in tapped_sources {
            self.enqueue_permanent_tapped_triggers(&source);
        }
        self.publish_cycle(action, &source, &stack_id)?;
        self.check_state_based_actions_with_provider(Some(provider))?;
        Ok(())
    }

    /// Publishes one cycle of `source` whose ability is `stack_id` (CR
    /// 702.29a): the cycle event, the card's own `when you cycle this card`
    /// triggers, then the discard and its observers.
    fn publish_cycle(
        &mut self,
        action: &LegalAction,
        source: &CardInstance,
        stack_id: &str,
    ) -> Result<(), EngineError> {
        self.record_event(
            "cardCycled",
            Some(action.player_id.clone()),
            Some(source.instance_id.clone()),
            json!({
                "cardName": source.definition.name,
                "objectKind": "activatedAbility",
                "stackId": stack_id,
            }),
        );
        for rule in source
            .definition
            .printed_rules()
            .iter()
            .filter(|rule| {
                // `When you cast or cycle this card`: the cycling branch of
                // an occurrence union observes the same cycle.
                triggered_rule_supported(rule)
                    && triggered_event_variants(&rule["event"])
                        .iter()
                        .any(|event| value_kind(event) == Some("sourceCycled"))
            })
            .cloned()
            .collect::<Vec<_>>()
        {
            self.put_triggered_ability_on_stack_with_decisions(
                source,
                rule,
                action.decisions.clone(),
            );
            self.check_quantity_failure()?;
        }
        self.publish_cycling_card_actions(&action.player_id, source);
        self.check_quantity_failure()
    }

    /// Cycles a card from hand by landcycling or typecycling.
    pub(super) fn apply_typed_cycling(
        &mut self,
        action: &LegalAction,
        provider: &mut dyn DecisionProvider,
        player_index: usize,
        typed_cycling_kind: &str,
    ) -> Result<(), EngineError> {
        let instance_id = action
            .card_instance_id
            .as_deref()
            .ok_or_else(|| EngineError::new("typed cycling has no source"))?;
        let card_index = self.hand_position(player_index, instance_id)?;
        let source = self.state.players[player_index].hand[card_index].clone();
        let rule_index = action
            .decisions
            .get("abilityRuleIndex")
            .and_then(Value::as_u64)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| EngineError::new("typed cycling has no rule index"))?;
        let ability = source
            .definition
            .printed_rules()
            .get(rule_index)
            .filter(|rule| {
                value_kind(rule) == Some("keywordAbility")
                    && if typed_cycling_kind == "basicLandcycling" {
                        paid_hand_keyword_supported(&rule["ability"], "basicLandcycling")
                    } else {
                        typecycling_ability_supported(&rule["ability"])
                    }
            })
            .map(|rule| rule["ability"].clone())
            .ok_or_else(|| EngineError::new("typed cycling rule is not executable"))?;
        let tapped_sources = self.apply_payment(player_index, action, Some(&mut *provider))?;
        let (card, graveyard_destination) = self.take_hand_card_for_discard_with(
            player_index,
            card_index,
            Some(&mut *provider as &mut dyn DecisionProvider),
        )?;
        self.put_owned_card_into_prepared_graveyard(player_index, card, graveyard_destination)?;
        self.stack_sequence += 1;
        let stack_id = format!("stack:{}", self.stack_sequence);
        self.state.stack.push(StackObject {
            id: stack_id.clone(),
            controller: action.player_id.clone(),
            card: source.clone(),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: Some("activatedAbility".to_string()),
            ability_rule: Some(json!({
                "kind": "activatedAbility",
                "source": { "kind": "self" },
                "costs": [{ "kind": "payMana", "manaCost": "{0}" }],
                "effects": ability["effects"].clone(),
            })),
            decisions: action.decisions.clone(),
            targets: BTreeMap::new(),
        });
        for source in tapped_sources {
            self.enqueue_permanent_tapped_triggers(&source);
        }
        self.record_event(
            "cardTypecycled",
            Some(action.player_id.clone()),
            Some(source.instance_id.clone()),
            json!({
                "cardName": source.definition.name,
                "objectKind": "activatedAbility",
                "stackId": stack_id,
            }),
        );
        self.publish_cycling_card_actions(&action.player_id, &source);
        self.check_quantity_failure()?;
        self.check_state_based_actions_with_provider(Some(provider))?;
        Ok(())
    }
}
