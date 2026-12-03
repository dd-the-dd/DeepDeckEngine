//! Applying a chosen priority action.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn apply_priority_action_inner(
        &mut self,
        action: &LegalAction,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let player_index = self.player_index(&action.player_id)?;
        match action.kind {
            ActionKind::PlayLand => {
                let instance_id = action
                    .card_instance_id
                    .as_deref()
                    .ok_or_else(|| EngineError::new("land action has no source card"))?;
                let source_zone = action
                    .decisions
                    .get("castSourceZone")
                    .and_then(Value::as_str)
                    .unwrap_or("hand");
                if self
                    .battlefield_entry_admission_for_id(instance_id, source_zone)
                    .is_prohibited()
                {
                    return Err(EngineError::new(
                        "the land card cannot enter the battlefield from its source zone",
                    ));
                }
                let land_graveyard_destination =
                    self.prepare_card_graveyard_destination(instance_id)?;
                let (mut card, movement_source) =
                    self.take_action_source_card(player_index, action)?;
                card_zone_transition::reset_movement_card(&mut card, &movement_source)?;
                if let Some(face_index) = action
                    .decisions
                    .get("splitFaceIndex")
                    .and_then(Value::as_u64)
                    .and_then(|value| usize::try_from(value).ok())
                    && !apply_split_face(&mut card, face_index)
                {
                    return Err(EngineError::new("modal land face is no longer available"));
                }
                card.controller = action.player_id.clone();
                let used_after_play = i32::try_from(
                    self.state
                        .events
                        .iter()
                        .filter(|event| {
                            event.turn_number == self.state.turn_number
                                && event.kind == "landPlayed"
                                && event.player_id.as_deref() == Some(action.player_id.as_str())
                        })
                        .count(),
                )
                .unwrap_or(i32::MAX)
                .saturating_add(1);
                self.state.players[player_index].land_plays_remaining = 1_i32
                    .saturating_add(self.additional_land_play_count(&action.player_id))
                    .saturating_sub(used_after_play)
                    .max(0);
                self.apply_enter_replacements(&mut card, provider)?;
                if card.flags.remove("enterGraveyardInstead").unwrap_or(false) {
                    let card_id = card.instance_id.clone();
                    let destination = if self.put_owned_card_into_prepared_graveyard(
                        player_index,
                        card_zone_transition::OwnedMovementCard {
                            source: movement_source.clone(),
                            card,
                        },
                        land_graveyard_destination,
                    )? {
                        "graveyard"
                    } else {
                        "exile"
                    };
                    self.record_event(
                        "landPlayed",
                        Some(action.player_id.clone()),
                        Some(card_id.clone()),
                        json!({ "enteredBattlefield": false }),
                    );
                    self.record_event(
                        "permanentEntryReplaced",
                        Some(action.player_id.clone()),
                        Some(card_id),
                        json!({ "destination": destination }),
                    );
                    return Ok(());
                }
                card.summoning_sick = true;
                let card_id = card.instance_id.clone();
                self.commit_card_zone_transition(
                    &mut card,
                    &movement_source,
                    &card_zone_transition::ObjectZone::Battlefield,
                    card_zone_transition::ObjectTransitionReason::Move,
                )?;
                let trigger_source = card.clone();
                self.state.players[player_index].battlefield.push(card);
                if matches!(
                    movement_source.zone,
                    card_zone_transition::ObjectZone::Graveyard(_)
                ) {
                    self.enqueue_cards_left_graveyard_triggers(
                        &movement_source.storage_player_id,
                        &[card_id.clone()],
                    );
                }
                self.record_event(
                    "landPlayed",
                    Some(action.player_id.clone()),
                    Some(card_id.clone()),
                    json!({
                        "fromZone": action.decisions["castSourceZone"]
                            .as_str()
                            .unwrap_or("hand"),
                    }),
                );
                self.enqueue_player_event_triggers("landPlayed", &action.player_id, Some(&card_id));
                if action.decisions["castSourceZone"].as_str() == Some("exile") {
                    self.enqueue_player_event_triggers(
                        "landPlayedFromExile",
                        &action.player_id,
                        Some(&card_id),
                    );
                }
                self.ensure_prepared_spell_copy(&card_id)?;
                self.enqueue_enter_battlefield_triggers(&trigger_source);
                self.check_life_totals();
            }
            ActionKind::CastSpell => {
                let consumes_single_cast_permission = action
                    .card_instance_id
                    .as_deref()
                    .is_some_and(|instance_id| {
                        self.state.permissions.iter().any(|permission| {
                            value_kind(permission) == Some("singleCastThenProhibitPermission")
                                && permission["playerId"].as_str()
                                    == Some(action.player_id.as_str())
                                && permission["cardInstanceId"].as_str() == Some(instance_id)
                                && permission["expiresAfterTurn"]
                                    .as_u64()
                                    .is_none_or(|turn| turn >= u64::from(self.state.turn_number))
                        })
                    });
                let cast_from_command_zone = action
                    .decisions
                    .get("castSourceZone")
                    .and_then(Value::as_str)
                    == Some("commandZone");
                let prepared_source_id = action
                    .decisions
                    .get("preparedSourceInstanceId")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                if let Some(source_id) = prepared_source_id.as_deref() {
                    let Some((controller_index, card_index)) = self.permanent_position(source_id)
                    else {
                        return Err(EngineError::new(
                            "prepared spell source is no longer on the battlefield",
                        ));
                    };
                    let source = &self.state.players[controller_index].battlefield[card_index];
                    if source.controller != action.player_id
                        || !source.flags.get("prepared").copied().unwrap_or(false)
                    {
                        return Err(EngineError::new(
                            "prepared spell source is not prepared for this player",
                        ));
                    }
                }
                let source_definition = action
                    .card_instance_id
                    .as_deref()
                    .and_then(|instance_id| self.card_outside_battlefield(instance_id))
                    .map(|card| card.definition.clone())
                    .ok_or_else(|| EngineError::new("spell source is no longer available"))?;
                let source_definition =
                    adventure::casting_definition(&action.decisions, source_definition)?;
                let source_definition = self.transformed_casting_definition(
                    &action.decisions,
                    action.card_instance_id.as_deref(),
                    source_definition,
                );
                let cast_source_zone = action
                    .decisions
                    .get("castSourceZone")
                    .and_then(Value::as_str)
                    .unwrap_or("hand");
                if self.spell_cast_from_zone_prohibited(
                    &action.player_id,
                    cast_source_zone,
                    &source_definition,
                ) {
                    return Err(EngineError::new(
                        "spell casting from its declared source zone is prohibited",
                    ));
                }
                let delve_maximum = self.checked_delve_payment_maximum(
                    action,
                    &source_definition,
                    action
                        .card_instance_id
                        .as_deref()
                        .and_then(|id| self.card_outside_battlefield(id)),
                )?;
                if action
                    .decisions
                    .get("useAlternativePlayerCounterCost")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    let card_instance_id = action
                        .card_instance_id
                        .as_deref()
                        .ok_or_else(|| EngineError::new("counter-paid cast has no source card"))?;
                    let counter = action
                        .decisions
                        .get("alternativePlayerCounter")
                        .and_then(Value::as_str)
                        .ok_or_else(|| EngineError::new("counter-paid cast has no counter type"))?;
                    let permission = self.state.permissions.iter().find(|permission| {
                        value_kind(permission)
                            == Some("resolutionPlayerCounterAlternativePermission")
                            && permission["cardInstanceId"].as_str() == Some(card_instance_id)
                            && permission["playerId"].as_str() == Some(action.player_id.as_str())
                            && permission["counter"].as_str() == Some(counter)
                    });
                    if permission.is_none() {
                        return Err(EngineError::new(
                            "the player-counter alternative cast is no longer permitted",
                        ));
                    }
                    let required = mana_value(&source_definition).max(0);
                    let available = self.state.players[player_index]
                        .counters
                        .get(counter)
                        .copied()
                        .unwrap_or(0);
                    if available < required {
                        return Err(EngineError::new(
                            "the player no longer has enough counters for the alternative cost",
                        ));
                    }
                    *self.state.players[player_index]
                        .counters
                        .entry(counter.to_string())
                        .or_default() -= required;
                    self.record_event(
                        "playerCountersPaid",
                        Some(action.player_id.clone()),
                        action.card_instance_id.clone(),
                        json!({ "counter": counter, "count": required, "reason": "castingCost" }),
                    );
                }
                let splice_receiving_definition = if action
                    .decisions
                    .get("fused")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    fused_split_definition(&source_definition).ok_or_else(|| {
                        EngineError::new("split card can no longer receive fused splice effects")
                    })?
                } else if let Some(face_index) = action
                    .decisions
                    .get("splitFaceIndex")
                    .and_then(Value::as_u64)
                    .and_then(|value| usize::try_from(value).ok())
                {
                    split_face_definitions(&source_definition)
                        .get(face_index)
                        .cloned()
                        .ok_or_else(|| {
                            EngineError::new("split card face can no longer receive splice effects")
                        })?
                } else {
                    source_definition.clone()
                };
                let spliced_spell_rules =
                    self.validate_splice_selection(action, &splice_receiving_definition)?;
                self.validate_escape_selection(action, &source_definition)?;
                self.validate_impending_cast(action, &source_definition)?;
                self.validate_improvise_payment(action, &source_definition)?;
                self.validate_convoke_payment(action, &source_definition)?;
                self.validate_teamwork_payment(action, &source_definition)?;
                let mut tapped_sources = self.apply_payment(player_index, action)?;
                tapped_sources.extend(self.apply_teamwork_costs(action, &source_definition)?);
                let life_payment = action
                    .decisions
                    .get("castingLifePayment")
                    .and_then(integer_value)
                    .unwrap_or(0)
                    .max(0);
                if self.state.players[player_index].life < life_payment {
                    return Err(EngineError::new(
                        "the player can no longer pay the spell's additional life cost",
                    ));
                }
                if life_payment > 0 {
                    self.state.players[player_index].life -= life_payment;
                    self.record_event(
                        "lifePaid",
                        Some(action.player_id.clone()),
                        action.card_instance_id.clone(),
                        json!({ "amount": life_payment, "reason": "castingCost" }),
                    );
                }
                if let Some(discard_id) = action
                    .decisions
                    .get("graveyardCastDiscard")
                    .and_then(Value::as_str)
                {
                    if action
                        .decisions
                        .get("castSourceZone")
                        .and_then(Value::as_str)
                        != Some("graveyard")
                        || !graveyard_discard_cast_ability(&source_definition)
                    {
                        return Err(EngineError::new(
                            "graveyard discard casting permission is no longer valid",
                        ));
                    }
                    let discard_index = self.state.players[player_index]
                        .hand
                        .iter()
                        .position(|card| {
                            card.instance_id == discard_id
                                && keyword_programs::graveyard_discard_candidate(
                                    &source_definition,
                                    &card.definition,
                                )
                        })
                        .ok_or_else(|| EngineError::new("additional discard card left the hand"))?;
                    let (discarded, graveyard_destination) =
                        self.take_zone_card_for_graveyard(player_index, "hand", discard_index)?;
                    let discarded_id = discarded.instance_id.clone();
                    self.put_owned_card_into_prepared_graveyard(
                        player_index,
                        discarded,
                        graveyard_destination,
                    )?;
                    self.record_event(
                        "cardDiscarded",
                        Some(action.player_id.clone()),
                        Some(discarded_id),
                        json!({ "reason": "castingCost" }),
                    );
                }
                let (mut card, movement_source) =
                    self.take_action_source_card(player_index, action)?;
                let card_was_conjured = card.flags.get("conjured").copied().unwrap_or(false);
                if action
                    .decisions
                    .get("usePrototype")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    card.definition.mana_cost = action.decisions["prototypeManaCost"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string();
                    card.definition.power = action.decisions["prototypePower"]
                        .as_i64()
                        .map(|value| value.to_string());
                    card.definition.toughness = action.decisions["prototypeToughness"]
                        .as_i64()
                        .map(|value| value.to_string());
                    card.flags.insert("prototyped".to_string(), true);
                }
                if action
                    .decisions
                    .get("castFaceDown")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    card.definition = face_down_creature_definition(
                        card.printed_definition.as_ref().unwrap_or(&card.definition),
                    );
                    card.flags.insert("faceDown".to_string(), true);
                }
                if action
                    .decisions
                    .get("useForetell")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    card.flags.remove("foretoldFaceDown");
                }
                if action
                    .decisions
                    .get("castFromSuspend")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    card.flags.remove("suspended");
                    if is_creature(&card.definition) {
                        card.flags.insert("suspendedCastHaste".to_string(), true);
                    }
                }
                if action
                    .decisions
                    .get("castSourceZone")
                    .and_then(Value::as_str)
                    .unwrap_or("hand")
                    == "hand"
                    && has_keyword(&card.definition, "rebound")
                {
                    card.flags.insert("reboundEligible".to_string(), true);
                }
                if let Some(face_index) = action
                    .decisions
                    .get("splitFaceIndex")
                    .and_then(Value::as_u64)
                    .and_then(|value| usize::try_from(value).ok())
                    && !apply_split_face(&mut card, face_index)
                {
                    return Err(EngineError::new("split card face is no longer available"));
                }
                // CR 716.3b: on the stack, only the Adventure's characteristics.
                card.definition =
                    adventure::casting_definition(&action.decisions, card.definition.clone())?;
                keyword_programs::apply_transformed_cast(&action.decisions, &mut card)?;
                if action
                    .decisions
                    .get("fused")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    card.definition = fused_split_definition(
                        card.printed_definition.as_ref().unwrap_or(&card.definition),
                    )
                    .ok_or_else(|| EngineError::new("split card can no longer be fused"))?;
                }
                card.definition
                    .printed_rules_mut()
                    .extend(spliced_spell_rules);
                if let Some(source_id) = prepared_source_id.as_deref() {
                    self.set_permanent_prepared(source_id, false)?;
                }
                card.flags.insert("wasCast".to_string(), true);
                card.flags.insert(
                    "wasCastFromHand".to_string(),
                    casting_cost::CastingMode::of(&action.decisions).from_zone == "hand",
                );
                let main_phase = self.casting_during_own_main_phase(&action.player_id);
                card.flags.insert(
                    cast_events::CAST_DURING_MAIN_PHASE_FLAG.to_string(),
                    main_phase,
                );
                let next_creature_modifier = is_creature(&card.definition)
                    .then(|| {
                        self.state
                            .rule_modifiers
                            .iter()
                            .position(|modifier| {
                                value_kind(modifier) == Some("nextCreatureSpellModifier")
                                    && modifier["playerId"].as_str()
                                        == Some(action.player_id.as_str())
                            })
                            .map(|index| self.state.rule_modifiers.remove(index))
                    })
                    .flatten();
                if next_creature_modifier.as_ref().is_some_and(|modifier| {
                    modifier["enteringCounter"].as_str() == Some("+1/+1")
                        && integer_value(&modifier["enteringCounterCount"]) == Some(1)
                }) {
                    card.flags
                        .insert("additionalEnteringPlusOneCounter".to_string(), true);
                }
                // The first matching one-shot modifier is consumed by this
                // cast even when the spell already can't be countered.
                let one_shot_operations =
                    self.consume_one_shot_spell_cast_modifier(&action.player_id, &card.definition);
                let one_shot_cant_be_countered =
                    next_creature_modifier.as_ref().is_some_and(|modifier| {
                        modifier["cantBeCountered"].as_bool() == Some(true)
                    }) || one_shot_modifier::operations_set_stack_modifier(
                        &one_shot_operations,
                        "cantBeCountered",
                    ) || action
                        .decisions
                        .get("manaPayment")
                        .and_then(Value::as_array)
                        .is_some_and(|payments| {
                            payments.iter().any(|payment| {
                                value_kind(payment) == Some("manaPaymentMetadata")
                                    && payment["cantBeCountered"].as_bool() == Some(true)
                            })
                        });
                self.stack_sequence += 1;
                let stack_id = format!("stack:{}", self.stack_sequence);
                let card_id = card.instance_id.clone();
                let spell_definition = card.definition.clone();
                let storm_copy_count = if has_keyword(&spell_definition, "storm") {
                    self.state
                        .events
                        .iter()
                        .filter(|event| {
                            event.turn_number == self.state.turn_number
                                && event.kind == "spellCast"
                                && event.player_id.as_deref() == Some(action.player_id.as_str())
                        })
                        .count()
                } else {
                    0
                };
                let has_gravestorm = has_keyword(&spell_definition, "gravestorm");
                let spell_mana_value =
                    mana_value_with_decisions(&spell_definition, &action.decisions);
                let granted_cascade_count = self
                    .battlefield_static_modifiers()
                    .iter()
                    .filter(|(source, modifier)| {
                        source.controller == action.player_id
                            && value_kind(modifier) == Some("grantCascadeToSpells")
                            && integer_value(&modifier["minimumManaValue"])
                                .is_some_and(|minimum| spell_mana_value >= minimum)
                            && matches_stack_filter(&spell_definition, &modifier["where"])
                            && self.spell_grant_ordinal_open(
                                modifier,
                                &action.player_id,
                                &modifier["where"],
                            )
                    })
                    .count();
                let cascade_count = keyword_count(&spell_definition, "cascade")
                    .saturating_add(granted_cascade_count);
                let replicate_counts = self
                    .replicate_costs(&spell_definition, &action.player_id)
                    .into_iter()
                    .enumerate()
                    .filter_map(|(instance_index, _)| {
                        action
                            .decisions
                            .get(&replicate_decision_id(instance_index))
                            .and_then(Value::as_u64)
                            .filter(|count| *count > 0)
                            .map(|count| (instance_index, count))
                    })
                    .collect::<Vec<_>>();
                let mut cost_target_ids = self.casting_sacrifice_cost_targets(
                    &spell_definition,
                    &action.player_id,
                    &action.decisions,
                );
                cost_target_ids.extend(self.casting_discard_cost_targets(
                    &spell_definition,
                    &action.player_id,
                    &action.decisions,
                ));
                cost_target_ids.extend(self.casting_chosen_object_cost_target_ids(
                    &spell_definition,
                    &action.player_id,
                    &action.decisions,
                ));
                cost_target_ids.extend(
                    self.casting_put_counter_costs(
                        &spell_definition,
                        &action.player_id,
                        &action.decisions,
                    )
                    .into_iter()
                    .map(|(target_id, _)| target_id),
                );
                cost_target_ids.extend(Self::escalate_cost_target_ids(
                    &spell_definition,
                    &action.decisions,
                ));
                cost_target_ids.extend(Self::kicker_cost_target_ids(
                    &spell_definition,
                    &action.decisions,
                ));
                cost_target_ids.extend(self.splice_cost_target_ids(action));
                if action
                    .decisions
                    .get("useFlashback")
                    .and_then(Value::as_bool)
                    == Some(true)
                {
                    if let Some(cost) = action
                        .decisions
                        .get("effectiveFlashbackCost")
                        .or_else(|| flashback_cost(&spell_definition))
                    {
                        if value_kind(cost) == Some("compositeCost") {
                            for (index, part) in
                                cost["costs"].as_array().into_iter().flatten().enumerate()
                            {
                                if matches!(
                                    value_kind(part),
                                    Some("sacrificePermanent" | "discardCard" | "putCounters")
                                ) {
                                    cost_target_ids.push(format!("flashbackCost{index}"));
                                }
                            }
                        } else if matches!(
                            value_kind(cost),
                            Some("sacrificePermanent" | "discardCard")
                        ) {
                            cost_target_ids.push("flashbackCost".to_string());
                        }
                    }
                }
                let sacrificed_mana_values = cost_target_ids
                    .iter()
                    .filter_map(|target_id| action.targets.get(target_id))
                    .filter_map(|target| match target {
                        TargetRef::Permanent { instance_id } => self
                            .permanent_position(instance_id)
                            .map(|(player_index, card_index)| {
                                mana_value(
                                    &self.state.players[player_index].battlefield[card_index]
                                        .definition,
                                )
                            }),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                let mut stack_decisions = action.decisions.clone();
                if let Some(value) = sacrificed_mana_values.first() {
                    stack_decisions.insert(
                        "sacrificedPermanentManaValue".to_string(),
                        Value::from(*value),
                    );
                }
                // CR 608.2h: a spell reading the permanent sacrificed for its
                // additional cost uses that permanent's last known values.
                for (binding, value) in self.casting_sacrifice_cost_bindings(
                    &spell_definition,
                    &action.player_id,
                    &action.decisions,
                    &action.targets,
                ) {
                    stack_decisions.insert(binding, Value::from(value));
                }
                self.record_casting_cost_paid_objects(
                    &spell_definition,
                    &action.targets,
                    &mut stack_decisions,
                );
                let stack_targets: BTreeMap<String, TargetRef> = action
                    .targets
                    .iter()
                    .filter(|(target_id, _)| !cost_target_ids.contains(target_id))
                    .map(|(target_id, target)| (target_id.clone(), target.clone()))
                    .collect();
                self.commit_card_zone_transition(
                    &mut card,
                    &movement_source,
                    &card_zone_transition::ObjectZone::Stack,
                    card_zone_transition::ObjectTransitionReason::Move,
                )?;
                self.state.stack.push(StackObject {
                    id: stack_id.clone(),
                    controller: action.player_id.clone(),
                    cant_be_countered: spell_cant_be_countered(&card.definition)
                        || one_shot_cant_be_countered
                        || self.temporary_controlled_spells_cant_be_countered(&action.player_id),
                    exile_on_leave_stack: action
                        .decisions
                        .get("exileOnLeaveStack")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    ability_kind: None,
                    ability_rule: None,
                    card,
                    decisions: stack_decisions,
                    targets: stack_targets.clone(),
                });
                self.install_permitted_cast_graveyard_exile(&action.decisions, &card_id);
                if matches!(
                    movement_source.zone,
                    card_zone_transition::ObjectZone::Graveyard(_)
                ) {
                    self.enqueue_cards_left_graveyard_triggers(
                        &movement_source.storage_player_id,
                        &[card_id.clone()],
                    );
                }
                if cast_from_command_zone {
                    if let Some(commander) = self
                        .state
                        .commanders
                        .iter_mut()
                        .find(|commander| commander.card_instance_id == card_id)
                    {
                        commander.casts_from_command_zone =
                            commander.casts_from_command_zone.saturating_add(1);
                    }
                    self.commander_last_zones
                        .insert(card_id.clone(), "stack".to_string());
                }
                self.apply_casting_sacrifice_costs(action, &spell_definition)?;
                self.apply_casting_discard_costs(action, &spell_definition)?;
                self.apply_casting_exile_costs(action, &spell_definition)?;
                self.apply_casting_chosen_object_costs(action, &spell_definition)?;
                self.apply_casting_put_counter_costs(action, &spell_definition, provider)?;
                self.apply_escalate_costs_with_provider(action, &spell_definition, provider)?;
                self.apply_kicker_keyword_cost(action, &spell_definition, provider)?;
                self.apply_delve_cost(action, &spell_definition, delve_maximum)?;
                self.apply_flashback_cost(action, &spell_definition, provider)?;
                self.apply_escape_costs(action, &spell_definition)?;
                self.apply_splice_costs(action, provider)?;
                self.apply_alternative_sacrifice_cost(action, &spell_definition)?;
                self.apply_nonmana_alternative_cost(action, &spell_definition)?;
                let optional_sacrifice_count = self.apply_optional_casting_sacrifices(action)?;
                self.apply_casting_land_sacrifices(action)?;
                let conspire_count = self.apply_conspire_costs(action, &spell_definition)?;
                let casualty_count = self.apply_casualty_costs(action, &spell_definition)?;
                let gravestorm_copy_count = if has_gravestorm {
                    self.state
                        .events
                        .iter()
                        .filter(|event| {
                            event.turn_number == self.state.turn_number
                                && event.kind == "permanentDied"
                        })
                        .count()
                } else {
                    0
                };
                for source in tapped_sources {
                    self.enqueue_permanent_tapped_triggers(&source);
                }
                self.drain_linked_exile_returns(provider)?;
                self.record_event(
                    "spellCast",
                    Some(action.player_id.clone()),
                    Some(card_id),
                    json!({
                        "manaValue": mana_value_with_decisions(&spell_definition, &action.decisions),
                        "manaCost": spell_definition.mana_cost.clone(),
                        "colors": card_color_symbols(&spell_definition),
                        "objectKind": "spell",
                        "stackId": stack_id,
                        "decisions": action.decisions,
                        "targets": action.targets,
                        "typeLine": spell_definition.type_line,
                        "cardName": spell_definition.name,
                        "fromZone": action.decisions
                            .get("castSourceZone")
                            .and_then(Value::as_str)
                            .unwrap_or("hand"),
                    }),
                );
                if consumes_single_cast_permission {
                    self.state.rule_modifiers.push(json!({
                        "kind": "prohibitAdditionalSpells",
                        "playerId": action.player_id,
                        "expiresAfterTurn": self.state.turn_number,
                    }));
                }
                if self.casting_waterbend_amount(&spell_definition, &action.decisions) > 0 {
                    self.mark_bending_performed(
                        &action.player_id,
                        "waterbend",
                        Some(stack_id.clone()),
                    );
                }
                if optional_sacrifice_count > 0
                    && let Some(source) = self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == stack_id)
                        .map(|object| object.card.clone())
                {
                    self.put_spell_copy_trigger_on_stack(
                        &source,
                        &stack_id,
                        optional_sacrifice_count,
                        false,
                        BTreeMap::from([
                            (
                                "originalStackId".to_string(),
                                Value::String(stack_id.clone()),
                            ),
                            (
                                "sacrificeCount".to_string(),
                                Value::from(optional_sacrifice_count),
                            ),
                        ]),
                        trigger_multiplicity::TriggerOrigin::Unproven,
                    );
                }
                if conspire_count > 0
                    && let Some(source) = self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == stack_id)
                        .map(|object| object.card.clone())
                {
                    for conspire_index in 0..conspire_count {
                        self.put_spell_copy_trigger_on_stack(
                            &source,
                            &stack_id,
                            1,
                            true,
                            BTreeMap::from([(
                                "originalStackId".to_string(),
                                Value::String(stack_id.clone()),
                            )]),
                            trigger_multiplicity::TriggerOrigin::ObjectAbility,
                        );
                        self.record_event(
                            "conspireTriggered",
                            Some(action.player_id.clone()),
                            Some(source.instance_id.clone()),
                            json!({ "instance": conspire_index + 1, "stackId": stack_id }),
                        );
                    }
                }
                self.enqueue_casualty_copies(casualty_count, &stack_id, &action.player_id);
                if !replicate_counts.is_empty()
                    && let Some(source) = self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == stack_id)
                        .map(|object| object.card.clone())
                {
                    for (instance_index, copy_count) in replicate_counts {
                        self.put_spell_copy_trigger_on_stack(
                            &source,
                            &stack_id,
                            usize::try_from(copy_count).map_err(|_| {
                                EngineError::new("copy count exceeds platform capacity")
                            })?,
                            true,
                            BTreeMap::from([
                                (
                                    "originalStackId".to_string(),
                                    Value::String(stack_id.clone()),
                                ),
                                ("copyCount".to_string(), Value::from(copy_count)),
                            ]),
                            trigger_multiplicity::TriggerOrigin::ObjectAbility,
                        );
                        self.record_event(
                            "replicateTriggered",
                            Some(action.player_id.clone()),
                            Some(source.instance_id.clone()),
                            json!({
                                "copyCount": copy_count,
                                "instance": instance_index + 1,
                                "stackId": stack_id,
                            }),
                        );
                    }
                }
                if storm_copy_count > 0
                    && let Some(source) = self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == stack_id)
                        .map(|object| object.card.clone())
                {
                    self.put_spell_copy_trigger_on_stack(
                        &source,
                        &stack_id,
                        storm_copy_count,
                        true,
                        BTreeMap::from([
                            (
                                "originalStackId".to_string(),
                                Value::String(stack_id.clone()),
                            ),
                            ("copyCount".to_string(), Value::from(storm_copy_count)),
                        ]),
                        trigger_multiplicity::TriggerOrigin::ObjectAbility,
                    );
                    self.record_event(
                        "stormTriggered",
                        Some(action.player_id.clone()),
                        Some(source.instance_id.clone()),
                        json!({
                            "copyCount": storm_copy_count,
                            "stackId": stack_id,
                        }),
                    );
                }
                if gravestorm_copy_count > 0
                    && let Some(source) = self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == stack_id)
                        .map(|object| object.card.clone())
                {
                    self.put_spell_copy_trigger_on_stack(
                        &source,
                        &stack_id,
                        gravestorm_copy_count,
                        true,
                        BTreeMap::from([
                            (
                                "originalStackId".to_string(),
                                Value::String(stack_id.clone()),
                            ),
                            ("copyCount".to_string(), Value::from(gravestorm_copy_count)),
                        ]),
                        trigger_multiplicity::TriggerOrigin::ObjectAbility,
                    );
                    self.record_event(
                        "gravestormTriggered",
                        Some(action.player_id.clone()),
                        Some(source.instance_id.clone()),
                        json!({
                            "copyCount": gravestorm_copy_count,
                            "stackId": stack_id,
                        }),
                    );
                }
                if cascade_count > 0
                    && let Some(source) = self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == stack_id)
                        .map(|object| object.card.clone())
                {
                    for instance_index in 0..cascade_count {
                        self.put_triggered_ability_on_stack(
                            &source,
                            keyword_programs::cascade_trigger_rule(spell_mana_value),
                        );
                        self.check_quantity_failure()?;
                        self.record_event(
                            "cascadeTriggered",
                            Some(action.player_id.clone()),
                            Some(source.instance_id.clone()),
                            json!({ "stackId": stack_id, "instanceIndex": instance_index }),
                        );
                    }
                }
                if type_line_contains(&spell_definition.type_line, "Lesson")
                    && let Some(modifier_index) =
                        self.state.rule_modifiers.iter().position(|modifier| {
                            value_kind(modifier) == Some("copyNextLessonThisTurn")
                                && modifier["playerId"].as_str() == Some(action.player_id.as_str())
                        })
                {
                    let modifier = self.state.rule_modifiers.remove(modifier_index);
                    let source = modifier["sourceCardInstanceId"]
                        .as_str()
                        .and_then(|source_id| self.permanent_position(source_id))
                        .map(|(player_index, card_index)| {
                            self.state.players[player_index].battlefield[card_index].clone()
                        })
                        .or_else(|| {
                            self.state
                                .stack
                                .iter()
                                .find(|object| object.id == stack_id)
                                .map(|object| object.card.clone())
                        });
                    if let Some(source) = source {
                        self.put_spell_copy_trigger_on_stack(
                            &source,
                            &stack_id,
                            1,
                            true,
                            BTreeMap::from([(
                                "originalStackId".to_string(),
                                Value::String(stack_id.clone()),
                            )]),
                            trigger_multiplicity::TriggerOrigin::Unproven,
                        );
                    }
                }
                if action
                    .decisions
                    .get("dragonSmileZeroCost")
                    .and_then(Value::as_bool)
                    == Some(true)
                {
                    self.record_event(
                        "dragonSmileZeroCast",
                        Some(action.player_id.clone()),
                        action.card_instance_id.clone(),
                        json!({ "sourceZone": "exile" }),
                    );
                }
                self.enqueue_spell_cast_triggers(&action.player_id, &spell_definition, &{
                    let mut decisions = action.decisions.clone();
                    decisions.insert("conjured".to_string(), Value::Bool(card_was_conjured));
                    decisions
                });
                self.enqueue_mana_expended_triggers(&action.player_id, &action.decisions);
                self.publish_committed_crime(&stack_id, &stack_targets);
                self.enqueue_targeting_triggers(&stack_id, &stack_targets)?;
                self.check_state_based_actions_with_provider(Some(provider))?;
            }
            ActionKind::ActivateAbility => {
                if action
                    .decisions
                    .get("companionToHand")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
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
                        .ok_or_else(|| {
                            EngineError::new("companion is not eligible or available")
                        })?;
                    let companion_cost = companion_ability(
                        &self.state.players[player_index].sideboard[card_index].definition,
                    )
                    .and_then(|ability| ability["acquisitionCost"]["manaCost"].as_str())
                    .unwrap_or_default()
                    .to_string();
                    let tapped_sources = self.apply_payment(player_index, action)?;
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
                    return Ok(());
                }
                if action
                    .decisions
                    .get("lifeForMana")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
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
                    return Ok(());
                }
                if action
                    .decisions
                    .get("foretell")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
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
                    let tapped_sources = self.apply_payment(player_index, action)?;
                    let mut card =
                        self.take_zone_card_for_movement(player_index, "hand", card_index)?;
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
                    return Ok(());
                }
                if action
                    .decisions
                    .get("suspend")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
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
                    let tapped_sources = self.apply_payment(player_index, action)?;
                    let mut card =
                        self.take_zone_card_for_movement(player_index, "hand", card_index)?;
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
                    return Ok(());
                }
                if action
                    .decisions
                    .get("plot")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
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
                    let tapped_sources = self.apply_payment(player_index, action)?;
                    let card =
                        self.take_zone_card_for_movement(player_index, "hand", card_index)?;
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
                    return Ok(());
                }
                if let Some(door_index) = action
                    .decisions
                    .get("roomUnlockDoor")
                    .and_then(Value::as_u64)
                    .and_then(|index| usize::try_from(index).ok())
                {
                    let instance_id = action
                        .card_instance_id
                        .as_deref()
                        .ok_or_else(|| EngineError::new("room unlock has no source"))?;
                    let Some((source_player, source_index)) = self.permanent_position(instance_id)
                    else {
                        return Err(EngineError::new("room is no longer on the battlefield"));
                    };
                    let source = &self.state.players[source_player].battlefield[source_index];
                    if source.controller != action.player_id
                        || !is_room_definition(&source.definition)
                        || source
                            .flags
                            .get(&format!("roomDoor{door_index}Unlocked"))
                            .copied()
                            .unwrap_or(false)
                    {
                        return Err(EngineError::new(
                            "the selected room door cannot be unlocked",
                        ));
                    }
                    let tapped_sources = self.apply_payment(player_index, action)?;
                    let Some((source_player, source_index)) = self.permanent_position(instance_id)
                    else {
                        return Err(EngineError::new(
                            "room left the battlefield while paying to unlock it",
                        ));
                    };
                    self.state.players[source_player].battlefield[source_index]
                        .flags
                        .insert(format!("roomDoor{door_index}Unlocked"), true);
                    let source =
                        self.state.players[source_player].battlefield[source_index].clone();
                    for tapped_source in tapped_sources {
                        self.enqueue_permanent_tapped_triggers(&tapped_source);
                    }
                    self.record_event(
                        "doorUnlocked",
                        Some(action.player_id.clone()),
                        Some(instance_id.to_string()),
                        json!({ "doorIndex": door_index }),
                    );
                    self.enqueue_door_unlocked_triggers(&source, door_index);
                    self.check_state_based_actions_with_provider(Some(provider))?;
                    return Ok(());
                }
                if action
                    .decisions
                    .get("offBattlefieldActivation")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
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
                            .find(|card| card.instance_id == instance_id),
                        "graveyard" => self.state.players[player_index]
                            .graveyard
                            .iter()
                            .find(|card| card.instance_id == instance_id),
                        _ => None,
                    }
                    .cloned()
                    .ok_or_else(|| {
                        EngineError::new("activation source is no longer in its declared zone")
                    })?;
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
                        .ok_or_else(|| {
                            EngineError::new("off-battlefield activation is not executable")
                        })?;
                    let prepared_cost_payment =
                        self.prepare_activated_cost_payment(action, &rule)?;
                    return self.with_activated_cost_rollback(&prepared_cost_payment, |engine| {
                        let cost_stack_start = engine.state.stack.len();
                        if mana_rule_supported(&rule) {
                            engine.apply_activated_discard_costs(action, &rule)?;
                            engine.apply_activated_exile_source_costs(action, &rule)?;
                            engine.apply_activated_chosen_object_costs(action, &rule)?;
                            let tapped_sources = engine.apply_payment(player_index, action)?;
                            engine.pay_activated_counter_costs(action, &rule, provider)?;
                            let pending_cost_triggers =
                                engine.state.stack.split_off(cost_stack_start);
                            let committed_cost_payment =
                                engine.commit_activated_cost_payment(&prepared_cost_payment)?;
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
                            engine.enqueue_mana_ability_activated_triggers(&source, &mana_symbols);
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
                        engine.apply_activated_discard_costs(action, &rule)?;
                        engine.apply_activated_exile_source_costs(action, &rule)?;
                        engine.apply_activated_return_costs(action, &rule)?;
                        engine.apply_activated_move_costs(action, &rule)?;
                        engine.apply_activated_chosen_object_costs(action, &rule)?;
                        let tapped_sources = engine.apply_payment(player_index, action)?;
                        engine.pay_activated_counter_costs(action, &rule, provider)?;
                        engine.record_hand_activation_use(
                            player_index,
                            zone_name,
                            instance_id,
                            &rule,
                            rule_index,
                        );
                        let pending_cost_triggers = engine.state.stack.split_off(cost_stack_start);
                        let committed_cost_payment =
                            engine.commit_activated_cost_payment(&prepared_cost_payment)?;
                        engine.stack_sequence += 1;
                        let stack_id = format!("stack:{}", engine.stack_sequence);
                        let stack_targets = Self::activated_effect_targets(&rule, &action.targets);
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
                        engine.record_event(
                            "activatedAbilityPutOnStack",
                            Some(action.player_id.clone()),
                            Some(source.instance_id.clone()),
                            json!({
                                "cardName": source.definition.name,
                                "objectKind": "activatedAbility",
                                "sourceZone": zone_name,
                                "stackId": stack_id,
                                "abilityDigest": resolution_records::ability_digest(&rule),
                            }),
                        );
                        engine.enqueue_nonmana_ability_activated_triggers(
                            &action.player_id,
                            &stack_id,
                        );
                        engine.publish_committed_crime(&stack_id, &stack_targets);
                        engine.enqueue_targeting_triggers(&stack_id, &stack_targets)?;
                        return Ok(());
                    });
                }
                if action
                    .decisions
                    .get("splinterTwin")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    let instance_id = action
                        .card_instance_id
                        .as_deref()
                        .ok_or_else(|| EngineError::new("Splinter Twin action has no source"))?;
                    let Some((controller_index, card_index)) = self.permanent_position(instance_id)
                    else {
                        return Err(EngineError::new(
                            "Splinter Twin source is not on the battlefield",
                        ));
                    };
                    let source =
                        self.state.players[controller_index].battlefield[card_index].clone();
                    if source.controller != action.player_id
                        || source.tapped
                        || source.summoning_sick
                    {
                        return Err(EngineError::new("illegal Splinter Twin activation"));
                    }
                    let Some(tapped_source) = self.tap_permanent(instance_id)? else {
                        return Err(EngineError::new("Splinter Twin source could not be tapped"));
                    };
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
                            "costs": [{ "kind": "tap", "object": { "kind": "self" } }],
                            "effects": [{
                                "kind": "createTokens",
                                "quantity": { "kind": "integer", "value": 1 },
                                "token": {
                                    "kind": "copyOf",
                                    "object": { "kind": "abilitySource" },
                                    "except": [{ "kind": "grantKeyword", "keyword": "haste" }],
                                },
                                "exileAtNextEndStep": true,
                            }],
                        })),
                        decisions: action.decisions.clone(),
                        targets: BTreeMap::new(),
                    });
                    self.enqueue_permanent_tapped_triggers(&tapped_source);
                    self.drain_linked_exile_returns(provider)?;
                    self.record_event(
                        "activatedAbilityPutOnStack",
                        Some(action.player_id.clone()),
                        Some(source.instance_id.clone()),
                        json!({
                            "cardName": source.definition.name,
                            "objectKind": "activatedAbility",
                            "stackId": stack_id,
                        }),
                    );
                    self.enqueue_nonmana_ability_activated_triggers(&action.player_id, &stack_id);
                    return Ok(());
                }
                if action
                    .decisions
                    .get("turnFaceUp")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    let instance_id = action
                        .card_instance_id
                        .as_deref()
                        .ok_or_else(|| EngineError::new("turn-face-up action has no source"))?;
                    let Some((controller_index, card_index)) = self.permanent_position(instance_id)
                    else {
                        return Err(EngineError::new(
                            "face-down creature is not on the battlefield",
                        ));
                    };
                    if self.state.players[controller_index].battlefield[card_index].controller
                        != action.player_id
                        || self.state.players[controller_index].battlefield[card_index]
                            .flags
                            .get("faceDown")
                            != Some(&true)
                    {
                        return Err(EngineError::new("illegal turn-face-up action"));
                    }
                    let tapped_sources = self.apply_payment(player_index, action)?;
                    let turned_face_up = {
                        let permanent =
                            &mut self.state.players[controller_index].battlefield[card_index];
                        let printed = permanent.printed_definition.clone().ok_or_else(|| {
                            EngineError::new("face-down creature has no front face")
                        })?;
                        let megamorph = morph_ability(&printed).is_some_and(|ability| {
                            ability["putCounterWhenTurnedFaceUp"].as_bool() == Some(true)
                        });
                        permanent.definition = printed;
                        permanent.flags.remove("faceDown");
                        if megamorph {
                            *permanent.counters.entry("+1/+1".to_string()).or_default() += 1;
                        }
                        permanent.clone()
                    };
                    for source in tapped_sources {
                        self.enqueue_permanent_tapped_triggers(&source);
                    }
                    self.record_event(
                        "permanentTurnedFaceUp",
                        Some(action.player_id.clone()),
                        Some(instance_id.to_string()),
                        json!({}),
                    );
                    self.enqueue_turned_face_up_triggers(&turned_face_up);
                    self.check_state_based_actions_with_provider(Some(provider))?;
                    return Ok(());
                }
                if action
                    .decisions
                    .get("cycling")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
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
                    let tapped_sources = self.apply_payment(player_index, action)?;
                    let (card, graveyard_destination) = self.take_hand_card_for_discard_with(
                        player_index,
                        card_index,
                        Some(&mut *provider as &mut dyn DecisionProvider),
                    )?;
                    self.put_owned_card_into_prepared_graveyard(
                        player_index,
                        card,
                        graveyard_destination,
                    )?;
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
                            triggered_rule_supported(rule)
                                && value_kind(&rule["event"]) == Some("sourceCycled")
                        })
                        .cloned()
                        .collect::<Vec<_>>()
                    {
                        self.put_triggered_ability_on_stack_with_decisions(
                            &source,
                            rule,
                            action.decisions.clone(),
                        );
                        self.check_quantity_failure()?;
                    }
                    self.publish_cycling_card_actions(&action.player_id, &source);
                    self.check_quantity_failure()?;
                    self.check_state_based_actions_with_provider(Some(provider))?;
                    return Ok(());
                }
                let typed_cycling_kind =
                    ["basicLandcycling", "typecycling"]
                        .into_iter()
                        .find(|kind| {
                            action
                                .decisions
                                .get(*kind)
                                .and_then(Value::as_bool)
                                .unwrap_or(false)
                        });
                if let Some(typed_cycling_kind) = typed_cycling_kind {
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
                                    paid_hand_keyword_supported(
                                        &rule["ability"],
                                        "basicLandcycling",
                                    )
                                } else {
                                    typecycling_ability_supported(&rule["ability"])
                                }
                        })
                        .map(|rule| rule["ability"].clone())
                        .ok_or_else(|| EngineError::new("typed cycling rule is not executable"))?;
                    let tapped_sources = self.apply_payment(player_index, action)?;
                    let (card, graveyard_destination) = self.take_hand_card_for_discard_with(
                        player_index,
                        card_index,
                        Some(&mut *provider as &mut dyn DecisionProvider),
                    )?;
                    self.put_owned_card_into_prepared_graveyard(
                        player_index,
                        card,
                        graveyard_destination,
                    )?;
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
                    return Ok(());
                }
                if action
                    .decisions
                    .get("equip")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    let instance_id = action
                        .card_instance_id
                        .as_deref()
                        .ok_or_else(|| EngineError::new("equip has no source"))?;
                    let rule_index = action
                        .decisions
                        .get("abilityRuleIndex")
                        .and_then(Value::as_u64)
                        .and_then(|value| usize::try_from(value).ok())
                        .ok_or_else(|| EngineError::new("equip has no rule index"))?;
                    let Some((controller_index, card_index)) = self.permanent_position(instance_id)
                    else {
                        return Err(EngineError::new("equipment is not on the battlefield"));
                    };
                    if self.state.players[controller_index].battlefield[card_index].controller
                        != action.player_id
                    {
                        return Err(EngineError::new("player does not control equipment"));
                    }
                    let source =
                        self.state.players[controller_index].battlefield[card_index].clone();
                    let ability = source
                        .definition
                        .printed_rules()
                        .get(rule_index)
                        .filter(|rule| {
                            value_kind(rule) == Some("keywordAbility")
                                && equip_ability_supported(&rule["ability"])
                        })
                        .map(|rule| rule["ability"].clone())
                        .ok_or_else(|| EngineError::new("equip rule is not executable"))?;
                    let tapped_sources = self.apply_payment(player_index, action)?;
                    if let Some(sacrifice_id) = action
                        .decisions
                        .get("equipSacrifice")
                        .and_then(Value::as_str)
                    {
                        let cost = &ability["costs"][0];
                        let Some((sacrifice_player, sacrifice_index)) =
                            self.permanent_position(sacrifice_id)
                        else {
                            return Err(EngineError::new(
                                "equip sacrifice is no longer on the battlefield",
                            ));
                        };
                        let sacrifice =
                            &self.state.players[sacrifice_player].battlefield[sacrifice_index];
                        if sacrifice.controller != action.player_id
                            || !self.permanent_state_matches(sacrifice, &cost["where"])
                        {
                            return Err(EngineError::new("illegal equip sacrifice"));
                        }
                        self.move_permanent_to_graveyard(sacrifice_id, "sacrificed")?;
                    }
                    self.stack_sequence += 1;
                    let stack_id = format!("stack:{}", self.stack_sequence);
                    let equip_rule = json!({
                        "kind": "activatedAbility",
                        "source": { "kind": "self" },
                        "costs": [{ "kind": "payMana", "manaCost": "{0}" }],
                        "effects": [{
                            "kind": "attachPermanent",
                            "attachment": { "kind": "abilitySource" },
                            "to": { "kind": "chosenTarget", "id": "equipTarget" },
                        }],
                    });
                    self.state.stack.push(StackObject {
                        id: stack_id.clone(),
                        controller: action.player_id.clone(),
                        card: source.clone(),
                        cant_be_countered: false,
                        exile_on_leave_stack: false,
                        ability_kind: Some("activatedAbility".to_string()),
                        ability_rule: Some(equip_rule),
                        decisions: action.decisions.clone(),
                        targets: action.targets.clone(),
                    });
                    for source in tapped_sources {
                        self.enqueue_permanent_tapped_triggers(&source);
                    }
                    self.record_event(
                        "equipAbilityPutOnStack",
                        Some(action.player_id.clone()),
                        Some(source.instance_id.clone()),
                        json!({
                            "cardName": source.definition.name,
                            "objectKind": "activatedAbility",
                            "stackId": stack_id,
                        }),
                    );
                    self.check_state_based_actions_with_provider(Some(provider))?;
                    return Ok(());
                }
                if action
                    .decisions
                    .get("manaAbility")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    self.apply_mana_ability_action(player_index, action, provider)?;
                    self.check_state_based_actions_with_provider(Some(provider))?;
                    return Ok(());
                }
                let instance_id = action
                    .card_instance_id
                    .as_deref()
                    .ok_or_else(|| EngineError::new("activated ability has no source"))?;
                let rule_index = action
                    .decisions
                    .get("abilityRuleIndex")
                    .and_then(Value::as_u64)
                    .and_then(|value| usize::try_from(value).ok())
                    .ok_or_else(|| EngineError::new("activated ability has no rule index"))?;
                let Some((controller_index, card_index)) = self.permanent_position(instance_id)
                else {
                    return Err(EngineError::new(
                        "activated ability source is not on the battlefield",
                    ));
                };
                if self.state.players[controller_index].battlefield[card_index].controller
                    != action.player_id
                    && !activated_rule_execution::any_player_may_activate(
                        &self.state.players[controller_index].battlefield[card_index],
                        action,
                        rule_index,
                    )
                {
                    return Err(EngineError::new(
                        "player does not control activated ability source",
                    ));
                }
                let source = self.state.players[controller_index].battlefield[card_index].clone();
                let rule = if let Some(granted_rule) = action.decisions.get("grantedAbilityRule") {
                    if !activated_rule_supported(granted_rule)
                        || !self
                            .granted_activated_abilities(&source)
                            .iter()
                            .any(|current| current == granted_rule)
                    {
                        return Err(EngineError::new(
                            "granted activated ability is no longer available",
                        ));
                    }
                    granted_rule.clone()
                } else {
                    source
                        .definition
                        .printed_rules()
                        .get(rule_index)
                        .filter(|rule| activated_rule_supported(rule))
                        .cloned()
                        .ok_or_else(|| {
                            EngineError::new("activated ability rule is not executable")
                        })?
                };
                if !activated_rule_usable_from_zone(&rule, "battlefield") {
                    return Err(EngineError::new(
                        "activated ability cannot be activated from the battlefield",
                    ));
                }
                let cost_trigger_start = self.state.stack.len();
                let prepared_cost_payment = self.prepare_activated_cost_payment(action, &rule)?;
                self.validate_total_power_tap_costs(action, &rule, instance_id)?;
                let mut tapped_sources = self.apply_payment(player_index, action)?;
                let activation_limit = &rule["activationLimit"];
                if let Some(prefix) = activation_limit_use_prefix(
                    activation_limit,
                    self.state.turn_number,
                    rule_index,
                ) {
                    let use_count = activation_limit_use_count(
                        &self.state.players[controller_index].battlefield[card_index],
                        activation_limit,
                        self.state.turn_number,
                        rule_index,
                    );
                    self.state.players[controller_index].battlefield[card_index]
                        .flags
                        .insert(format!("{prefix}{}", use_count + 1), true);
                } else if let Some(flag) =
                    activation_limit_flag(activation_limit, self.state.turn_number, rule_index)
                {
                    self.state.players[controller_index].battlefield[card_index]
                        .flags
                        .insert(flag, true);
                }
                if action
                    .decisions
                    .get("tapSource")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    if let Some(source) = self.tap_permanent(instance_id)? {
                        tapped_sources.push(source);
                    }
                }
                let loyalty_change = action
                    .decisions
                    .get("loyaltyChange")
                    .and_then(Value::as_i64)
                    .and_then(|value| i32::try_from(value).ok())
                    .unwrap_or(0);
                if loyalty_change > 0 {
                    self.pay_counter_placement_cost(
                        instance_id,
                        "loyalty",
                        loyalty_change,
                        &action.player_id,
                        provider,
                    )?;
                } else if loyalty_change < 0 {
                    let current = self.state.players[controller_index].battlefield[card_index]
                        .counters
                        .get("loyalty")
                        .copied()
                        .unwrap_or(0);
                    if current.saturating_add(loyalty_change) < 0 {
                        return Err(EngineError::new(
                            "player cannot pay activated ability loyalty cost",
                        ));
                    }
                    self.remove_counters_from_permanent(
                        instance_id,
                        "loyalty",
                        loyalty_change.saturating_neg(),
                        "cost",
                    );
                }
                self.pay_activated_counter_costs(action, &rule, provider)?;

                for cost in rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|cost| value_kind(cost) == Some("removeCounters"))
                {
                    let counter = Self::remove_counter_cost_name(cost, &action.decisions)
                        .ok_or_else(|| {
                            EngineError::new("activated ability counter cost has no choice")
                        })?;
                    let count =
                        cost_payment::activated_cost_count(&cost["count"], &action.decisions)
                            .ok_or_else(|| {
                                EngineError::new("activated ability counter cost has no count")
                            })?;
                    let available = self.state.players[controller_index].battlefield[card_index]
                        .counters
                        .get(&counter)
                        .copied()
                        .unwrap_or(0);
                    if available < count {
                        return Err(EngineError::new(
                            "activated ability counter cost cannot be paid",
                        ));
                    }
                    self.state.players[controller_index].battlefield[card_index]
                        .counters
                        .insert(counter, available - count);
                }
                if rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|cost| value_kind(cost) == Some("removeCountersFromControlledPermanents"))
                {
                    let payments = action.decisions["activatedCounterRemoval"]
                        .as_array()
                        .ok_or_else(|| {
                            EngineError::new("activated counter-removal cost is missing")
                        })?
                        .clone();
                    let distribution_cost = rule["costs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .find(|cost| {
                            value_kind(cost) == Some("removeCountersFromControlledPermanents")
                        })
                        .cloned()
                        .unwrap_or(Value::Null);
                    let required = integer_value(&distribution_cost["count"]).unwrap_or(0);
                    let total = payments
                        .iter()
                        .filter_map(|payment| integer_value(&payment["count"]))
                        .sum::<i32>();
                    if total != required {
                        return Err(EngineError::new(
                            "activated counter-removal count is invalid",
                        ));
                    }
                    for payment in &payments {
                        let instance_id = payment["cardInstanceId"].as_str().ok_or_else(|| {
                            EngineError::new("counter-removal permanent is missing")
                        })?;
                        let counter = payment["counter"].as_str().unwrap_or_default();
                        let count = integer_value(&payment["count"]).unwrap_or(0);
                        let Some((payment_player, payment_index)) =
                            self.permanent_position(instance_id)
                        else {
                            return Err(EngineError::new("counter-removal permanent left play"));
                        };
                        let candidate =
                            &mut self.state.players[payment_player].battlefield[payment_index];
                        if candidate.controller != action.player_id
                            || candidate.counters.get(counter).copied().unwrap_or(0) < count
                            || distribution_cost["counter"]
                                .as_str()
                                .is_some_and(|named| named != counter)
                            || (value_kind(&distribution_cost["permanent"]) == Some("self")
                                && action.card_instance_id.as_deref() != Some(instance_id))
                        {
                            return Err(EngineError::new(
                                "activated counter-removal cost cannot be paid",
                            ));
                        }
                        *candidate.counters.entry(counter.to_string()).or_default() -= count;
                    }
                }
                if let Some(minimum) = rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|cost| value_kind(cost) == Some("exileHistoricManaValue"))
                    .and_then(|cost| integer_value(&cost["minimum"]))
                {
                    let selected = action.decisions["historicExileCost"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(ToOwned::to_owned)
                        .collect::<Vec<_>>();
                    let total = selected
                        .iter()
                        .filter_map(|instance_id| {
                            self.state.players[player_index]
                                .graveyard
                                .iter()
                                .find(|card| card.instance_id == *instance_id)
                        })
                        .filter(|card| {
                            matches_card_filter(&card.definition, &json!({ "kind": "historic" }))
                        })
                        .map(|card| mana_value(&card.definition))
                        .sum::<i32>();
                    if total < minimum || selected.is_empty() {
                        return Err(EngineError::new(
                            "historic exile activation cost is no longer payable",
                        ));
                    }
                    for instance_id in selected {
                        let Some(card_index) = self.state.players[player_index]
                            .graveyard
                            .iter()
                            .position(|card| card.instance_id == instance_id)
                        else {
                            return Err(EngineError::new(
                                "historic exile cost card left the graveyard",
                            ));
                        };
                        let card = self.take_zone_card_for_movement(
                            player_index,
                            "graveyard",
                            card_index,
                        )?;
                        self.put_owned_card_into_exile(player_index, card)?;
                    }
                }
                self.apply_activated_move_costs(action, &rule)?;
                for cost in rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|cost| value_kind(cost) == Some("exileGraveyardCard"))
                {
                    let target_id = cost["card"]["id"]
                        .as_str()
                        .ok_or_else(|| EngineError::new("graveyard exile cost has no target"))?;
                    let instance_id = action
                        .targets
                        .get(target_id)
                        .and_then(|target| match target {
                            TargetRef::Card { instance_id } => Some(instance_id.clone()),
                            _ => None,
                        })
                        .ok_or_else(|| {
                            EngineError::new("graveyard exile cost target is missing")
                        })?;
                    let card_index = self.state.players[player_index]
                        .graveyard
                        .iter()
                        .position(|card| card.instance_id == instance_id)
                        .ok_or_else(|| {
                            EngineError::new("graveyard exile cost card left the graveyard")
                        })?;
                    let card =
                        self.take_zone_card_for_movement(player_index, "graveyard", card_index)?;
                    self.put_owned_card_into_exile(player_index, card)?;
                    self.enqueue_cards_left_graveyard_triggers(
                        &action.player_id,
                        std::slice::from_ref(&instance_id),
                    );
                }
                for cost in rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|cost| value_kind(cost) == Some("exileTopMatchingGraveyardCard"))
                {
                    let card_index = self.state.players[player_index]
                        .graveyard
                        .iter()
                        .rposition(|card| matches_card_filter(&card.definition, &cost["where"]))
                        .ok_or_else(|| {
                            EngineError::new(
                                "top matching graveyard-card cost is no longer payable",
                            )
                        })?;
                    let card =
                        self.take_zone_card_for_movement(player_index, "graveyard", card_index)?;
                    let instance_id = card.instance_id.clone();
                    self.put_owned_card_into_exile(player_index, card)?;
                    self.enqueue_cards_left_graveyard_triggers(
                        &action.player_id,
                        std::slice::from_ref(&instance_id),
                    );
                }
                self.stack_sequence += 1;
                let stack_id = format!("stack:{}", self.stack_sequence);
                let mut stack_decisions = action.decisions.clone();
                self.record_cost_paid_objects(
                    &rule["costs"],
                    &action.targets,
                    &mut stack_decisions,
                );
                for stored in source
                    .definition
                    .printed_rules()
                    .iter()
                    .filter(|rule| value_kind(rule) == Some("storedDecisionValue"))
                {
                    if let (Some(decision_id), Some(value)) =
                        (stored["decisionId"].as_str(), stored.get("value"))
                    {
                        stack_decisions
                            .entry(decision_id.to_string())
                            .or_insert_with(|| value.clone());
                    }
                }
                for cost in rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|cost| {
                        value_kind(cost) == Some("tap")
                            && value_kind(&cost["object"]) == Some("chosenTarget")
                    })
                {
                    let target_id = cost["object"]["id"]
                        .as_str()
                        .ok_or_else(|| EngineError::new("tap cost has no target id"))?;
                    let instance_id = action
                        .targets
                        .get(target_id)
                        .and_then(|target| match target {
                            TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                            _ => None,
                        })
                        .ok_or_else(|| EngineError::new("tap cost permanent is missing"))?;
                    let Some((target_player, target_index)) = self.permanent_position(&instance_id)
                    else {
                        return Err(EngineError::new(
                            "tap cost permanent is no longer on the battlefield",
                        ));
                    };
                    let target = &self.state.players[target_player].battlefield[target_index];
                    if target.controller != action.player_id || target.tapped {
                        return Err(EngineError::new(
                            "activated ability tap cost cannot be paid",
                        ));
                    }
                    if let Some(binding) = cost["bindPowerAs"].as_str() {
                        stack_decisions
                            .insert(binding.to_string(), Value::from(self.current_power(target)));
                    }
                    stack_decisions.insert(
                        format!("{target_id}InstanceId"),
                        Value::String(instance_id.clone()),
                    );
                    if let Some(tapped_source) = self.tap_permanent(&instance_id)? {
                        tapped_sources.push(tapped_source);
                    }
                }
                tapped_sources.extend(self.pay_total_power_tap_costs(action, &rule)?);
                for cost in rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|cost| value_kind(cost) == Some("sacrificePermanent"))
                {
                    let power_binding = cost["bindPowerAs"].as_str();
                    let toughness_binding = cost["bindToughnessAs"].as_str();
                    if power_binding.is_none()
                        && toughness_binding.is_none()
                        && cost.get("bindManaValueAs").is_none()
                    {
                        continue;
                    }
                    let Some(target_id) = cost["permanent"]["id"].as_str() else {
                        continue;
                    };
                    let Some(TargetRef::Permanent { instance_id }) = action.targets.get(target_id)
                    else {
                        continue;
                    };
                    if let Some((target_player, target_index)) =
                        self.permanent_position(instance_id)
                    {
                        let permanent =
                            &self.state.players[target_player].battlefield[target_index];
                        if let Some(binding) = power_binding {
                            stack_decisions.insert(
                                binding.to_string(),
                                Value::from(self.current_power(permanent)),
                            );
                        }
                        if let Some(binding) = toughness_binding {
                            stack_decisions.insert(
                                binding.to_string(),
                                Value::from(self.current_toughness(permanent)),
                            );
                        }
                        stack_decisions.extend(
                            numeric_quantities::cost_mana_value_binding(cost, permanent)
                                .map(|(binding, value)| (binding, Value::from(value))),
                        );
                    }
                }
                stack_decisions.extend(attacking_entry::cost_attack_references(
                    &rule,
                    &action.targets,
                ));
                let stack_targets = Self::activated_effect_targets(&rule, &action.targets);
                let pending_activation = StackObject {
                    id: stack_id.clone(),
                    controller: action.player_id.clone(),
                    card: source.clone(),
                    cant_be_countered: false,
                    exile_on_leave_stack: false,
                    ability_kind: Some("activatedAbility".to_string()),
                    ability_rule: Some(rule.clone()),
                    decisions: stack_decisions,
                    targets: stack_targets.clone(),
                };
                let (committed_cost_payment, pending_activation) = self
                    .with_pending_activation_source(pending_activation, |engine| {
                        engine.commit_activated_cost_payment(&prepared_cost_payment)
                    })?;
                let pending_counter_cost_triggers = self.state.stack.split_off(cost_trigger_start);
                self.state.stack.push(pending_activation);
                self.record_mode_choice(&rule, &source, &action.player_id, &action.decisions);
                self.record_random_discard_cost_object(&rule);
                self.apply_activated_exile_source_costs(action, &rule)?;
                self.apply_activated_exile_object_costs(action, &rule)?;
                self.apply_activated_discard_costs(action, &rule)?;
                self.apply_activated_return_costs(action, &rule)?;
                self.apply_activated_chosen_object_costs(action, &rule)?;
                self.state.stack.extend(pending_counter_cost_triggers);
                self.publish_activated_cost_payment(committed_cost_payment);
                for source in tapped_sources {
                    self.enqueue_permanent_tapped_triggers(&source);
                }
                self.drain_linked_exile_returns(provider)?;
                self.record_event(
                    "activatedAbilityPutOnStack",
                    Some(action.player_id.clone()),
                    Some(source.instance_id.clone()),
                    json!({
                        "cardName": source.definition.name,
                        "objectKind": "activatedAbility",
                        "stackId": stack_id,
                        "abilityDigest": resolution_records::ability_digest(&rule),
                        "loyalty": rule["costs"].as_array().is_some_and(|costs| {
                            costs.iter().any(|cost| value_kind(cost) == Some("payLoyalty"))
                        }),
                    }),
                );
                self.enqueue_nonmana_ability_activated_triggers(&action.player_id, &stack_id);
                if rule["costs"].as_array().is_some_and(|costs| {
                    costs
                        .iter()
                        .any(|cost| value_kind(cost) == Some("payWaterbend"))
                }) {
                    self.mark_bending_performed(
                        &action.player_id,
                        "waterbend",
                        Some(source.instance_id.clone()),
                    );
                }
                self.publish_committed_crime(&stack_id, &stack_targets);
                self.enqueue_targeting_triggers(&stack_id, &stack_targets)?;
                self.check_state_based_actions_with_provider(Some(provider))?;
            }
            _ => {
                return Err(EngineError::new(
                    "non-priority action passed to priority action executor",
                ));
            }
        }
        Ok(())
    }
}
