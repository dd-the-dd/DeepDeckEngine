//! Applying a spell cast.

use super::super::super::*;

impl GameEngine {
    /// Casts a spell: pays its costs, puts it on the stack and publishes the cast.
    pub(super) fn apply_cast_spell(
        &mut self,
        action: &LegalAction,
        provider: &mut dyn DecisionProvider,
        player_index: usize,
    ) -> Result<(), EngineError> {
        let consumes_single_cast_permission =
            action
                .card_instance_id
                .as_deref()
                .is_some_and(|instance_id| {
                    self.state.permissions.iter().any(|permission| {
                        value_kind(permission) == Some("singleCastThenProhibitPermission")
                            && permission["playerId"].as_str() == Some(action.player_id.as_str())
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
            let Some((controller_index, card_index)) = self.permanent_position(source_id) else {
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
            .map(|card| card.definition.to_definition())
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
        // CR 601.2a: the cast origin a cascade grant reads once the card has
        // left its zone.
        let cast_source_owner = action
            .card_instance_id
            .as_deref()
            .and_then(|instance_id| self.card_outside_battlefield(instance_id))
            .map(|card| card.owner.clone());
        if self.spell_cast_from_zone_prohibited(
            &action.player_id,
            cast_source_zone,
            cast_source_owner.as_deref(),
            &source_definition,
        ) {
            return Err(EngineError::new(
                "spell casting from its declared source zone is prohibited",
            ));
        }
        // CR 601.2c: the targets of a slot the action stages are chosen now,
        // after its modes and X and before its total cost is determined.
        let named_targets =
            self.choose_staged_spell_targets(action, &source_definition, provider)?;
        let action = named_targets.as_ref().unwrap_or(action);
        // CR 601.2h: the cards a graveyard-exile payment declared by count
        // are chosen now, while paying, and named on the cast from here on.
        let named_payments =
            self.choose_deferred_graveyard_payments(action, &source_definition, provider)?;
        let action = named_payments.as_ref().unwrap_or(action);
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
                value_kind(permission) == Some("resolutionPlayerCounterAlternativePermission")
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
        if mana_spending_policy::cast_prohibits_mana(&source_definition)
            && mana_spending_policy::payment_spends_mana(&action.decisions)
        {
            return Err(EngineError::new("mana can't be spent to cast this spell"));
        }
        self.validate_teamwork_payment(action, &source_definition)?;
        // CR 702.132a: the assisting player pays before the caster does.
        let assist = self.settle_assist(action, &source_definition, provider)?;
        let (action, help) = match &assist {
            Some((settled, help)) => (settled, help.as_ref()),
            None => (action, None),
        };
        let first_payment_event = self.state.events.len();
        if let Some(help) = help {
            self.pay_assist(help, provider)?;
        }
        let mut tapped_sources = self.apply_payment(player_index, action, Some(&mut *provider))?;
        let mut mana_provenance = BTreeMap::new();
        self.record_cast_mana_provenance(first_payment_event, action, &mut mana_provenance);
        tapped_sources.extend(self.apply_teamwork_costs(action, &source_definition)?);
        let assisted = help.map(|help| with_assist_receipt(action, help));
        let action = assisted.as_ref().unwrap_or(action);
        let life_payment = action
            .decisions
            .get("castingLifePayment")
            .and_then(integer_value)
            .unwrap_or(0)
            .max(0);
        if !self.can_pay_life_for(
            &action.player_id,
            life_payment,
            life::LifePaymentUse::CastSpell,
        ) {
            return Err(EngineError::new(
                "the player can no longer pay the spell's additional life cost",
            ));
        }
        if life_payment > 0 {
            self.pay_life(
                player_index,
                life_payment,
                action.card_instance_id.as_deref(),
                "castingCost",
            );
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
            let (discarded, graveyard_destination) = self.take_zone_card_for_graveyard_with(
                player_index,
                "hand",
                discard_index,
                Some(&mut *provider),
            )?;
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
        let (mut card, movement_source) = self.take_action_source_card(player_index, action)?;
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
            )
            .into();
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
            adventure::casting_definition(&action.decisions, card.definition.to_definition())?
                .into();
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
            .ok_or_else(|| EngineError::new("split card can no longer be fused"))?
            .into();
        }
        card.definition
            .printed_rules_mut()
            .extend(spliced_spell_rules);
        if let Some(source_id) = prepared_source_id.as_deref() {
            self.set_permanent_prepared(source_id, false)?;
        }
        card.flags.insert("wasCast".to_string(), true);
        card.flags
            .insert(cast_events::caster_flag(&action.player_id), true);
        card.flags.insert(
            "wasCastFromHand".to_string(),
            casting_cost::CastingMode::of(&action.decisions).from_zone == "hand",
        );
        let main_phase = self.casting_during_own_main_phase(&action.player_id);
        card.flags.insert(
            cast_events::CAST_DURING_MAIN_PHASE_FLAG.to_string(),
            main_phase,
        );
        if self.sorcery_could_be_cast(&action.player_id) {
            card.flags
                .remove(off_timing_cast::CAST_OFF_SORCERY_TIMING_FLAG);
        } else {
            card.flags.insert(
                off_timing_cast::CAST_OFF_SORCERY_TIMING_FLAG.to_string(),
                true,
            );
        }
        let next_creature_modifier = is_creature(&card.definition)
            .then(|| {
                self.state
                    .rule_modifiers
                    .iter()
                    .position(|modifier| {
                        value_kind(modifier) == Some("nextCreatureSpellModifier")
                            && modifier["playerId"].as_str() == Some(action.player_id.as_str())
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
        let one_shot_cant_be_countered = next_creature_modifier
            .as_ref()
            .is_some_and(|modifier| modifier["cantBeCountered"].as_bool() == Some(true))
            || one_shot_modifier::operations_set_stack_modifier(
                &one_shot_operations,
                "cantBeCountered",
            )
            || action
                .decisions
                .get("manaPayment")
                .and_then(Value::as_array)
                .is_some_and(|payments| {
                    payments.iter().any(|payment| {
                        value_kind(payment) == Some("manaPaymentMetadata")
                            && payment["cantBeCountered"].as_bool() == Some(true)
                    })
                });
        // CR 106.6, 611.2a: mana spent on this spell whose rider grants it
        // keywords (`If that mana is spent on a creature spell, it gains
        // haste until end of turn`): the spell gains them until end of turn,
        // and the permanent it becomes keeps them (the same object id).
        let spent_spell_keywords = action
            .decisions
            .get("manaPayment")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|payment| value_kind(payment) == Some("manaPaymentMetadata"))
            .flat_map(|payment| {
                payment["spentSpellKeywords"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>();
        for keyword in spent_spell_keywords {
            self.state.rule_modifiers.push(json!({
                "kind": "temporaryKeywordUntilTurn",
                "cardInstanceId": card.instance_id,
                "keyword": keyword,
                "expiresBeforeTurn": self.state.turn_number + 1,
            }));
        }
        self.stack_sequence += 1;
        let stack_id = format!("stack:{}", self.stack_sequence);
        let card_id = card.instance_id.clone();
        let spell_definition = card.definition.clone();
        // CR 702.40a: every spell cast before it this turn, by any player.
        let storm_copy_count = if has_keyword(&spell_definition, "storm") {
            self.state
                .events
                .iter()
                .filter(|event| {
                    event.turn_number == self.state.turn_number && event.kind == "spellCast"
                })
                .count()
        } else {
            0
        };
        let has_gravestorm = has_keyword(&spell_definition, "gravestorm");
        let spell_mana_value = mana_value_with_decisions(&spell_definition, &action.decisions);
        let granted_cascade_count = self
            .shared_battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                source.controller == action.player_id
                    && value_kind(modifier) == Some("grantCascadeToSpells")
                    && integer_value(&modifier["minimumManaValue"])
                        .is_some_and(|minimum| spell_mana_value >= minimum)
                    && matches_stack_filter(&spell_definition, &modifier["where"])
                    && spell_grant_origin_admits(
                        modifier,
                        &action.player_id,
                        cast_source_owner.as_deref().map(|owner| SpellCastOrigin {
                            zone: cast_source_zone,
                            owner,
                        }),
                    )
                    && self.spell_grant_ordinal_open(
                        modifier,
                        &action.player_id,
                        &modifier["where"],
                    )
            })
            .count();
        let cascade_count =
            keyword_count(&spell_definition, "cascade").saturating_add(granted_cascade_count);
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
        cost_target_ids
            .extend(self.casting_chosen_objects_cost_target_ids(&spell_definition, action));
        cost_target_ids.extend(
            self.casting_put_counter_costs(&spell_definition, &action.player_id, &action.decisions)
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
        let mut paid_cost_object_ids = Vec::new();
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
                    for (index, part) in cost["costs"].as_array().into_iter().flatten().enumerate()
                    {
                        if matches!(
                            value_kind(part),
                            Some("sacrificePermanent" | "discardCard" | "putCounters")
                        ) {
                            cost_target_ids.push(format!("flashbackCost{index}"));
                        }
                    }
                } else if matches!(value_kind(cost), Some("sacrificePermanent" | "discardCard")) {
                    cost_target_ids.push("flashbackCost".to_string());
                }
                // Every object a part of the cost chose (a return to hand, a
                // tapped creature as well) was paid as a cost (CR 601.2h):
                // none of them is a target of the spell.
                let parts = if value_kind(cost) == Some("compositeCost") {
                    cost["costs"].as_array().map_or(0, Vec::len)
                } else {
                    0
                };
                paid_cost_object_ids.push("flashbackCost".to_string());
                paid_cost_object_ids
                    .extend((0..parts).map(|index| format!("flashbackCost{index}")));
            }
        }
        let sacrificed_mana_values = cost_target_ids
            .iter()
            .filter_map(|target_id| action.targets.get(target_id))
            .filter_map(|target| match target {
                TargetRef::Permanent { instance_id } => {
                    self.permanent_position(instance_id)
                        .map(|(player_index, card_index)| {
                            mana_value(
                                &self.state.players[player_index].battlefield[card_index]
                                    .definition,
                            )
                        })
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        let mut stack_decisions = action.decisions.clone();
        stack_decisions.extend(mana_provenance.clone());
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
        self.record_casting_chosen_cost_paid_sets(&spell_definition, action, &mut stack_decisions);
        // CR 614.1c, 400.7: a consumed next-spell rule's entry counters
        // (`That creature enters with an additional +1/+1 counter on it.`)
        // ride on this stack object to the permanent it becomes.
        one_shot_modifier::record_spell_entry_counter_grants(
            &one_shot_operations,
            &mut stack_decisions,
        );
        let stack_targets: BTreeMap<String, TargetRef> = action
            .targets
            .iter()
            .filter(|(target_id, _)| {
                !cost_target_ids.contains(target_id)
                    && !paid_cost_object_ids.contains(target_id)
                    && !keyword_programs::keyword_cost_choice(target_id)
                    && !spell_definition
                        .printed_rules()
                        .iter()
                        .any(|rule| casting_payment_schema::chosen_for_a_cost(rule, target_id))
            })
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
        self.apply_casting_sacrifice_costs(action, &spell_definition, Some(&mut *provider))?;
        self.apply_casting_discard_costs(action, &spell_definition, Some(&mut *provider))?;
        self.apply_casting_exile_costs(action, &spell_definition)?;
        self.apply_casting_chosen_object_costs(action, &spell_definition)?;
        self.apply_casting_chosen_objects_costs(action, &spell_definition, Some(&mut *provider))?;
        self.apply_casting_fixed_set_costs(
            action,
            &spell_definition,
            &stack_id,
            Some(&mut *provider),
        )?;
        self.apply_casting_random_discard_costs(
            action,
            &spell_definition,
            &card_id,
            Some(&mut *provider),
        )?;
        self.apply_casting_put_counter_costs(action, &spell_definition, provider)?;
        self.apply_escalate_costs_with_provider(action, &spell_definition, provider)?;
        self.apply_kicker_keyword_cost(action, &spell_definition, provider)?;
        self.apply_delve_cost(action, &spell_definition, delve_maximum)?;
        self.apply_flashback_cost(action, &spell_definition, provider)?;
        self.apply_escape_costs(action, &spell_definition)?;
        // CR 702.103a: a bestow cost's nonmana part (`Collect evidence N`).
        self.apply_bestow_keyword_costs(
            &action.player_id,
            &spell_definition,
            action.card_instance_id.as_deref(),
            &action.decisions,
        )?;
        self.apply_splice_costs(action, provider)?;
        self.apply_alternative_sacrifice_cost(action, &spell_definition, Some(&mut *provider))?;
        self.apply_nonmana_alternative_cost(action, &spell_definition, Some(&mut *provider))?;
        let optional_sacrifice_count =
            self.apply_optional_casting_sacrifices(action, Some(&mut *provider))?;
        self.apply_half_lands_sacrifice(action, &spell_definition, provider)?;
        let conspire_count = self.apply_conspire_costs(action, &spell_definition)?;
        let casualty_count =
            self.apply_casualty_costs(action, &spell_definition, Some(&mut *provider))?;
        let gravestorm_copy_count = if has_gravestorm {
            self.state
                .events
                .iter()
                .filter(|event| {
                    event.turn_number == self.state.turn_number && event.kind == "permanentDied"
                })
                .count()
        } else {
            0
        };
        for source in tapped_sources {
            self.enqueue_permanent_tapped_triggers(&source);
        }
        self.drain_linked_exile_returns(provider)?;
        self.record_cast_time_snapshot(&stack_id, &action.targets);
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
        self.put_spent_mana_triggers_on_stack(
            first_payment_event,
            action,
            &spell_definition,
            &stack_id,
        );
        if self.casting_waterbend_amount(&spell_definition, &action.decisions) > 0 {
            self.publish_ability_signal(&action.player_id, "waterbend", Some(stack_id.clone()));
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
                    usize::try_from(copy_count)
                        .map_err(|_| EngineError::new("copy count exceeds platform capacity"))?,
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
            && let Some(modifier_index) = self.state.rule_modifiers.iter().position(|modifier| {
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
        self.enqueue_spell_cast_triggers(&action.player_id, &spell_definition, &{
            let mut decisions = action.decisions.clone();
            decisions.insert("conjured".to_string(), Value::Bool(card_was_conjured));
            decisions.extend(mana_provenance);
            decisions
        });
        self.enqueue_mana_expended_triggers(&action.player_id, &action.decisions);
        self.publish_committed_crime(&stack_id, &stack_targets);
        self.enqueue_targeting_triggers(&stack_id, &stack_targets)?;
        self.check_state_based_actions_with_provider(Some(provider))?;
        Ok(())
    }
}
