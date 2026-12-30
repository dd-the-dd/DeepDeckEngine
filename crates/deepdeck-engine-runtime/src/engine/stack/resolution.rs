//! Resolving, countering and returning stack objects.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn resolve_top_stack_quantity_inner(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        self.order_simultaneous_triggers(provider)?;
        self.commit_pending_triggered_targets(provider)?;
        if self.state.stack.is_empty() {
            return Ok(());
        }
        if let Some(top) = self.state.stack.last() {
            self.validate_resolution_target_authentication(top)?;
        }
        let stack_object = self
            .pop_stack_object_with_lki()
            .ok_or_else(|| EngineError::new("resolving stack object disappeared"))?;
        let context = self.target_numeric_context(&stack_object);
        // A keyword ability that names its action publishes it once it has
        // resolved (CR 702.110b), from the actions recorded meanwhile.
        let first_event = self.state.events.len();
        let resolved = stack_object
            .ability_rule
            .as_ref()
            .is_some_and(keyword_actions::rule_names_keyword_action)
            .then(|| stack_object.clone());
        // CR 702.122c: a Vehicle becomes crewed when its crew ability resolves.
        let crewed_vehicle = stack_object
            .ability_rule
            .as_ref()
            .is_some_and(|rule| rule["keywordProvenance"]["keyword"].as_str() == Some("crew"))
            .then(|| stack_object.card.instance_id.clone());
        self.with_target_numeric_context(context, |engine| {
            engine.resolve_prepared_stack_object_body(stack_object, provider)
        })?;
        if let Some(resolved) = resolved {
            self.publish_keyword_named_actions(&resolved, first_event);
        }
        if let Some(vehicle_id) = crewed_vehicle {
            self.publish_source_crewed(&vehicle_id);
        }
        Ok(())
    }

    fn resolve_prepared_stack_object_body(
        &mut self,
        stack_object: StackObject,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let movement_source = if card_zone_transition::stack_requires_checkpoint(&stack_object) {
            Some(self.detached_spell_movement_source(&stack_object)?)
        } else {
            None
        };
        let stack_id = stack_object.id.clone();
        self.record_event(
            "stackObjectStartedResolving",
            Some(stack_object.controller.clone()),
            Some(stack_object.card.instance_id.clone()),
            json!({
                "objectKind": stack_object.ability_kind.as_deref().unwrap_or("spell"),
                "stackId": stack_id,
                "abilityDigest": resolution_records::stack_ability_digest(&stack_object),
            }),
        );
        let has_targets = !stack_object.targets.is_empty();
        let has_legal_target = stack_object.targets.iter().any(|(target_id, target)| {
            self.target_is_legal_for_stack_object(target_id, target, &stack_object)
        });
        if has_targets && !has_legal_target {
            if !stack_object_is_spell(&stack_object) {
                self.record_event(
                    "abilityFizzled",
                    Some(stack_object.controller),
                    Some(stack_object.card.instance_id),
                    json!({ "stackId": stack_object.id }),
                );
                self.check_state_based_actions_with_provider(Some(provider))?;
                return Ok(());
            }
            let controller = stack_object.controller.clone();
            let exile_on_leave_stack = stack_object.exile_on_leave_stack;
            let owner_index = self.player_index(&stack_object.card.owner)?;
            let mut card = stack_object.card;
            let card_id = card.instance_id.clone();
            let spell_copy = is_spell_copy(&card);
            // CR 608.2b: this spell doesn't resolve, so Rebound's resolution
            // replacement (CR 702.88a) never applies.
            card.flags.remove("reboundEligible");
            if let Some(source) = &movement_source {
                card_zone_transition::reset_movement_card(&mut card, source)?;
            } else {
                reset_after_leaving_battlefield(&mut card);
            }
            let destination = if spell_copy {
                "ceasesToExist"
            } else if exile_on_leave_stack {
                let destination_zone = card_zone_transition::ObjectZone::Exile;
                if let Some(source) = &movement_source {
                    self.commit_card_zone_transition(
                        &mut card,
                        source,
                        &destination_zone,
                        card_zone_transition::ObjectTransitionReason::Move,
                    )?;
                }
                self.state.players[owner_index].exile.push(card);
                "exile"
            } else if self.put_known_source_card_into_graveyard(
                owner_index,
                card,
                movement_source.as_ref().ok_or_else(|| {
                    EngineError::new("physical spell destination requires source identity")
                })?,
                Some(&mut *provider),
            )? {
                "graveyard"
            } else {
                "exile"
            };
            self.record_event(
                "spellFizzled",
                Some(controller.clone()),
                Some(card_id.clone()),
                json!({ "destination": destination, "stackId": stack_id }),
            );
            if spell_copy {
                self.record_event(
                    "spellCopyCeasedToExist",
                    Some(controller),
                    Some(card_id),
                    json!({ "zone": "stack" }),
                );
            }
            return Ok(());
        }

        if let Some(rule) = stack_object.ability_rule.clone() {
            let resolved_final_saga_chapter = stack_object.ability_kind.as_deref()
                == Some("triggeredAbility")
                && saga_chapter_rule_is_final(&stack_object.card.definition, &rule);
            let mut bindings = self.captured_reference_bindings(&stack_object);
            let mut decisions = stack_object.decisions.clone();
            // CR 603.4: the intervening `if` is rechecked on resolution by
            // the same stack-context evaluator as on publication.
            let condition_met = rule.get("condition").is_none_or(|condition| {
                self.report_unresolved_condition(condition, &stack_object, &bindings, &decisions);
                self.runtime_condition_value(condition, &stack_object, &bindings, &decisions)
            });
            if condition_met && !self.resolve_training_clock(&stack_object, &rule, provider)? {
                self.execute_effects(
                    &rule["effects"],
                    &stack_object,
                    &mut bindings,
                    &mut decisions,
                    provider,
                )?;
            }
            let ability_kind = stack_object.ability_kind.as_deref().unwrap_or("ability");
            self.record_event(
                &format!("{ability_kind}Resolved"),
                Some(stack_object.controller.clone()),
                Some(stack_object.card.instance_id.clone()),
                json!({ "conditionMet": condition_met, "stackId": stack_object.id }),
            );
            if condition_met && resolved_final_saga_chapter {
                self.record_event(
                    "sagaFinalChapterAbilityResolved",
                    Some(stack_object.controller.clone()),
                    Some(stack_object.card.instance_id.clone()),
                    json!({ "stackId": stack_object.id }),
                );
                self.enqueue_saga_final_chapter_resolved_triggers(&stack_object.card);
            }
            self.check_state_based_actions_with_provider(Some(provider))?;
            return Ok(());
        }

        if is_land(&stack_object.card.definition) {
            return Err(EngineError::new("a land was illegally placed on the stack"));
        }
        if is_permanent(&stack_object.card.definition) || is_creature(&stack_object.card.definition)
        {
            let controller_index = self.player_index(&stack_object.controller)?;
            let room_door = stack_object
                .decisions
                .get("roomDoor")
                .and_then(Value::as_u64)
                .and_then(|index| usize::try_from(index).ok());
            let sneak_defender = self.sneak_entry_defender(&stack_object);
            let cast_with_sneak = attacking_entry::cast_with_sneak(&stack_object);
            // The resolved stack object is borrowed whole below (sneak entry
            // attacking), so the card is cloned instead of moved out of it.
            let mut card = stack_object.card.clone();
            let permanent_spell_copy = is_spell_copy(&card);
            card.controller = stack_object.controller.clone();
            card.summoning_sick = true;
            if let Some(from_zone) = stack_object
                .decisions
                .get("castSourceZone")
                .and_then(Value::as_str)
            {
                card.flags.insert(format!("enteredFrom:{from_zone}"), true);
            }
            if permanent_spell_copy {
                card.owner = stack_object.controller.clone();
                card.definition.is_token = true;
                if card.definition.printed_rules().iter().any(|rule| {
                    rule["modifiers"].as_array().is_some_and(|modifiers| {
                        modifiers.iter().any(|modifier| {
                            value_kind(modifier) == Some("removeLegendaryFromTokenCopy")
                        })
                    })
                }) {
                    card.definition.type_line = card
                        .definition
                        .type_line
                        .strip_prefix("Legendary ")
                        .unwrap_or(&card.definition.type_line)
                        .to_string();
                }
                card.flags.remove("isSpellCopy");
                card.flags.insert("isTokenCopy".to_string(), true);
            }
            for (decision_id, paid) in &stack_object.decisions {
                if decision_id.starts_with("offspringPaid:") && paid.as_bool() == Some(true) {
                    card.flags.insert(decision_id.clone(), true);
                }
            }
            // The casting mode's follow-ups mark how the spell was cast.
            for flag in casting_cost::CastingMode::of(&stack_object.decisions).follow_up_flags() {
                card.flags.insert(flag, true);
            }
            mana_payment::record_mana_spent_flags(&mut card.flags, &stack_object.decisions);
            card.flags.extend(
                self.cast_choice_flags(&card.definition, &stack_object.decisions)
                    .into_iter()
                    .map(|flag| (flag, true)),
            );
            let was_warped = stack_object
                .decisions
                .get("useWarp")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if was_warped {
                card.flags.insert("warped".to_string(), true);
            }
            let was_blitzed = stack_object
                .decisions
                .get("useBlitz")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if was_blitzed {
                card.flags.insert("blitzed".to_string(), true);
            }
            let was_dashed = stack_object
                .decisions
                .get("useDash")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if was_dashed {
                card.flags.insert("dashed".to_string(), true);
            }
            let impending_time_counters = stack_object
                .decisions
                .get("useImpending")
                .and_then(Value::as_bool)
                .filter(|paid| *paid)
                .and_then(|_| impending_ability(&card.definition))
                .and_then(|ability| integer_value(&ability["timeCounters"]));
            if impending_time_counters.is_some() {
                card.flags.insert("impendingCostPaid".to_string(), true);
            }
            if has_card_type(&card.definition, "battle") && card.battle_protector.is_none() {
                let live_opponents = self
                    .state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost && player.id != stack_object.controller)
                    .map(|player| player.id.clone())
                    .collect::<Vec<_>>();
                if live_opponents.len() == 1 {
                    card.battle_protector = live_opponents.into_iter().next();
                }
            }
            if is_room_definition(&card.definition)
                && let Some(door_index) = room_door
            {
                card.flags
                    .insert(format!("roomDoor{door_index}Unlocked"), true);
            }
            if card.definition.printed_rules().iter().any(|rule| {
                value_kind(rule) == Some("keywordAbility")
                    && value_kind(&rule["ability"]) == Some("enchant")
            }) || stack_object
                .decisions
                .get("useBestow")
                .and_then(Value::as_bool)
                == Some(true)
            {
                card.attached_to = stack_object
                    .targets
                    .get("enchantTarget")
                    .and_then(|target| match target {
                        TargetRef::Permanent { instance_id } | TargetRef::Card { instance_id } => {
                            Some(instance_id.clone())
                        }
                        // `Enchant player` (CR 303.4, 702.5d).
                        TargetRef::Player { player_id } => Some(player_id.clone()),
                        _ => None,
                    });
            }
            if stack_object
                .decisions
                .get("useBestow")
                .and_then(Value::as_bool)
                == Some(true)
            {
                let original_type_line = card.definition.type_line.clone();
                card.flags.insert("bestowedAura".to_string(), true);
                card.definition.type_line = "Enchantment - Aura".to_string();
                card.definition.printed_rules_mut().push(json!({
                    "kind": "bestowOriginalTypeLine",
                    "value": original_type_line,
                }));
            }
            if let Some(time_counters) = impending_time_counters {
                *card.counters.entry("time".to_string()).or_default() += time_counters;
            }
            // CR 702.190b: a permanent spell whose sneak cost was paid
            // enters tapped (and attacking, below).
            if cast_with_sneak {
                card.tapped = true;
            }
            self.apply_enter_replacements_with_decisions(
                &mut card,
                provider,
                &stack_object.decisions,
            )?;
            if card.flags.remove("enterGraveyardInstead").unwrap_or(false) {
                let card_id = card.instance_id.clone();
                let owner_id = card.owner.clone();
                let owner_index = self.player_index(&owner_id)?;
                if let Some(source) = &movement_source {
                    card_zone_transition::reset_movement_card(&mut card, source)?;
                } else {
                    reset_after_leaving_battlefield(&mut card);
                }
                let entered_graveyard = self.put_known_source_card_into_graveyard(
                    owner_index,
                    card.clone(),
                    movement_source.as_ref().ok_or_else(|| {
                        EngineError::new("physical spell destination requires source identity")
                    })?,
                    Some(&mut *provider),
                )?;
                let destination = if entered_graveyard {
                    "graveyard"
                } else {
                    "exile"
                };
                self.record_event(
                    "permanentEntryReplaced",
                    Some(stack_object.controller.clone()),
                    Some(card_id.clone()),
                    json!({ "destination": destination, "stackId": stack_id }),
                );
                self.record_event(
                    "spellResolved",
                    Some(stack_object.controller),
                    Some(card_id),
                    json!({ "destination": destination, "stackId": stack_id }),
                );
                if entered_graveyard {
                    self.enqueue_cards_entered_graveyard_triggers_from(&owner_id, &[card], "stack");
                }
                self.check_state_based_actions_with_provider(Some(provider))?;
                return Ok(());
            }
            let card_id = card.instance_id.clone();
            // CR 400.7: an effect on the spell doesn't follow the permanent.
            GameEngine::drop_stack_object_markers(&mut card);
            if let Some(source) = &movement_source {
                self.commit_card_zone_transition(
                    &mut card,
                    source,
                    &card_zone_transition::ObjectZone::Battlefield,
                    card_zone_transition::ObjectTransitionReason::Move,
                )?;
            } else {
                self.prepare_battlefield_entry_identity(&mut card);
            }
            let trigger_source = card.clone();
            self.state.players[controller_index].battlefield.push(card);
            if let Some(defender) = &sneak_defender {
                self.put_permanent_into_combat_attacking(
                    &card_id,
                    &entering_attacking::AdmittedDefenders::Exactly(defender),
                    &stack_object,
                    provider,
                )?;
            }
            self.apply_stored_copy_aura(&card_id);
            // CR 303.4f: the Aura entered attached to its host.
            if let Some(host) = trigger_source.attached_to.as_deref() {
                self.publish_attachment_changed(&card_id, None, Some(host));
            }
            if let Some(x_value) = stack_object.decisions.get("xValue").and_then(Value::as_i64) {
                self.state.rule_modifiers.push(json!({
                    "kind": "permanentCastXValue",
                    "cardInstanceId": card_id,
                    "value": x_value,
                }));
            }
            self.install_off_timing_sacrifice(&trigger_source);
            if was_warped {
                self.state.rule_modifiers.push(json!({
                    "kind": "warpExileAtEndStep",
                    "cardInstanceId": card_id,
                    "notBeforeTurn": self.state.turn_number,
                }));
            }
            if was_blitzed {
                self.state.rule_modifiers.push(json!({
                    "kind": "sacrificeAtEndStep",
                    "cardInstanceId": card_id,
                    "notBeforeTurn": self.state.turn_number,
                }));
            }
            if was_dashed {
                self.state.rule_modifiers.push(json!({
                    "kind": "returnToHandAtEndStep",
                    "cardInstanceId": card_id,
                    "notBeforeTurn": self.state.turn_number,
                }));
            }
            self.record_event(
                "permanentResolved",
                Some(stack_object.controller.clone()),
                Some(card_id.clone()),
                json!({ "stackId": stack_id }),
            );
            if permanent_spell_copy {
                self.record_event(
                    "permanentSpellCopyBecameToken",
                    Some(stack_object.controller.clone()),
                    Some(card_id.clone()),
                    json!({ "stackId": stack_id }),
                );
            }
            self.ensure_prepared_spell_copy(&card_id)?;
            self.enqueue_enter_battlefield_triggers(&trigger_source);
            if let Some(door_index) = room_door {
                self.record_event(
                    "doorUnlocked",
                    Some(trigger_source.controller.clone()),
                    Some(card_id),
                    json!({ "doorIndex": door_index, "onEntry": true }),
                );
                self.enqueue_door_unlocked_triggers(&trigger_source, door_index);
            }
        } else {
            let mut bindings = BTreeMap::new();
            let mut resolution_decisions = stack_object.decisions.clone();
            let promised_gift = stack_object
                .card
                .definition
                .printed_rules()
                .iter()
                .find(|rule| {
                    value_kind(rule) == Some("keywordAbility")
                        && gift_ability_supported(&rule["ability"])
                })
                .map(|rule| rule["ability"].clone());
            if let Some(gift) = promised_gift
                && let Some(recipient_id) = stack_object
                    .decisions
                    .get("giftRecipient")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
            {
                bindings.insert(
                    "giftRecipient".to_string(),
                    RuntimeBinding::Player(recipient_id.clone()),
                );
                if value_kind(&gift) == Some("giftCard") {
                    // The gift is an ordinary draw: draw replacements and
                    // dredge apply, chosen by the recipient (CR 121.6, 616.1).
                    self.draw_cards_with_replacements(&recipient_id, 1, provider)?;
                } else {
                    self.execute_effects(
                        &gift["effects"],
                        &stack_object,
                        &mut bindings,
                        &mut resolution_decisions,
                        provider,
                    )?;
                }
                self.record_event(
                    "giftPromised",
                    Some(stack_object.controller.clone()),
                    Some(stack_object.card.instance_id.clone()),
                    json!({ "recipientId": recipient_id }),
                );
            }
            for rule in stack_object
                .card
                .definition
                .printed_rules()
                .iter()
                .filter(|rule| value_kind(rule) == Some("spellAbility"))
                .cloned()
                .collect::<Vec<_>>()
            {
                self.execute_effects(
                    &rule["effects"],
                    &stack_object,
                    &mut bindings,
                    &mut resolution_decisions,
                    provider,
                )?;
                if self.state.outcome.is_some() {
                    break;
                }
            }
            if stack_object
                .decisions
                .get("awakened")
                .and_then(Value::as_bool)
                == Some(true)
                && let Some(TargetRef::Permanent { instance_id }) =
                    stack_object.targets.get("awakenLand")
                && let Some((player_index, card_index)) = self.permanent_position(instance_id)
            {
                let counter_count = stack_object
                    .card
                    .definition
                    .printed_rules()
                    .iter()
                    .find(|rule| {
                        value_kind(rule) == Some("keywordAbility")
                            && awaken_ability_supported(&rule["ability"])
                    })
                    .and_then(|rule| integer_value(&rule["ability"]["count"]))
                    .unwrap_or(0);
                let permanent = &mut self.state.players[player_index].battlefield[card_index];
                if !has_card_type(&permanent.definition, "Creature") {
                    permanent.definition.type_line = if let Some((types, subtypes)) =
                        split_type_line(&permanent.definition.type_line)
                    {
                        format!("{types} Creature - {subtypes}")
                    } else {
                        format!("{} Creature", permanent.definition.type_line)
                    };
                }
                if !type_line_contains(&permanent.definition.type_line, "Elemental") {
                    if permanent.definition.type_line.contains(" - ") {
                        permanent.definition.type_line =
                            format!("{} Elemental", permanent.definition.type_line);
                    } else {
                        permanent.definition.type_line =
                            format!("{} - Elemental", permanent.definition.type_line);
                    }
                }
                permanent.definition.power = Some("0".to_string());
                permanent.definition.toughness = Some("0".to_string());
                if !permanent_printed_has_keyword(permanent, "haste") {
                    permanent.definition.printed_rules_mut().push(json!({
                        "kind": "keywordAbility",
                        "source": { "kind": "self" },
                        "ability": { "kind": "haste" },
                    }));
                }
                self.place_counters(
                    instance_id,
                    "+1/+1",
                    counter_count,
                    QuantityOrigin::Effect,
                    None,
                    provider,
                )?;
            }
            let controller = stack_object.controller.clone();
            let paradigm_name = paradigm_spell_name(&stack_object.card.definition);
            if let Some(spell_name) = paradigm_name.as_deref() {
                self.establish_paradigm(&stack_object, spell_name);
            }
            let effect_exiles_resolving_spell = self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("exileResolvingSpell")
                    && modifier["cardInstanceId"].as_str()
                        == Some(stack_object.card.instance_id.as_str())
            });
            let resolving_spell_exile_counter = self
                .state
                .rule_modifiers
                .iter()
                .find(|modifier| {
                    value_kind(modifier) == Some("exileResolvingSpell")
                        && modifier["cardInstanceId"].as_str()
                            == Some(stack_object.card.instance_id.as_str())
                })
                .map(card_movement::resolving_spell_exile_counters)
                .unwrap_or_default();
            self.state.rule_modifiers.retain(|modifier| {
                value_kind(modifier) != Some("exileResolvingSpell")
                    || modifier["cardInstanceId"].as_str()
                        != Some(stack_object.card.instance_id.as_str())
            });
            // CR 702.88a: a hand-cast spell with rebound is exiled instead of
            // being put into its owner's graveyard as it resolves.
            let rebound = stack_object
                .card
                .flags
                .get("reboundEligible")
                .copied()
                .unwrap_or(false)
                && !is_spell_copy(&stack_object.card);
            // CR 702.99a: the encoded card is exiled as the spell resolves.
            let encoded_creature = self.choose_encoded_creature(&stack_object, provider)?;
            let exile_on_leave_stack = stack_object.exile_on_leave_stack
                || rebound
                || encoded_creature.is_some()
                || effect_exiles_resolving_spell
                || paradigm_name.is_some()
                || spell_exiles_after_resolution(&stack_object.card.definition)
                || spell_suspend_after_resolution(&stack_object.card.definition).is_some();
            let adventure_after_resolution = spell_is_adventure(&stack_object.card.definition);
            let suspend_after_resolution =
                spell_suspend_after_resolution(&stack_object.card.definition);
            let shuffle_into_library =
                spell_shuffles_into_library_after_resolution(&stack_object.card.definition)
                    | self.take_resolving_spell_library_move(&stack_object.card.instance_id);
            let library_position_from_top = resolution_decisions
                .get("resolutionLibraryPositionFromTop")
                .and_then(Value::as_u64)
                .and_then(|value| usize::try_from(value).ok())
                .filter(|position| *position > 0);
            let owner_index = self.player_index(&stack_object.card.owner)?;
            let mut card = stack_object.card;
            let card_id = card.instance_id.clone();
            let spell_copy = is_spell_copy(&card);
            let buyback_paid = stack_object
                .decisions
                .get("buybackMode")
                .and_then(Value::as_array)
                .is_some_and(|modes| modes.iter().any(|mode| mode.as_str() == Some("buyback")))
                || stack_object
                    .decisions
                    .get("buybackMode")
                    .and_then(Value::as_str)
                    == Some("buyback");
            if let Some(source) = &movement_source {
                card_zone_transition::reset_movement_card(&mut card, source)?;
            } else {
                reset_after_leaving_battlefield(&mut card);
            }
            if let Some(time_counters) = suspend_after_resolution {
                card.flags.insert("suspended".to_string(), true);
                card.counters.insert("time".to_string(), time_counters);
            }
            card.flags.remove("reboundEligible");
            let destination = if spell_copy {
                "ceasesToExist"
            } else if exile_on_leave_stack {
                for (counter, count) in resolving_spell_exile_counter {
                    *card.counters.entry(counter).or_default() += count;
                }
                let destination_zone = card_zone_transition::ObjectZone::Exile;
                if let Some(source) = &movement_source {
                    self.commit_card_zone_transition(
                        &mut card,
                        source,
                        &destination_zone,
                        card_zone_transition::ObjectTransitionReason::Move,
                    )?;
                }
                if rebound {
                    self.install_rebound_upkeep_trigger(&card, &controller);
                }
                if let Some(creature_id) = &encoded_creature {
                    self.encode_card(&card, creature_id, &controller)?;
                }
                // CR 716.3d: bound to this exile incarnation (CR 400.7).
                let adventure_permission = adventure_after_resolution
                    .then(|| adventure::adventure_cast_permission(&card, &controller));
                self.state.players[owner_index].exile.push(card);
                self.state.permissions.extend(adventure_permission);
                "exile"
            } else if shuffle_into_library {
                let destination_zone =
                    card_zone_transition::ObjectZone::Library(card.owner.clone());
                if let Some(source) = &movement_source {
                    self.commit_card_zone_transition(
                        &mut card,
                        source,
                        &destination_zone,
                        card_zone_transition::ObjectTransitionReason::Move,
                    )?;
                }
                self.state.players[owner_index].library.push(card);
                let owner_id = self.state.players[owner_index].id.clone();
                self.forget_imposed_library_cards(&owner_id);
                self.state.players[owner_index]
                    .library
                    .shuffle(&mut self.rng);
                "library"
            } else if let Some(position) = library_position_from_top {
                let library_len = self.state.players[owner_index].library.len();
                let insert_index = library_len.saturating_sub(position.saturating_sub(1));
                let destination_zone =
                    card_zone_transition::ObjectZone::Library(card.owner.clone());
                if let Some(source) = &movement_source {
                    self.commit_card_zone_transition(
                        &mut card,
                        source,
                        &destination_zone,
                        card_zone_transition::ObjectTransitionReason::Move,
                    )?;
                }
                self.state.players[owner_index]
                    .library
                    .insert(insert_index, card);
                "library"
            } else if buyback_paid {
                let destination_zone = card_zone_transition::ObjectZone::Hand(card.owner.clone());
                if let Some(source) = &movement_source {
                    self.commit_card_zone_transition(
                        &mut card,
                        source,
                        &destination_zone,
                        card_zone_transition::ObjectTransitionReason::Move,
                    )?;
                }
                self.state.players[owner_index].hand.push(card);
                "hand"
            } else if self.put_known_source_card_into_graveyard(
                owner_index,
                card,
                movement_source.as_ref().ok_or_else(|| {
                    EngineError::new("physical spell destination requires source identity")
                })?,
                Some(&mut *provider),
            )? {
                "graveyard"
            } else {
                "exile"
            };
            self.record_event(
                "spellResolved",
                Some(controller.clone()),
                Some(card_id.clone()),
                json!({ "destination": destination, "stackId": stack_id }),
            );
            if spell_copy {
                self.record_event(
                    "spellCopyCeasedToExist",
                    Some(controller),
                    Some(card_id),
                    json!({ "zone": "stack" }),
                );
            }
        }
        self.check_state_based_actions_with_provider(Some(provider))?;
        Ok(())
    }

    pub(in crate::engine) fn return_stack_object_to_hand(
        &mut self,
        stack_id: &str,
    ) -> Result<(), EngineError> {
        self.move_stack_object_to_owner_zone(stack_id, None)
    }

    /// Puts a spell from the stack on the top or the bottom of its owner's
    /// library (CR 400.3, 401.7). The spell is not countered: it leaves the
    /// stack and never resolves.
    pub(in crate::engine) fn put_stack_object_on_owner_library(
        &mut self,
        stack_id: &str,
        position: &str,
    ) -> Result<(), EngineError> {
        self.move_stack_object_to_owner_zone(stack_id, Some(position))
    }

    /// Moves a spell from the stack to its owner's hand, or to `library`
    /// (`top` or `bottom`) of its owner. A copy of a spell ceases to exist
    /// (CR 707.10a), and a spell exiled whenever it would leave the stack is
    /// exiled instead.
    fn move_stack_object_to_owner_zone(
        &mut self,
        stack_id: &str,
        library: Option<&str>,
    ) -> Result<(), EngineError> {
        let Some(index) = self
            .state
            .stack
            .iter()
            .position(|object| object.id == stack_id)
        else {
            return Ok(());
        };
        if !stack_object_is_spell(&self.state.stack[index]) {
            return Err(EngineError::new(
                "moving a stack ability as a physical card is unsupported",
            ));
        }
        let movement_source =
            if card_zone_transition::stack_requires_checkpoint(&self.state.stack[index]) {
                Some(self.prepare_stack_card_movement_source(index)?)
            } else {
                None
            };
        let stack_object = self.take_stack_object_with_lki(index);
        let card_id = stack_object.card.instance_id.clone();
        let owner_index = self.player_index(&stack_object.card.owner)?;
        let controller = stack_object.controller;
        let mut card = stack_object.card;
        let spell_copy = is_spell_copy(&card);
        if let Some(source) = &movement_source {
            card_zone_transition::reset_movement_card(&mut card, source)?;
        } else {
            reset_after_leaving_battlefield(&mut card);
        }
        let destination = if spell_copy {
            "ceasesToExist"
        } else if stack_object.exile_on_leave_stack {
            let destination = card_zone_transition::ObjectZone::Exile;
            let source = movement_source.as_ref().ok_or_else(|| {
                EngineError::new("physical stack departure lacks source identity")
            })?;
            self.commit_card_zone_transition(
                &mut card,
                source,
                &destination,
                card_zone_transition::ObjectTransitionReason::Move,
            )?;
            self.state.players[owner_index].exile.push(card);
            "exile"
        } else {
            let destination = if library.is_some() {
                card_zone_transition::ObjectZone::Library(card.owner.clone())
            } else {
                card_zone_transition::ObjectZone::Hand(card.owner.clone())
            };
            let source = movement_source.as_ref().ok_or_else(|| {
                EngineError::new("physical stack departure lacks source identity")
            })?;
            self.commit_card_zone_transition(
                &mut card,
                source,
                &destination,
                card_zone_transition::ObjectTransitionReason::Move,
            )?;
            let owner = &mut self.state.players[owner_index];
            match library {
                Some("bottom") => {
                    owner.library.insert(0, card);
                    "library"
                }
                Some(_) => {
                    owner.library.push(card);
                    "library"
                }
                None => {
                    owner.hand.push(card);
                    "hand"
                }
            }
        };
        let mut detail = json!({ "destination": destination, "stackId": stack_id });
        if destination == "library" {
            detail["position"] = json!(library);
        }
        self.record_event(
            "spellReturned",
            Some(controller.clone()),
            Some(card_id.clone()),
            detail,
        );
        if spell_copy {
            self.record_event(
                "spellCopyCeasedToExist",
                Some(controller),
                Some(card_id),
                json!({ "zone": "stack" }),
            );
        }
        Ok(())
    }

    #[cfg(test)]
    pub(in crate::engine) fn counter_stack_object(
        &mut self,
        stack_id: &str,
        source: &str,
        source_controller: &str,
        exile_instead: bool,
    ) -> Result<(), EngineError> {
        self.counter_stack_object_with(stack_id, source, source_controller, exile_instead, None)
    }

    /// Counters a stack object; `provider` lets the countered spell's owner
    /// choose between graveyard-destination replacements with different
    /// outcomes (CR 616.1, 701.6a).
    pub(in crate::engine) fn counter_stack_object_with(
        &mut self,
        stack_id: &str,
        source: &str,
        source_controller: &str,
        exile_instead: bool,
        provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        let Some(index) = self
            .state
            .stack
            .iter()
            .position(|object| object.id == stack_id)
        else {
            return Ok(());
        };
        if self.stack_object_cant_be_countered(&self.state.stack[index]) {
            self.record_event(
                "counterPrevented",
                Some(self.state.stack[index].controller.clone()),
                Some(self.state.stack[index].card.instance_id.clone()),
                json!({ "source": source, "stackId": stack_id }),
            );
            return Ok(());
        }
        let movement_source =
            if card_zone_transition::stack_requires_checkpoint(&self.state.stack[index]) {
                Some(self.prepare_stack_card_movement_source(index)?)
            } else {
                None
            };
        if exile_instead {
            self.state.stack[index].exile_on_leave_stack = true;
        }

        let stack_object = self.take_stack_object_with_lki(index);
        let is_spell = stack_object_is_spell(&stack_object);
        let object_kind = stack_object
            .ability_kind
            .clone()
            .unwrap_or_else(|| "spell".to_string());
        let card_id = stack_object.card.instance_id.clone();
        let controller = stack_object.controller;
        if !is_spell {
            self.record_event(
                "spellCountered",
                Some(controller),
                Some(card_id),
                json!({
                    "destination": "counteredAbility",
                    "objectKind": object_kind,
                    "source": source,
                    "counterSourceControllerId": source_controller,
                    "stackId": stack_id,
                }),
            );
            return Ok(());
        }

        let owner_index = self.player_index(&stack_object.card.owner)?;
        let countered_definition = stack_object.card.definition.clone();
        // The player who cast the countered spell (CR 601.2a), from its cast
        // record; a copy that was not cast has none.
        let caster_id = self
            .stack_object_cast_record(stack_id)
            .and_then(|record| record.player_id.clone());
        let mut card = stack_object.card;
        let graveyard_owner = card.owner.clone();
        let spell_copy = is_spell_copy(&card);
        if let Some(source) = &movement_source {
            card_zone_transition::reset_movement_card(&mut card, source)?;
        } else {
            reset_after_leaving_battlefield(&mut card);
        }
        let mut graveyard_card = None;
        let destination = if spell_copy {
            "ceasesToExist"
        } else if stack_object.exile_on_leave_stack {
            let destination = card_zone_transition::ObjectZone::Exile;
            let source = movement_source.as_ref().ok_or_else(|| {
                EngineError::new("physical stack departure lacks source identity")
            })?;
            self.commit_card_zone_transition(
                &mut card,
                source,
                &destination,
                card_zone_transition::ObjectTransitionReason::Move,
            )?;
            self.state.players[owner_index].exile.push(card);
            "exile"
        } else {
            if self.put_known_source_card_into_graveyard(
                owner_index,
                card,
                movement_source.as_ref().ok_or_else(|| {
                    EngineError::new("physical stack departure lacks source identity")
                })?,
                provider,
            )? {
                graveyard_card = Some(
                    self.state.players[owner_index]
                        .graveyard
                        .last()
                        .filter(|card| card.instance_id == card_id)
                        .ok_or_else(|| {
                            EngineError::new("countered spell destination commitment disappeared")
                        })?
                        .clone(),
                );
                "graveyard"
            } else {
                "exile"
            }
        };
        self.record_event(
            "spellCountered",
            Some(controller.clone()),
            Some(card_id.clone()),
            json!({
                "destination": destination,
                "objectKind": object_kind,
                "source": source,
                "counterSourceControllerId": source_controller,
                "stackId": stack_id,
                "casterId": caster_id,
                "typeLine": countered_definition.type_line.clone(),
            }),
        );
        self.publish_spell_countered(source_controller, &countered_definition);
        if let Some(graveyard_card) = graveyard_card {
            self.enqueue_cards_entered_graveyard_triggers_from(
                &graveyard_owner,
                std::slice::from_ref(&graveyard_card),
                "stack",
            );
        }
        if spell_copy {
            self.record_event(
                "spellCopyCeasedToExist",
                Some(controller),
                Some(card_id),
                json!({ "zone": "stack" }),
            );
        }
        Ok(())
    }

    pub(in crate::engine) fn counter_spell(
        &mut self,
        stack_id: &str,
        source: &str,
        source_controller: &str,
        exile_instead: bool,
        provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        let is_spell = self
            .state
            .stack
            .iter()
            .find(|object| object.id == stack_id)
            .is_some_and(stack_object_is_spell);
        if !is_spell {
            return Ok(());
        }
        self.counter_stack_object_with(stack_id, source, source_controller, exile_instead, provider)
    }
}
