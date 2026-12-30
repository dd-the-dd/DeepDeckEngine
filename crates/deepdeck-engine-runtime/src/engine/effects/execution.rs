//! Effect execution and optional actions.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn execute_effects(
        &mut self,
        effects: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        self.check_quantity_failure()?;
        let Some(effects) = effects.as_array() else {
            return Ok(());
        };
        let bound_effects = action_result_readers::bind_instruction_tree(effects);
        let effects: &[Value] = &bound_effects;
        self.drain_linked_exile_returns(provider)?;
        let prohibited_searches =
            self.prohibited_library_search_choices(effects, stack_object, bindings);
        for (index, effect) in effects.iter().enumerate() {
            self.check_quantity_failure()?;
            let narrowed_search;
            let effect =
                match self.prohibited_search_instruction(effect, &prohibited_searches, decisions) {
                    effect_domains::search_prohibition::ProhibitedSearchInstruction::Ordinary => {
                        effect
                    }
                    effect_domains::search_prohibition::ProhibitedSearchInstruction::Skipped => {
                        continue;
                    }
                    effect_domains::search_prohibition::ProhibitedSearchInstruction::Replaced(
                        choice,
                    ) => {
                        narrowed_search = choice;
                        &narrowed_search
                    }
                };
            let event_count_before = self.state.events.len();
            let libraries_before = self
                .state
                .players
                .iter()
                .map(|player| {
                    (
                        player.id.clone(),
                        player
                            .library
                            .iter()
                            .map(|card| card.instance_id.clone())
                            .collect::<Vec<_>>(),
                    )
                })
                .collect::<Vec<_>>();
            let library_records_before = libraries_before
                .iter()
                .map(|(player_id, _)| self.known_library_records(player_id))
                .collect::<Vec<_>>();
            let graveyards_before = if effect_domains::movement_is_owned_by_child_frames(effect) {
                Vec::new()
            } else {
                self.state
                    .players
                    .iter()
                    .map(|player| {
                        (
                            player.id.clone(),
                            player
                                .graveyard
                                .iter()
                                .map(|card| card.instance_id.clone())
                                .collect::<BTreeSet<_>>(),
                        )
                    })
                    .collect::<Vec<_>>()
            };
            let controlled_search = self.begin_controlled_search(effect, stack_object, bindings);
            self.execute_effect(
                effect,
                effects.get(index + 1),
                stack_object,
                bindings,
                decisions,
                provider,
            )?;
            self.finish_controlled_search(controlled_search, effect, decisions)?;
            self.check_quantity_failure()?;
            self.drain_linked_exile_returns(provider)?;
            let arranger = self.library_arranger(effect, stack_object);
            for ((player_id, before), records_before) in
                libraries_before.into_iter().zip(library_records_before)
            {
                let changed = self
                    .player_index(&player_id)
                    .ok()
                    .is_none_or(|player_index| {
                        self.state.players[player_index]
                            .library
                            .iter()
                            .map(|card| card.instance_id.as_str())
                            .ne(before.iter().map(String::as_str))
                    });
                if changed {
                    self.reconcile_known_library_cards(
                        &player_id,
                        &before,
                        &records_before,
                        &arranger,
                    );
                }
            }
            for (player_id, before) in graveyards_before {
                let after = self
                    .player_index(&player_id)
                    .ok()
                    .map(|player_index| {
                        self.state.players[player_index]
                            .graveyard
                            .iter()
                            .map(|card| card.instance_id.clone())
                            .collect::<BTreeSet<_>>()
                    })
                    .unwrap_or_default();
                let left = before.difference(&after).cloned().collect::<Vec<_>>();
                self.enqueue_cards_left_graveyard_triggers(&player_id, &left);
                let already_reported = self.state.events[event_count_before..]
                    .iter()
                    .filter(|event| {
                        event.kind == "cardsEnteredGraveyard"
                            && event.player_id.as_deref() == Some(player_id.as_str())
                    })
                    .flat_map(|event| event.detail["cardIds"].as_array().into_iter().flatten())
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect::<BTreeSet<_>>();
                let entered_ids = after
                    .difference(&before)
                    .filter(|instance_id| !already_reported.contains(*instance_id))
                    .cloned()
                    .collect::<BTreeSet<_>>();
                let entered = self
                    .player_index(&player_id)
                    .ok()
                    .map(|player_index| {
                        self.state.players[player_index]
                            .graveyard
                            .iter()
                            .filter(|card| entered_ids.contains(&card.instance_id))
                            .cloned()
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                self.enqueue_cards_entered_graveyard_triggers(&player_id, &entered);
            }
            if self.state.outcome.is_some() {
                break;
            }
        }
        Ok(())
    }

    pub(in crate::engine) fn resolution_choice_prompt(
        decision_id: &str,
        next_effect: Option<&Value>,
        is_card_order: bool,
    ) -> String {
        let Some(next_effect) =
            next_effect.filter(|effect| value_kind(effect) == Some("moveCards"))
        else {
            return if is_card_order {
                "Order the remaining cards for this effect.".to_string()
            } else {
                "Choose cards for this effect.".to_string()
            };
        };
        let uses_decision = next_effect["cards"]["decisionId"].as_str() == Some(decision_id)
            || next_effect["order"]["decisionId"].as_str() == Some(decision_id);
        if !uses_decision {
            return if is_card_order {
                "Order the remaining cards for this effect.".to_string()
            } else {
                "Choose cards for this effect.".to_string()
            };
        }

        match (
            value_kind(&next_effect["to"]),
            next_effect["to"]["position"].as_str(),
        ) {
            (Some("library"), Some("bottom")) if is_card_order => {
                "Order the remaining cards for the bottom of the library, bottommost first."
                    .to_string()
            }
            (Some("library"), Some("top")) if is_card_order => {
                "Order the cards for the top of the library, topmost first.".to_string()
            }
            (Some("hand"), _) => "Choose cards to put into hand.".to_string(),
            (Some("battlefield"), _) => "Choose cards to put onto the battlefield.".to_string(),
            (Some("graveyard"), _) => "Choose cards to put into the graveyard.".to_string(),
            (Some("exile"), _) => "Choose cards to exile.".to_string(),
            _ if is_card_order => "Order the remaining cards for this effect.".to_string(),
            _ => "Choose cards for this effect.".to_string(),
        }
    }

    pub(in crate::engine) fn exile_from_top_until(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let player_ids = if value_kind(&effect["zone"]["player"]) == Some("opponentsOf") {
            self.state
                .players
                .iter()
                .filter(|player| !player.has_lost && player.id != stack_object.controller)
                .map(|player| player.id.clone())
                .collect::<Vec<_>>()
        } else {
            let Some(player_id) =
                self.resolve_player(&effect["zone"]["player"], stack_object, bindings)
            else {
                return Ok(());
            };
            vec![player_id]
        };
        let threshold = integer_value(&effect["stopWhen"]["right"]).map(|value| value.max(0));
        // `a nonland card with a different name than that spell`: what the
        // filter compares each card with is read once (CR 608.2h).
        let stop_where = effect.get("stopWhere");
        let prepared_stop = stop_where
            .filter(|filter| prepared_card_atoms::filter_has_prepared_card_atom(filter))
            .map(|filter| {
                self.prepare_runtime_object_filter(filter, stack_object, bindings, decisions)
            })
            .transpose()?;
        let mut exiled_ids = Vec::new();
        let mut stopping_card_id = None;
        for player_id in player_ids {
            let player_index = self.player_index(&player_id)?;
            let mut total_mana_value = 0;
            let mut player_exiled_ids = Vec::new();
            loop {
                if threshold.is_some_and(|threshold| total_mana_value >= threshold) {
                    break;
                }
                let Some(card_index) = self.state.players[player_index]
                    .library
                    .len()
                    .checked_sub(1)
                else {
                    break;
                };
                let card = self.take_zone_card_for_movement(player_index, "library", card_index)?;
                total_mana_value += mana_value(&card.definition);
                let stops = match &prepared_stop {
                    Some(filter) => self.runtime_object_filter_matches(
                        runtime_object_filter::ObjectFilterView::Definition(
                            object_predicate::DefinitionView::new(&card.definition),
                        ),
                        filter,
                        stack_object,
                        bindings,
                        decisions,
                    ),
                    None => stop_where.is_some_and(|where_filter| {
                        matches_card_filter(&card.definition, where_filter)
                    }),
                };
                if stops {
                    stopping_card_id = Some(card.instance_id.clone());
                }
                player_exiled_ids.push(card.instance_id.clone());
                exiled_ids.push(card.instance_id.clone());
                self.put_owned_card_into_exile(player_index, card)?;
                if stops {
                    break;
                }
            }
            self.record_event(
                "cardsExiledFromTop",
                Some(player_id),
                Some(stack_object.card.instance_id.clone()),
                json!({
                    "cardIds": player_exiled_ids,
                    "count": player_exiled_ids.len(),
                    "totalManaValue": total_mana_value,
                }),
            );
        }
        if let Some(binding_id) = effect["bind"].as_str() {
            bindings.insert(
                binding_id.to_string(),
                RuntimeBinding::Objects(exiled_ids.clone()),
            );
        }
        if let Some(binding_id) = effect["stopCardBind"].as_str() {
            bindings.insert(
                binding_id.to_string(),
                RuntimeBinding::Objects(stopping_card_id.into_iter().collect()),
            );
        }
        Ok(())
    }

    pub(in crate::engine) fn remove_ephemeral_copy_from_exile(
        &mut self,
        player_index: usize,
        copy_id: &str,
        source_id: &str,
    ) {
        let Some(card_index) = self.state.players[player_index]
            .exile
            .iter()
            .position(|card| card.instance_id == copy_id)
        else {
            return;
        };
        self.state.players[player_index].exile.remove(card_index);
        self.record_event(
            "spellCopyCeasedToExist",
            Some(self.state.players[player_index].id.clone()),
            Some(copy_id.to_string()),
            json!({ "sourceCardInstanceId": source_id, "zone": "exile" }),
        );
    }

    pub(in crate::engine) fn cast_paradigm_copy(
        &mut self,
        stack_object: &StackObject,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let player_index = self.player_index(&stack_object.controller)?;
        self.copy_sequence += 1;
        let copy_id = format!(
            "copy:paradigm:{}:{}",
            stack_object.controller, self.copy_sequence
        );
        let mut flags = BTreeMap::new();
        flags.insert("isSpellCopy".to_string(), true);
        let mut copy = CardInstance {
            instance_id: copy_id.clone(),
            definition: stack_object.card.definition.clone(),
            printed_definition: None,
            owner: stack_object.controller.clone(),
            controller: stack_object.controller.clone(),
            tapped: false,
            summoning_sick: false,
            damage_marked: 0,
            power_modifier: 0,
            toughness_modifier: 0,
            counters: BTreeMap::new(),
            flags,
            battle_protector: None,
            attached_to: None,
        };
        self.admit_new_card_carrier(&mut copy)?;
        self.state.players[player_index].exile.push(copy.clone());
        self.record_event(
            "paradigmCopyCreated",
            Some(stack_object.controller.clone()),
            Some(copy_id.clone()),
            json!({
                "sourceCardInstanceId": stack_object.card.instance_id,
                "zone": "exile",
            }),
        );

        let mut options = self.cast_without_paying_actions(
            player_index,
            std::slice::from_ref(&copy),
            "paradigm",
        )?;
        if options.is_empty() {
            self.remove_ephemeral_copy_from_exile(
                player_index,
                &copy_id,
                &stack_object.card.instance_id,
            );
            return Ok(());
        }
        options.push(LegalAction {
            id: format!("declineParadigm:{copy_id}"),
            kind: ActionKind::ChooseResolution,
            player_id: stack_object.controller.clone(),
            label: "Do not cast the paradigm copy".to_string(),
            card_instance_id: None,
            payment_sources: Vec::new(),
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
            target_order: Vec::new(),
            attacker_id: None,
            blocker_id: None,
        });
        let action = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("paradigmCast:{}", stack_object.id),
                kind: DecisionKind::ResolutionChoice,
                player_id: stack_object.controller.clone(),
                source_card: Some(stack_object.card.clone()),
                source_card_instance_id: Some(stack_object.card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        if action.kind == ActionKind::CastSpell {
            self.apply_priority_action(&action, provider)?;
        } else if action.kind == ActionKind::ChooseResolution {
            self.remove_ephemeral_copy_from_exile(
                player_index,
                &copy_id,
                &stack_object.card.instance_id,
            );
        } else {
            return Err(EngineError::new(
                "paradigm decision returned an invalid action",
            ));
        }
        Ok(())
    }

    pub(in crate::engine) fn optional_action_is_available(
        &self,
        action: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> bool {
        match value_kind(action) {
            Some("exileAbilitySourceFromGraveyard") => self
                .state
                .players
                .iter()
                .flat_map(|player| player.graveyard.iter())
                .any(|card| card.instance_id == stack_object.card.instance_id),
            Some("exileCards") => {
                let Some(count) =
                    integer_value(&action["count"]).and_then(|count| usize::try_from(count).ok())
                else {
                    return false;
                };
                let Some(player_id) =
                    self.resolve_player(&action["from"]["player"], stack_object, bindings)
                else {
                    return false;
                };
                self.player_index(&player_id)
                    .ok()
                    .is_some_and(|player_index| {
                        self.state.players[player_index].graveyard.len() >= count
                    })
            }
            Some("discardCards") => {
                let Some(count) = self
                    .runtime_numeric_expression(
                        &action["count"],
                        stack_object,
                        bindings,
                        &BTreeMap::new(),
                    )
                    .and_then(|count| usize::try_from(count.max(0)).ok())
                else {
                    return false;
                };
                let Some(player_id) =
                    self.resolve_player(&action["player"], stack_object, bindings)
                else {
                    return false;
                };
                self.player_index(&player_id)
                    .ok()
                    .is_some_and(|player_index| {
                        self.state.players[player_index].hand.len() >= count
                    })
            }
            Some("sacrificePermanents") => {
                let Some(count) = card_selection::literal_selection_minimum(action) else {
                    return false;
                };
                let Some(player_id) =
                    self.resolve_player(&action["player"], stack_object, bindings)
                else {
                    return false;
                };
                self.player_index(&player_id)
                    .ok()
                    .is_some_and(|player_index| {
                        self.state.players[player_index]
                            .battlefield
                            .iter()
                            .filter(|card| {
                                !action["excludeSource"].as_bool().unwrap_or(false)
                                    || card.instance_id != stack_object.card.instance_id
                            })
                            .filter(|card| self.permanent_state_matches(card, &action["where"]))
                            .count()
                            >= count
                    })
            }
            // CR 118.3, 608.2d: a cost the payer can't pay is no option.
            Some("payCost") => {
                let Some(payer) = self.resolve_player(&action["player"], stack_object, bindings)
                else {
                    return false;
                };
                // An error is the payment's own to report as it is performed.
                resolution_costs::CostProgram::decode(&action["cost"])
                    .and_then(|program| {
                        self.prepare_resolution_cost_payment(
                            &payer,
                            program,
                            stack_object,
                            bindings,
                            &stack_object.decisions,
                        )
                    })
                    .map_or(true, |prepared| prepared.payable())
            }
            _ => true,
        }
    }

    pub(in crate::engine) fn execute_optional_action(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        // CR 608.2d: an impossible option can't be chosen, so the instruction
        // is not performed and only an `If you don't` outcome follows.
        // A once-each-turn instruction already performed this turn is spent.
        if !self.optional_action_is_available(&effect["action"], stack_object, bindings)
            || self.once_per_turn_spent(effect, stack_object)
        {
            self.record_event(
                "optionalActionUnavailable",
                Some(stack_object.controller.clone()),
                Some(stack_object.card.instance_id.clone()),
                json!({ "action": effect["action"], "stackId": stack_object.id }),
            );
            if let Some(declined) = effect.get("onDeclined") {
                self.execute_effects(declined, stack_object, bindings, decisions, provider)?;
            }
            return Ok(());
        }
        let Some(player_id) = self.resolve_player(&effect["player"], stack_object, bindings) else {
            return Ok(());
        };
        let decision_id = format!(
            "optionalAction:{}:{}",
            stack_object.id,
            self.state.events.len()
        );
        let choice_key = "performOptionalAction".to_string();
        let options = [
            (false, "Decline the optional action".to_string()),
            (
                true,
                match value_kind(&effect["action"]) {
                    Some("exileCards") => format!(
                        "Exile {} cards from your graveyard",
                        integer_value(&effect["action"]["count"]).unwrap_or(0)
                    ),
                    _ => "Perform the optional action".to_string(),
                },
            ),
        ]
        .into_iter()
        .enumerate()
        .map(|(index, (perform, label))| LegalAction {
            id: format!("{decision_id}:{index}"),
            kind: ActionKind::ChooseResolution,
            player_id: player_id.clone(),
            label,
            card_instance_id: Some(stack_object.card.instance_id.clone()),
            payment_sources: Vec::new(),
            decisions: BTreeMap::from([(choice_key.clone(), Value::Bool(perform))]),
            targets: BTreeMap::new(),
            target_order: Vec::new(),
            attacker_id: None,
            blocker_id: None,
        })
        .collect();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: decision_id,
                kind: DecisionKind::ResolutionChoice,
                player_id: player_id.clone(),
                source_card: Some(stack_object.card.clone()),
                source_card_instance_id: Some(stack_object.card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        let chosen = choice
            .decisions
            .get(&choice_key)
            .and_then(Value::as_bool)
            .unwrap_or(false);
        decisions.insert(choice_key, Value::Bool(chosen));
        // CR 608.2c, 603.12: the outcome follows whether the instruction was
        // actually performed, measured by its prepared witness.
        let performed = chosen
            && self.run_measured_instruction(
                effect,
                stack_object,
                bindings,
                decisions,
                provider,
            )?;
        if performed {
            self.record_once_per_turn(effect, stack_object);
            self.execute_effects(
                &effect["onPerformed"],
                stack_object,
                bindings,
                decisions,
                provider,
            )?;
        } else if let Some(declined) = effect.get("onDeclined") {
            self.execute_effects(declined, stack_object, bindings, decisions, provider)?;
        }
        self.record_event(
            "optionalActionChosen",
            Some(player_id),
            Some(stack_object.card.instance_id.clone()),
            json!({ "chosen": chosen, "performed": performed, "stackId": stack_object.id }),
        );
        Ok(())
    }

    pub(in crate::engine) fn exile_cards_from_graveyard(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let count = integer_value(&effect["count"])
            .and_then(|count| usize::try_from(count).ok())
            .ok_or_else(|| EngineError::new("exile-cards effect has an invalid count"))?;
        let player_id = self
            .resolve_player(&effect["from"]["player"], stack_object, bindings)
            .ok_or_else(|| EngineError::new("exile-cards effect has no player"))?;
        let player_index = self.player_index(&player_id)?;
        let candidates = self.state.players[player_index]
            .graveyard
            .iter()
            .map(|card| card.instance_id.clone())
            .collect::<Vec<_>>();
        let decision_id = format!("exileCards:{}:{}", stack_object.id, self.state.events.len());
        let values = Self::resolution_selections(&candidates, count, 128);
        self.make_resolution_decision(
            &decision_id,
            &player_id,
            stack_object,
            DecisionChoice::CardSelection {
                decision_id: decision_id.clone(),
                candidate_card_instance_ids: candidates,
                minimum: count,
                maximum: count,
                prompt: format!("Choose exactly {count} cards to exile."),
                set_constraints: Vec::new(),
            },
            values,
            decisions,
            provider,
        )?;
        let selected = decisions
            .get(&decision_id)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect::<Vec<_>>();
        let mut exiled = Vec::new();
        for instance_id in &selected {
            let Some(card_index) = self.state.players[player_index]
                .graveyard
                .iter()
                .position(|card| card.instance_id == *instance_id)
            else {
                return Err(EngineError::new(
                    "chosen exile card is no longer in the graveyard",
                ));
            };
            exiled.push(self.take_zone_card_for_movement(player_index, "graveyard", card_index)?);
        }
        for card in exiled {
            self.put_owned_card_into_exile(player_index, card)?;
        }
        self.record_event(
            "cardsExiled",
            Some(player_id),
            Some(stack_object.card.instance_id.clone()),
            json!({
                "cardIds": selected,
                "count": selected.len(),
                "from": "graveyard",
                "stackId": stack_object.id,
            }),
        );
        Ok(())
    }

    pub(in crate::engine) fn execute_effect(
        &mut self,
        effect: &Value,
        next_effect: Option<&Value>,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let materialized = self.materialize_resolution_choices(effect, decisions);
        let materialized = self.materialize_bound_filter_operands(
            materialized,
            stack_object,
            bindings,
            decisions,
        )?;
        let effect = materialized.as_ref();
        let bound_lki = self.bound_object_lki_snapshot(effect);
        // One instruction is one simultaneous event (CR 603.2c).
        let scope = self.begin_event_batch();
        let result = self.execute_effect_in_batch(
            effect,
            next_effect,
            stack_object,
            bindings,
            decisions,
            provider,
        );
        let batch = self.event_batches.current_batch();
        self.end_event_batch(scope);
        self.record_bound_object_lki(effect, bound_lki, bindings, decisions);
        // CR 615.5: what a prevention does besides happens immediately after
        // the event it modified.
        self.finish_prevention_riders(batch, result.is_ok(), Some(provider))?;
        result
    }

    pub(in crate::engine) fn execute_effect_in_batch(
        &mut self,
        effect: &Value,
        next_effect: Option<&Value>,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        if self.execute_performed_effect(
            effect,
            next_effect,
            stack_object,
            bindings,
            decisions,
            provider,
        )? {
            return Ok(());
        }
        if self.execute_player_iteration(effect, stack_object, bindings, decisions, provider)? {
            return Ok(());
        }
        if self.execute_program_iteration(effect, stack_object, bindings, decisions, provider)? {
            return Ok(());
        }
        if self.execute_offered_action(effect, stack_object, bindings, decisions, provider)? {
            return Ok(());
        }
        if self.execute_myriad_effect(effect, stack_object, decisions, provider)? {
            return Ok(());
        }
        if self.execute_random_outcome_effect(
            effect,
            stack_object,
            bindings,
            decisions,
            provider,
        )? {
            return Ok(());
        }
        if self.execute_choice_procedure_effect(
            effect,
            stack_object,
            bindings,
            decisions,
            provider,
        )? {
            return Ok(());
        }
        if self.execute_ascend_effect(effect, stack_object, bindings)? {
            return Ok(());
        }
        if self.execute_ability_signal_effect(effect, stack_object, bindings, decisions)? {
            return Ok(());
        }
        if self.execute_direct_life_effect(effect, stack_object, bindings, decisions, provider)? {
            return Ok(());
        }
        if self.execute_explicit_object_sacrifice(
            effect,
            stack_object,
            bindings,
            decisions,
            Some(&mut *provider),
        )? {
            return Ok(());
        }
        if self.execute_created_rule_effect(effect, stack_object, bindings)? {
            return Ok(());
        }
        if self.execute_zone_change_effect(effect, stack_object, bindings, decisions, provider)? {
            return Ok(());
        }

        if self.execute_effect_domain(
            effect,
            next_effect,
            stack_object,
            bindings,
            decisions,
            provider,
        )? {
            return Ok(());
        }
        Err(EngineError::new(format!(
            "unsupported effect reached execution: {}",
            value_kind(effect).unwrap_or("missingKind")
        )))
    }

    pub(in crate::engine) fn deal_damage(
        &mut self,
        target: TargetRef,
        amount: i32,
        source: &str,
    ) -> Result<(), EngineError> {
        self.deal_damage_amount(target, amount, source).map(|_| ())
    }

    fn deal_damage_amount(
        &mut self,
        target: TargetRef,
        amount: i32,
        source: &str,
    ) -> Result<i32, EngineError> {
        self.deal_damage_amount_with_kind(target, amount, source, false)
    }
}
