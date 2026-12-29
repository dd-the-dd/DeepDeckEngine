//! Turn structure: step transitions, the untap/draw/cleanup steps and the
//! public turn-running facade.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn transition_to_step(&mut self, step: GameStep) {
        if self.state.step != step {
            if step == GameStep::EndStep {
                let active_player_id = self.state.players[self.state.active_player].id.clone();
                self.state.permissions.retain(|permission| {
                    permission["expiresAtEndStepOf"].as_str() != Some(active_player_id.as_str())
                });
            }
            self.empty_mana_pools_as_step_ends(&step);
            self.state.step = step;
            self.update_controlled_combat_phase();
        }
    }

    pub(in crate::engine) fn start_turn(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        self.with_quantity_transaction(|engine| engine.start_turn_quantity_inner(provider))
    }

    fn start_turn_quantity_inner(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        // A new turn ends any position entry that was not resumed.
        self.turn_entry = None;
        self.clear_combat_state();
        self.transition_to_step(GameStep::Untap);
        self.state.priority_player = None;
        let active = self.state.active_player;
        let active_player_id = self.state.players[active].id.clone();
        // CR 611.2a: `until your next turn` effects end as that turn begins.
        self.end_object_turn_lifetimes(&active_player_id);
        let phase_in_prevented = self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("preventPhaseIn")
                && modifier["sourceCardInstanceId"]
                    .as_str()
                    .is_some_and(|instance_id| self.permanent_position(instance_id).is_some())
        });
        // CR 702.26a: read before anything phases in this step.
        let phasing_out = self.permanents_phasing_out_for(&active_player_id);
        let mut phased_in = Vec::new();
        for player in &mut self.state.players {
            for permanent in &mut player.battlefield {
                permanent.flags.remove("enteredThisTurn");
                // CR 702.26g: an indirectly phased-out permanent phases in
                // only along with the permanent it is attached to.
                if permanent.controller == active_player_id
                    && !phase_in_prevented
                    && !permanent
                        .flags
                        .get(phasing::PHASED_OUT_INDIRECTLY)
                        .copied()
                        .unwrap_or(false)
                    && permanent.flags.remove("phasedOut").unwrap_or(false)
                {
                    phased_in.push(permanent.instance_id.clone());
                }
            }
        }
        for instance_id in phased_in {
            self.record_event(
                "permanentPhasedIn",
                Some(active_player_id.clone()),
                Some(instance_id.clone()),
                json!({}),
            );
            self.ensure_prepared_spell_copy(&instance_id)?;
            self.phase_in_indirect_attachments(&instance_id)?;
        }
        self.phase_out_phasing_permanents(&phasing_out);
        // CR 502.2: day and night change after phasing, before untapping.
        self.untap_step_day_night_check();
        let definition_restorations = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("restoreDefinitionAtTurnStart")
                    && modifier["expiresAtTurnStart"].as_str() == Some(active_player_id.as_str())
            })
            .filter_map(|modifier| {
                Some((
                    modifier["cardInstanceId"].as_str()?.to_string(),
                    serde_json::from_value::<CardDefinition>(
                        modifier["originalDefinition"].clone(),
                    )
                    .ok()?,
                ))
            })
            .collect::<Vec<_>>();
        for (instance_id, definition) in definition_restorations {
            if let Some((player_index, card_index)) = self.permanent_position(&instance_id) {
                self.state.players[player_index].battlefield[card_index].definition =
                    definition.into();
            }
        }
        self.state.rule_modifiers.retain(|modifier| {
            !(value_kind(modifier) == Some("restoreDefinitionAtTurnStart")
                && modifier["expiresAtTurnStart"].as_str() == Some(active_player_id.as_str()))
                && !(matches!(
                    value_kind(modifier),
                    Some("destroyCreatureDamagingPermanent" | "goaded")
                ) && modifier["expiresAtTurnOfPlayer"].as_str()
                    == Some(active_player_id.as_str())
                    && modifier["installedTurn"]
                        .as_u64()
                        .is_some_and(|turn| turn < u64::from(self.state.turn_number)))
                && !(matches!(
                    value_kind(modifier),
                    Some(
                        "protectionFromEverything"
                            | "grantedPlayerKeyword"
                            | "temporaryProtection"
                            | "temporaryActivationProhibition"
                            | "lifeTotalCannotChange"
                            | "preventPlayerDamage"
                            | "playerActionRestriction"
                    )
                ) && modifier["expiresAtTurnStart"].as_str()
                    == Some(active_player_id.as_str()))
                && !(value_kind(modifier) == Some("prohibitCastFromNonHand")
                    && modifier["expiresAtTurnStart"].as_str() == Some(active_player_id.as_str()))
                && !(matches!(
                    value_kind(modifier),
                    Some("delayedTriggeredAbility" | "delayedOpponentAttackTrigger")
                ) && modifier["expiresAtTurnStart"].as_str()
                    == Some(active_player_id.as_str())
                    && modifier["installedTurn"]
                        .as_u64()
                        .is_some_and(|turn| turn < u64::from(self.state.turn_number)))
        });
        let optional_untap_ids = self
            .shared_battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                source.controller == active_player_id
                    && source.tapped
                    && value_kind(modifier) == Some("optionalUntap")
            })
            .map(|(source, _)| source.instance_id.clone())
            .collect::<BTreeSet<_>>();
        let mut remain_tapped = BTreeSet::new();
        for instance_id in optional_untap_ids {
            let name = self.card_name_for_instance(&instance_id);
            let options = vec![
                LegalAction {
                    id: format!("untap:{instance_id}"),
                    kind: ActionKind::ChooseResolution,
                    player_id: active_player_id.clone(),
                    label: format!("Untap {name}"),
                    card_instance_id: Some(instance_id.clone()),
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::from([("untap".to_string(), Value::Bool(true))]),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                },
                LegalAction {
                    id: format!("keepTapped:{instance_id}"),
                    kind: ActionKind::ChooseResolution,
                    player_id: active_player_id.clone(),
                    label: format!("Keep {name} tapped"),
                    card_instance_id: Some(instance_id.clone()),
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::from([("untap".to_string(), Value::Bool(false))]),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                },
            ];
            let choice = self.choose_action(
                provider,
                EngineDecisionRequest {
                    decided_by_player_id: None,
                    id: format!("optionalUntap:{}:{instance_id}", self.state.turn_number),
                    kind: DecisionKind::ReplacementChoice,
                    player_id: active_player_id.clone(),
                    source_card: self.permanent_position(&instance_id).map(
                        |(player_index, card_index)| {
                            self.state.players[player_index].battlefield[card_index].clone()
                        },
                    ),
                    source_card_instance_id: Some(instance_id.clone()),
                    choice: None,
                    options,
                },
            )?;
            if choice.decisions.get("untap").and_then(Value::as_bool) == Some(false) {
                remain_tapped.insert(instance_id);
            }
        }
        let other_untap_ids = self.static_other_player_untap_ids(&active_player_id);
        let mut attempted_other_untaps = BTreeSet::new();
        for instance_id in other_untap_ids {
            if attempted_other_untaps.insert(instance_id.clone()) {
                self.attempt_untap_permanent(&instance_id);
            }
        }
        remain_tapped.extend(
            self.state.players[active]
                .battlefield
                .iter()
                .filter(|permanent| {
                    permanent
                        .flags
                        .get("doesNotUntap")
                        .copied()
                        .unwrap_or(false)
                        || self.static_modifier_applies_to("doesNotUntap", permanent)
                        || self.state.rule_modifiers.iter().any(|modifier| {
                            value_kind(modifier) == Some("doesNotUntapWhileSourceControlled")
                                && modifier["cardInstanceId"].as_str()
                                    == Some(permanent.instance_id.as_str())
                                && modifier["sourceCardInstanceId"].as_str().is_some_and(
                                    |source_id| self.permanent_position(source_id).is_some(),
                                )
                        })
                        || self.source_state_untap_restriction_holds(permanent)
                })
                .map(|permanent| permanent.instance_id.clone()),
        );
        let skip_next_untap = self.next_untap_step_restricted(&active_player_id);
        remain_tapped.extend(skip_next_untap.iter().cloned());
        self.skip_untap_step_if_scheduled(active, &mut remain_tapped);
        self.skip_untap_step_by_static_rule(active, &mut remain_tapped);
        self.expire_next_untap_restrictions(&active_player_id, &skip_next_untap);
        let candidates = self.state.players[active]
            .battlefield
            .iter()
            .filter(|permanent| !remain_tapped.contains(&permanent.instance_id))
            .map(|permanent| permanent.instance_id.clone())
            .collect::<Vec<_>>();
        let candidates = self.apply_static_untap_limits(provider, &active_player_id, candidates)?;
        let mut untapped_permanent_ids = Vec::new();
        for instance_id in candidates {
            if self.attempt_untap_permanent(&instance_id)
                == untap_attempt::UntapAttemptOutcome::Untapped
            {
                untapped_permanent_ids.push(instance_id);
            }
        }
        let retained = self.damage_retaining_permanents();
        for permanent in &mut self.state.players[active].battlefield {
            permanent.summoning_sick = false;
            if !retained.contains(&permanent.instance_id) {
                permanent.damage_marked = 0;
            }
        }
        let active_player_id = self.state.players[active].id.clone();
        self.state.players[active].land_plays_remaining =
            1_i32.saturating_add(self.additional_land_play_count(&active_player_id));
        self.record_event(
            "permanentsUntapped",
            Some(self.state.players[active].id.clone()),
            None,
            json!({
                "count": untapped_permanent_ids.len(),
                "permanentIds": untapped_permanent_ids,
            }),
        );
        self.refresh_control_effects();
        self.record_event(
            "turnStarted",
            Some(self.state.players[active].id.clone()),
            None,
            json!({}),
        );
        self.transition_to_step(GameStep::Upkeep);
        Ok(())
    }

    fn begin_draw_step(&mut self, provider: &mut dyn DecisionProvider) -> Result<(), EngineError> {
        let active = self.state.active_player;
        self.transition_to_step(GameStep::Draw);
        self.enqueue_step_triggers("draw");
        let skips_first_draw = self.state.players.len() == 2
            && self.state.turn_number == 1
            && active == self.starting_player;
        let player_id = self.state.players[active].id.clone();
        let skips_draw_step = self
            .player_has_battlefield_static_modifier(&player_id, "skipDrawStep")
            || self.consume_skipped_turn_part(&player_id, "drawStep");
        if !skips_first_draw && !skips_draw_step {
            self.draw_cards_with_replacements(&player_id, 1, provider)?;
            self.check_state_based_actions_with_provider(Some(provider))?;
        } else if skips_draw_step {
            self.record_event(
                "drawStepSkipped",
                Some(player_id),
                None,
                json!({ "reason": "staticAbility" }),
            );
        }
        Ok(())
    }

    pub(in crate::engine) fn cleanup(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        self.transition_to_step(GameStep::Cleanup);
        let active = self.state.active_player;
        let active_player_id = self.state.players[active].id.clone();
        let no_maximum_hand_size = self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("noMaximumHandSize")
                && modifier["playerId"].as_str() == Some(active_player_id.as_str())
        }) || self.battlefield_static_modifiers().into_iter().any(
            |(source, modifier)| {
                value_kind(&modifier) == Some("noMaximumHandSize")
                    && source.controller == active_player_id
            },
        );
        let configured_maximum_hand_size = self
            .battlefield_static_modifiers()
            .into_iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("maximumHandSize")
                    && self.event_player_reference_matches(
                        &modifier["player"],
                        source,
                        &active_player_id,
                    )
            })
            .filter_map(|(_, modifier)| integer_value(&modifier["amount"]))
            .filter_map(|amount| usize::try_from(amount).ok())
            .last();
        let maximum_hand_size = if no_maximum_hand_size {
            usize::MAX
        } else {
            configured_maximum_hand_size.unwrap_or(self.state.players[active].max_hand_size)
        };
        let maximum_hand_size =
            self.static_adjusted_maximum_hand_size(&active_player_id, maximum_hand_size);
        while self.state.players[active].hand.len() > maximum_hand_size {
            let player_id = self.state.players[active].id.clone();
            let options = self.state.players[active]
                .hand
                .iter()
                .map(|card| LegalAction {
                    id: format!("discard:{}", card.instance_id),
                    kind: ActionKind::Discard,
                    player_id: player_id.clone(),
                    label: format!("Discard {}", card.definition.name),
                    card_instance_id: Some(card.instance_id.clone()),
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::new(),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                })
                .collect::<Vec<_>>();
            let action = self.choose_action(
                provider,
                EngineDecisionRequest {
                    decided_by_player_id: None,
                    id: format!(
                        "cleanupDiscard:{}:{}",
                        self.state.turn_number,
                        self.state.players[active].hand.len()
                    ),
                    kind: DecisionKind::Discard,
                    player_id: player_id.clone(),
                    source_card: None,
                    source_card_instance_id: None,
                    choice: None,
                    options,
                },
            )?;
            if action.kind != ActionKind::Discard {
                return Err(EngineError::new(
                    "cleanup decision returned a non-discard action",
                ));
            }
            let instance_id = action
                .card_instance_id
                .as_deref()
                .ok_or_else(|| EngineError::new("discard action has no card"))?;
            let card_index = self.hand_position(active, instance_id)?;
            let (card, graveyard_destination) = self.take_hand_card_for_discard_with(
                active,
                card_index,
                Some(&mut *provider as &mut dyn DecisionProvider),
            )?;
            let card_id = card.instance_id.clone();
            self.put_owned_card_into_prepared_graveyard(active, card, graveyard_destination)?;
            eprintln!(
                "[engine-progress] cleanup-discard turn={} player={} card={} handAfter={}",
                self.state.turn_number,
                player_id,
                card_id,
                self.state.players[active].hand.len(),
            );
            self.record_event(
                "cardDiscarded",
                Some(player_id.clone()),
                Some(card_id),
                json!({ "reason": "cleanup" }),
            );
            self.enqueue_card_discarded_triggers(&player_id);
            eprintln!(
                "[engine-progress] cleanup-discard-complete turn={} player={} stack={}",
                self.state.turn_number,
                player_id,
                self.state.stack.len(),
            );
        }
        let turn_number = self.state.turn_number;
        let remove_avatar_subtype = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("removeAvatarSubtypeAtCleanup")
                    && modifier["expiresAfterTurn"].as_u64() == Some(u64::from(turn_number))
            })
            .filter_map(|modifier| modifier["cardInstanceId"].as_str())
            .map(ToOwned::to_owned)
            .collect::<BTreeSet<_>>();
        let temporary_copy_restorations = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("temporaryCopyUntilEndOfTurn")
                    && modifier["expiresAfterTurn"].as_u64() == Some(u64::from(turn_number))
            })
            .filter_map(|modifier| {
                Some((
                    modifier["cardInstanceId"].as_str()?.to_string(),
                    serde_json::from_value::<CardDefinition>(
                        modifier["originalDefinition"].clone(),
                    )
                    .ok()?,
                ))
            })
            .collect::<BTreeMap<_, _>>();
        let temporary_creature_restorations = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("temporaryCreatureUntilEndOfTurn")
                    && modifier["expiresAfterTurn"].as_u64() == Some(u64::from(turn_number))
            })
            .filter_map(|modifier| {
                Some((
                    modifier["cardInstanceId"].as_str()?.to_string(),
                    serde_json::from_value::<CardDefinition>(
                        modifier["originalDefinition"].clone(),
                    )
                    .ok()?,
                ))
            })
            .collect::<BTreeMap<_, _>>();
        let type_line_restorations = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("restoreTypeLineAtCleanup")
                    && modifier["expiresAfterTurn"].as_u64() == Some(u64::from(turn_number))
            })
            .filter_map(|modifier| {
                Some((
                    modifier["cardInstanceId"].as_str()?.to_string(),
                    modifier["originalTypeLine"].as_str()?.to_string(),
                ))
            })
            .collect::<BTreeMap<_, _>>();
        // CR 514.2: a static rule may keep marked damage.
        let retained = self.damage_retaining_permanents();
        for player in &mut self.state.players {
            for permanent in &mut player.battlefield {
                if !retained.contains(&permanent.instance_id) {
                    permanent.damage_marked = 0;
                }
                permanent.power_modifier = 0;
                permanent.toughness_modifier = 0;
                if permanent.definition.printed_rules().iter().any(|rule| {
                    value_kind(rule) == Some("temporaryCrewCreature")
                        && rule["temporaryUntilTurn"].as_u64() == Some(u64::from(turn_number))
                }) && let Some(printed) = &permanent.printed_definition
                {
                    permanent.definition.type_line = printed.type_line.clone();
                }
                if remove_avatar_subtype.contains(&permanent.instance_id) {
                    permanent.definition.type_line = permanent
                        .definition
                        .type_line
                        .strip_suffix(" Avatar")
                        .unwrap_or(&permanent.definition.type_line)
                        .to_string();
                }
                if permanent
                    .flags
                    .remove("temporaryCopyUntilEndOfTurn")
                    .unwrap_or(false)
                    && let Some(original_definition) =
                        temporary_copy_restorations.get(&permanent.instance_id)
                {
                    permanent.definition = original_definition.clone().into();
                    permanent.printed_definition = None;
                }
                if let Some(original_definition) =
                    temporary_creature_restorations.get(&permanent.instance_id)
                {
                    permanent.definition = original_definition.clone().into();
                }
                if let Some(original_type_line) = type_line_restorations.get(&permanent.instance_id)
                {
                    permanent.definition.type_line = original_type_line.clone();
                }
                permanent.definition.printed_rules_mut().retain(|rule| {
                    rule["temporaryUntilTurn"].as_u64() != Some(u64::from(turn_number))
                });
            }
        }
        self.state.permissions.retain(|permission| {
            permission["expiresAfterTurn"]
                .as_u64()
                .is_none_or(|expires| expires > u64::from(turn_number))
        });
        let active_player_id = self.state.players[self.state.active_player].id.clone();
        let control_restorations = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                (value_kind(modifier) == Some("controlUntilEndOfTurn")
                    && modifier["expiresAfterTurn"].as_u64() == Some(u64::from(turn_number)))
                    || (value_kind(modifier) == Some("controlUntilEndOfNextTurn")
                        && modifier["playerId"].as_str() == Some(active_player_id.as_str())
                        && modifier["installedTurn"]
                            .as_u64()
                            .is_some_and(|installed| installed < u64::from(turn_number)))
            })
            .filter_map(|modifier| {
                Some((
                    modifier["cardInstanceId"].as_str()?.to_string(),
                    modifier["originalController"].as_str()?.to_string(),
                ))
            })
            .collect::<Vec<_>>();
        for (instance_id, original_controller) in control_restorations {
            if self
                .change_permanent_controller(&instance_id, &original_controller)?
                .is_some()
            {
                self.record_event(
                    "controlChanged",
                    Some(original_controller),
                    Some(instance_id),
                    json!({ "restored": true, "reason": "endOfTurn" }),
                );
            }
        }
        self.clear_permanent_flags_until_end_of_turn();
        self.state.rule_modifiers.retain(|modifier| {
            (modifier["expiresAfterTurn"]
                .as_u64()
                .is_none_or(|expires| expires > u64::from(turn_number)))
                && !(value_kind(modifier) == Some("controlUntilEndOfNextTurn")
                    && modifier["playerId"].as_str() == Some(active_player_id.as_str())
                    && modifier["installedTurn"]
                        .as_u64()
                        .is_some_and(|installed| installed < u64::from(turn_number)))
        });
        self.state.priority_player = None;
        Ok(())
    }

    pub(in crate::engine) fn finish_forced_turn(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<bool, EngineError> {
        if !self.force_end_turn {
            return Ok(false);
        }
        self.force_end_turn = false;
        self.clear_combat_state();
        let ended_by_effect = std::mem::take(&mut self.turn_ended_by_effect);
        if ended_by_effect {
            // CR 723.1b: anything put on the stack after the effect.
            self.exile_stack_for_turn_end("stackObjectExiledByTurnEnd", "endTurnEffect")?;
        } else {
            self.exile_stack_for_turn_end("stackObjectExiledForDecisionLoop", "forcedTurnEnd")?;
        }
        self.resolve_commander_zone_choices(provider)?;
        self.run_cleanup_steps(provider)?;
        self.record_event(
            if ended_by_effect {
                "turnEndedByEffect"
            } else {
                "decisionLoopTurnEnded"
            },
            self.state
                .players
                .get(self.state.active_player)
                .map(|player| player.id.clone()),
            None,
            json!({}),
        );
        Ok(true)
    }

    fn execute_turn(&mut self, provider: &mut dyn DecisionProvider) -> Result<(), EngineError> {
        self.with_quantity_transaction(|engine| engine.execute_turn_quantity_inner(provider))
    }

    fn execute_turn_quantity_inner(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        // A configured position resumes its turn inside a step; every later
        // turn starts from the untap step.
        let entry = self.turn_entry.take();
        let runs = |step: GameStep| entry.as_ref().is_none_or(|entry| entry.runs(&step));
        let begins = |step: GameStep| entry.as_ref().is_none_or(|entry| entry.begins(&step));
        if begins(GameStep::Untap) {
            self.start_turn(provider)?;
            if self.state.outcome.is_some() {
                return Ok(());
            }
        }
        if runs(GameStep::Upkeep) {
            // CR 500.11: a skipped upkeep step doesn't happen; nothing triggers
            // at its beginning and no player receives priority in it.
            let active_player_id = self.state.players[self.state.active_player].id.clone();
            if begins(GameStep::Upkeep)
                && self.player_has_battlefield_static_modifier(&active_player_id, "skipUpkeepStep")
            {
                self.record_event("upkeepStepSkipped", Some(active_player_id), None, json!({}));
            } else {
                if begins(GameStep::Upkeep) {
                    self.enqueue_step_triggers("upkeep");
                }
                self.run_priority_window(provider)?;
            }
            if self.finish_forced_turn(provider)? {
                return Ok(());
            }
            if self.state.outcome.is_some() {
                return Ok(());
            }
        }
        if runs(GameStep::Draw) {
            if begins(GameStep::Draw) {
                self.begin_draw_step(provider)?;
            }
            self.run_priority_window(provider)?;
            if self.finish_forced_turn(provider)? {
                return Ok(());
            }
            if self.state.outcome.is_some() {
                return Ok(());
            }
        }
        if runs(GameStep::PrecombatMain) {
            if begins(GameStep::PrecombatMain) {
                self.transition_to_step(GameStep::PrecombatMain);
                self.advance_active_player_sagas(provider)?;
                // CR 505.5: after the lore counters, the active player rolls to
                // visit their Attractions.
                self.roll_to_visit_turn_based_action()?;
                // Unstable Contraptions: then their CRANK! counter moves to the
                // next sprocket and they crank that sprocket's Contraptions.
                self.crank_turn_based_action(provider)?;
                self.enqueue_step_triggers("precombatMain");
                self.enqueue_paradigm_triggers();
            }
            self.run_priority_window(provider)?;
            if self.finish_forced_turn(provider)? {
                return Ok(());
            }
            if self.state.outcome.is_some() {
                return Ok(());
            }
            if self.run_phases_added_after_main_phase(provider)? {
                return Ok(());
            }
        }
        if runs(GameStep::CombatDamage) {
            let resume = entry.clone().filter(|entry| entry.is_inside_combat());
            if self.run_turn_combats(provider, resume)? || self.state.outcome.is_some() {
                return Ok(());
            }
            if self.run_phases_added_after_combat_phase(provider)? {
                return Ok(());
            }
        }
        if runs(GameStep::PostcombatMain) {
            if begins(GameStep::PostcombatMain) {
                self.transition_to_step(GameStep::PostcombatMain);
                self.enqueue_step_triggers("postcombatMain");
            }
            self.run_priority_window(provider)?;
            if self.finish_forced_turn(provider)? {
                return Ok(());
            }
            if self.state.outcome.is_some() {
                return Ok(());
            }
            if self.run_phases_added_after_main_phase(provider)? {
                return Ok(());
            }
        }
        if runs(GameStep::EndStep) {
            if begins(GameStep::EndStep) {
                self.transition_to_step(GameStep::EndStep);
                self.enqueue_step_triggers("endStep");
                self.draw_monarch_card(provider)?;
                self.process_synthetic_destiny(provider)?;
                self.process_end_step_sacrifices(provider)?;
                self.drain_linked_exile_returns(provider)?;
                self.process_end_step_dash_returns()?;
                self.drain_linked_exile_returns(provider)?;
                self.process_end_step_warp()?;
                self.drain_linked_exile_returns(provider)?;
                self.process_end_step_exiles()?;
                self.drain_linked_exile_returns(provider)?;
                self.process_end_step_returns(provider)?;
                self.drain_linked_exile_returns(provider)?;
            }
            self.run_priority_window(provider)?;
            if self.finish_forced_turn(provider)? {
                return Ok(());
            }
            if self.state.outcome.is_some() {
                return Ok(());
            }
        }
        self.run_cleanup_steps(provider)?;
        Ok(())
    }

    /// The turn's combat phase and any additional combat phases; true when an
    /// effect ended the turn. `resume` is a configured position that starts
    /// inside the first combat.
    fn run_turn_combats(
        &mut self,
        provider: &mut dyn DecisionProvider,
        resume: Option<game_position::TurnEntry>,
    ) -> Result<bool, EngineError> {
        let active_player_id = self.state.players[self.state.active_player].id.clone();
        if resume.is_some() {
            self.run_combat_from(provider, resume)?;
        } else {
            let skip_combat = self.state.rule_modifiers.iter().position(|modifier| {
                value_kind(modifier) == Some("skipCombatNextTurn")
                    && modifier["playerId"].as_str() == Some(active_player_id.as_str())
                    && modifier["installedTurn"]
                        .as_u64()
                        .is_some_and(|turn| turn < u64::from(self.state.turn_number))
            });
            if let Some(modifier_index) = skip_combat {
                self.state.rule_modifiers.remove(modifier_index);
                self.record_event(
                    "combatPhasesSkipped",
                    Some(active_player_id.clone()),
                    None,
                    json!({}),
                );
            } else {
                self.run_combat(provider)?;
            }
        }
        if self.finish_forced_turn(provider)? {
            return Ok(true);
        }
        if self.state.outcome.is_some() {
            return Ok(false);
        }
        let mut additional_combat_count = 0;
        while let Some(modifier_index) = self.state.rule_modifiers.iter().position(|modifier| {
            value_kind(modifier) == Some("additionalCombat")
                && modifier["playerId"].as_str() == Some(active_player_id.as_str())
                && modifier["turn"].as_u64() == Some(u64::from(self.state.turn_number))
        }) {
            additional_combat_count += 1;
            if additional_combat_count > MAX_PRIORITY_ACTIONS {
                return Err(EngineError::new("too many additional combat phases"));
            }
            self.run_combat(provider)?;
            if self.finish_forced_turn(provider)? {
                return Ok(true);
            }
            self.state.rule_modifiers.remove(modifier_index);
            if self.state.outcome.is_some() {
                return Ok(false);
            }
        }
        Ok(false)
    }

    pub fn run_until_next_untap<P: DecisionProvider>(
        &mut self,
        provider: &mut P,
        boundary_player_id: &str,
        after_turn: u32,
        max_turns: u32,
    ) -> Result<UntapBoundaryStatus, EngineError> {
        self.run_until_next_untap_dyn(provider, boundary_player_id, after_turn, max_turns)
    }

    pub fn run_until_next_untap_dyn(
        &mut self,
        provider: &mut dyn DecisionProvider,
        boundary_player_id: &str,
        after_turn: u32,
        max_turns: u32,
    ) -> Result<UntapBoundaryStatus, EngineError> {
        if max_turns == 0 {
            return Err(EngineError::new("max_turns must be positive"));
        }
        while self.state.outcome.is_none() && self.state.turn_number <= max_turns {
            if provider.is_cancelled() {
                return Err(EngineError::new("game session cancelled"));
            }
            let active_player_id = self.state.players[self.state.active_player].id.clone();
            if self.state.turn_number > after_turn && active_player_id == boundary_player_id {
                self.start_turn(provider)?;
                return Ok(UntapBoundaryStatus::Reached);
            }
            self.execute_turn(provider)?;
            provider.observe_turn_completed(&self.state);
            if self.state.outcome.is_some() {
                return Ok(UntapBoundaryStatus::GameEnded);
            }
            self.advance_to_next_turn_player();
            self.state.turn_number += 1;
        }
        if self.state.outcome.is_some() {
            Ok(UntapBoundaryStatus::GameEnded)
        } else {
            self.state.status = GameStatus::TurnLimitReached;
            Ok(UntapBoundaryStatus::TurnLimitReached)
        }
    }

    /// Resumes a deterministic scenario at the priority window of an already
    /// started postcombat main phase, then executes following turns normally.
    pub fn run_from_postcombat_main<P: DecisionProvider>(
        &mut self,
        provider: &mut P,
        maximum_turn_number: u32,
    ) -> Result<GameStatus, EngineError> {
        self.run_from_postcombat_main_dyn(provider, maximum_turn_number)
    }

    pub fn run_from_postcombat_main_dyn(
        &mut self,
        provider: &mut dyn DecisionProvider,
        maximum_turn_number: u32,
    ) -> Result<GameStatus, EngineError> {
        self.with_quantity_transaction(|engine| {
            engine.run_from_postcombat_main_quantity_inner(provider, maximum_turn_number)
        })
    }

    fn run_from_postcombat_main_quantity_inner(
        &mut self,
        provider: &mut dyn DecisionProvider,
        maximum_turn_number: u32,
    ) -> Result<GameStatus, EngineError> {
        if self.state.step != GameStep::PostcombatMain {
            return Err(EngineError::new(
                "run_from_postcombat_main requires a postcombat main position",
            ));
        }
        // This entry point resumes the step itself.
        self.turn_entry = None;
        if maximum_turn_number < self.state.turn_number {
            return Err(EngineError::new(
                "maximum_turn_number precedes the deterministic position",
            ));
        }

        self.run_priority_window(provider)?;
        let forced_turn_end = self.finish_forced_turn(provider)?
            || (self.state.outcome.is_none()
                && self.run_phases_added_after_main_phase(provider)?);
        if !forced_turn_end && self.state.outcome.is_none() {
            self.transition_to_step(GameStep::EndStep);
            self.enqueue_step_triggers("endStep");
            self.draw_monarch_card(provider)?;
            self.process_synthetic_destiny(provider)?;
            self.process_end_step_sacrifices(provider)?;
            self.drain_linked_exile_returns(provider)?;
            self.process_end_step_dash_returns()?;
            self.drain_linked_exile_returns(provider)?;
            self.process_end_step_warp()?;
            self.drain_linked_exile_returns(provider)?;
            self.process_end_step_exiles()?;
            self.drain_linked_exile_returns(provider)?;
            self.process_end_step_returns(provider)?;
            self.drain_linked_exile_returns(provider)?;
            self.run_priority_window(provider)?;
            if !self.finish_forced_turn(provider)? && self.state.outcome.is_none() {
                self.run_cleanup_steps(provider)?;
            }
        }
        provider.observe_turn_completed(&self.state);

        if self.state.outcome.is_none() {
            self.state.active_player = self.next_live_player_index(self.state.active_player);
            self.state.turn_number += 1;
        }
        while self.state.outcome.is_none() && self.state.turn_number <= maximum_turn_number {
            if provider.is_cancelled() {
                return Err(EngineError::new("game session cancelled"));
            }
            self.execute_turn(provider)?;
            provider.observe_turn_completed(&self.state);
            if self.state.outcome.is_some() {
                break;
            }
            self.advance_to_next_turn_player();
            self.state.turn_number += 1;
        }
        if self.state.outcome.is_none() {
            self.state.status = GameStatus::TurnLimitReached;
        }
        Ok(self.state.status.clone())
    }

    pub fn run_next_turn<P: DecisionProvider>(
        &mut self,
        provider: &mut P,
        max_turns: u32,
    ) -> Result<GameStatus, EngineError> {
        self.run_next_turn_dyn(provider, max_turns)
    }

    pub fn run_next_turn_dyn(
        &mut self,
        provider: &mut dyn DecisionProvider,
        max_turns: u32,
    ) -> Result<GameStatus, EngineError> {
        if max_turns == 0 {
            return Err(EngineError::new("max_turns must be positive"));
        }
        if self.state.outcome.is_some() {
            return Ok(self.state.status.clone());
        }
        if self.state.turn_number > max_turns {
            self.state.status = GameStatus::TurnLimitReached;
            return Ok(self.state.status.clone());
        }
        if provider.is_cancelled() {
            return Err(EngineError::new("game session cancelled"));
        }

        self.execute_turn(provider)?;
        provider.observe_turn_completed(&self.state);
        if self.state.outcome.is_none() {
            self.advance_to_next_turn_player();
            self.state.turn_number += 1;
            if self.state.turn_number > max_turns {
                self.state.status = GameStatus::TurnLimitReached;
            }
        }
        Ok(self.state.status.clone())
    }

    pub fn run<P: DecisionProvider>(
        &mut self,
        provider: &mut P,
        max_turns: u32,
    ) -> Result<GameStatus, EngineError> {
        self.run_dyn(provider, max_turns)
    }

    pub fn run_dyn(
        &mut self,
        provider: &mut dyn DecisionProvider,
        max_turns: u32,
    ) -> Result<GameStatus, EngineError> {
        if max_turns == 0 {
            return Err(EngineError::new("max_turns must be positive"));
        }
        while self.state.outcome.is_none() && self.state.turn_number <= max_turns {
            self.run_next_turn_dyn(provider, max_turns)?;
        }
        if self.state.outcome.is_none() {
            self.state.status = GameStatus::TurnLimitReached;
        }
        Ok(self.state.status.clone())
    }
}
