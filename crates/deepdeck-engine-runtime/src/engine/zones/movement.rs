//! Moving cards between zones: graveyard, exile, hand and library.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn take_card_from_player_zones(
        player: &mut EnginePlayer,
        instance_id: &str,
    ) -> Option<CardInstance> {
        for zone in [
            &mut player.library,
            &mut player.hand,
            &mut player.graveyard,
            &mut player.exile,
            &mut player.sideboard,
            &mut player.command_zone,
        ] {
            if let Some(index) = zone.iter().position(|card| card.instance_id == instance_id) {
                let mut card = zone.remove(index);
                Self::clear_tracked_zone_identity(&mut card);
                return Some(card);
            }
        }
        None
    }

    pub(in crate::engine) fn take_card_from_player_named_zone(
        player: &mut EnginePlayer,
        zone_name: &str,
        instance_id: &str,
    ) -> Option<CardInstance> {
        let zone = match zone_name {
            "library" => &mut player.library,
            "hand" => &mut player.hand,
            "graveyard" => &mut player.graveyard,
            "exile" => &mut player.exile,
            _ => return None,
        };
        let index = zone
            .iter()
            .position(|card| card.instance_id == instance_id)?;
        let mut card = zone.remove(index);
        Self::clear_tracked_zone_identity(&mut card);
        Some(card)
    }

    pub(in crate::engine) fn move_card_to_exile(
        &mut self,
        instance_id: &str,
        from_zone: &str,
        from_player_id: &str,
        reason: &str,
    ) -> Result<bool, EngineError> {
        let from_player_index = self.player_index(from_player_id)?;
        let source_zone = match from_zone {
            "library" => &mut self.state.players[from_player_index].library,
            "graveyard" => &mut self.state.players[from_player_index].graveyard,
            "hand" => &mut self.state.players[from_player_index].hand,
            _ => return Ok(false),
        };
        let Some(card_index) = source_zone
            .iter()
            .position(|card| card.instance_id == instance_id)
        else {
            return Ok(false);
        };
        let mut card =
            self.take_zone_card_for_movement(from_player_index, from_zone, card_index)?;
        let owner_id = card.owner.clone();
        let owner_index = self.player_index(&owner_id)?;
        card_zone_transition::reset_owned_movement_card(&mut card)?;
        card.controller = owner_id.clone();
        card.flags.insert("faceDown".to_string(), false);
        self.put_owned_card_into_exile(owner_index, card)?;
        self.record_event(
            "cardExiled",
            Some(from_player_id.to_string()),
            Some(instance_id.to_string()),
            json!({ "from": from_zone, "reason": reason }),
        );
        if from_zone == "graveyard" {
            self.enqueue_cards_left_graveyard_triggers(from_player_id, &[instance_id.to_string()]);
        }
        Ok(true)
    }

    fn replace_leaving_battlefield_with_exile(
        &mut self,
        instance_id: &str,
        intended_destination: &str,
    ) -> Result<bool, EngineError> {
        let replaces = self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("exileIfLeavesBattlefield")
                && modifier["cardInstanceId"].as_str() == Some(instance_id)
        });
        if !replaces {
            return Ok(false);
        }
        self.exile_permanent(instance_id)?;
        self.record_event(
            "zoneChangeReplacedByExile",
            None,
            Some(instance_id.to_string()),
            json!({ "intendedDestination": intended_destination }),
        );
        Ok(true)
    }

    /// Moves a permanent whose move to a graveyard is replaced by the exile
    /// `plan` settled on, or by the graveyard-destination replacement its
    /// controller preferred to that exile (CR 616.1).
    fn move_under_planned_departure(
        &mut self,
        permanent: &CardInstance,
        plan: &battlefield_departure::PlannedGraveyardDeparture,
        reason: &str,
        trigger_sources: &death_trigger_batch::DeathTriggerSourceSnapshot,
    ) -> Result<(), EngineError> {
        use battlefield_departure::PlannedGraveyardOutcome;
        let instance_id = permanent.instance_id.as_str();
        match &plan.outcome {
            PlannedGraveyardOutcome::DeathReplacedWithExile {
                source,
                on_replaced,
            } => {
                self.record_event(
                    "deathReplacedWithExile",
                    None,
                    Some(instance_id.to_string()),
                    json!({ "reason": reason }),
                );
                self.exile_permanent(instance_id)?;
                if let Some(ability) = on_replaced {
                    self.put_triggered_ability_on_stack_with_origin(
                        source,
                        ability.clone(),
                        BTreeMap::new(),
                        trigger_multiplicity::TriggerOrigin::Unproven,
                    );
                    self.check_quantity_failure()?;
                }
            }
            PlannedGraveyardOutcome::LeavingBattlefieldReplacedWithExile => {
                self.replace_leaving_battlefield_with_exile(instance_id, "graveyard")?;
            }
            PlannedGraveyardOutcome::DeathReplacedByRuleModifier { modifier_kind } => {
                self.consume_death_rule_modifier(instance_id, modifier_kind);
                self.exile_permanent(instance_id)?;
                self.record_event(
                    "deathReplacedByExile",
                    None,
                    Some(instance_id.to_string()),
                    json!({ "reason": reason }),
                );
            }
            PlannedGraveyardOutcome::MoveTo(_) => {
                let installed =
                    self.install_planned_graveyard_departure(permanent, plan, reason)?;
                self.publish_installed_graveyard_departure_with_sources(
                    &installed,
                    reason,
                    Some(trigger_sources.sources()),
                )?;
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub(in crate::engine) fn move_permanent_to_graveyard_internal(
        &mut self,
        instance_id: &str,
        reason: &str,
    ) -> Result<(), EngineError> {
        self.move_permanent_to_graveyard_internal_with(instance_id, reason, None)
    }

    pub(in crate::engine) fn move_permanent_to_graveyard_internal_with(
        &mut self,
        instance_id: &str,
        reason: &str,
        provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        if self.permanent_position(instance_id).is_none() {
            return Ok(());
        }
        let trigger_sources = self.capture_death_trigger_source_snapshot();
        self.move_permanent_to_graveyard_internal_with_death_sources(
            instance_id,
            reason,
            &trigger_sources,
            provider,
        )
    }

    pub(in crate::engine) fn move_permanent_to_graveyard_internal_with_death_sources(
        &mut self,
        instance_id: &str,
        reason: &str,
        trigger_sources: &death_trigger_batch::DeathTriggerSourceSnapshot,
        provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        if self.permanent_position(instance_id).is_none() {
            return Ok(());
        }
        if reason == "destroyed" {
            let umbra_armor = self
                .state
                .players
                .iter()
                .flat_map(|player| player.battlefield.iter())
                .find(|attachment| {
                    attachment.attached_to.as_deref() == Some(instance_id)
                        && self.permanent_has_keyword(attachment, "umbraArmor")
                })
                .map(|attachment| attachment.instance_id.clone());
            if let Some(umbra_armor) = umbra_armor {
                if let Some((player_index, card_index)) = self.permanent_position(instance_id) {
                    self.state.players[player_index].battlefield[card_index].damage_marked = 0;
                }
                self.move_permanent_to_graveyard_with(&umbra_armor, "destroyed", provider)?;
                self.record_event(
                    "destructionReplacedByUmbraArmor",
                    None,
                    Some(instance_id.to_string()),
                    json!({ "auraInstanceId": umbra_armor }),
                );
                return Ok(());
            }
        }
        if matches!(reason, "destroyed" | "lethalDamage") {
            if self.regeneration_shield_available(instance_id) {
                self.consume_regeneration_shield(instance_id, reason);
                return Ok(());
            }
        }
        if reason == "destroyed"
            && self
                .permanent_position(instance_id)
                .is_some_and(|(player_index, card_index)| {
                    self.permanent_has_keyword(
                        &self.state.players[player_index].battlefield[card_index],
                        "indestructible",
                    )
                })
        {
            return Ok(());
        }
        if reason == "destroyed"
            && self.remove_counters_from_permanent(instance_id, "shield", 1, "wouldBeDestroyed")
                == 1
        {
            self.record_event(
                "destructionPrevented",
                None,
                Some(instance_id.to_string()),
                json!({ "reason": "shieldCounter" }),
            );
            return Ok(());
        }
        let modifiers = self.battlefield_static_modifiers();
        if let Some(permanent) = self
            .permanent_position(instance_id)
            .map(|(player_index, card_index)| {
                self.state.players[player_index].battlefield[card_index].clone()
            })
            .filter(|permanent| {
                !self
                    .propose_own_departure_replacements(permanent, &modifiers)
                    .is_empty()
            })
        {
            let plan = self.plan_graveyard_departure_with(&permanent, &modifiers, provider)?;
            return self.move_under_planned_departure(&permanent, &plan, reason, trigger_sources);
        }
        let died = self.commit_permanent_graveyard_move_with_sources(
            instance_id,
            reason,
            destruction_batch::FrozenGraveyardDestination::EvaluateLive,
            Some(trigger_sources.sources()),
            provider,
        )?;
        if let Some(died) = died.as_ref() {
            self.publish_committed_death_triggers(died, reason, trigger_sources);
        }
        Ok(())
    }

    #[cfg(test)]
    pub(in crate::engine) fn destroy_permanent_from_stack(
        &mut self,
        instance_id: &str,
        stack_object: &StackObject,
    ) -> Result<(), EngineError> {
        self.destroy_permanent_from_stack_with(instance_id, stack_object, None)
    }

    /// Destroys one permanent; `provider` chooses between
    /// graveyard-destination replacements with different outcomes.
    pub(in crate::engine) fn destroy_permanent_from_stack_with(
        &mut self,
        instance_id: &str,
        stack_object: &StackObject,
        provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        let destroyed = self
            .permanent_position(instance_id)
            .map(|(player_index, card_index)| {
                self.state.players[player_index].battlefield[card_index].clone()
            });
        // CR 603.10a: a destruction trigger looks back to the board before
        // the permanent left, so an observer destroyed by the same event
        // still triggers, and the permanent is read as it was.
        let sources = destroyed
            .as_ref()
            .filter(|destroyed| destroyed.controller != stack_object.controller)
            .map(|destroyed| self.controlled_destruction_observers(destroyed))
            .unwrap_or_default();
        self.move_permanent_to_graveyard_with(instance_id, "destroyed", provider)?;
        let Some(destroyed) = destroyed else {
            return Ok(());
        };
        if self.permanent_position(instance_id).is_some() {
            return Ok(());
        }
        self.record_event(
            "permanentDestroyed",
            Some(stack_object.controller.clone()),
            Some(instance_id.to_string()),
            json!({ "destroyedControllerId": destroyed.controller }),
        );
        for (source, rule) in sources {
            self.put_triggered_ability_on_stack_with_decisions(
                &source,
                rule,
                BTreeMap::from([(
                    "triggeringPlayerId".to_string(),
                    Value::String(stack_object.controller.clone()),
                )]),
            );
            self.check_quantity_failure()?;
        }
        Ok(())
    }

    /// The triggered rules that observe a spell or ability of an opponent
    /// destroying `destroyed`, a permanent still on the battlefield.
    fn controlled_destruction_observers(
        &self,
        destroyed: &CardInstance,
    ) -> Vec<(CardInstance, Value)> {
        self.state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|source| source.controller == destroyed.controller)
            .flat_map(|source| {
                source
                    .definition
                    .printed_rules()
                    .iter()
                    .filter(|rule| {
                        triggered_rule_supported(rule)
                            && value_kind(&rule["event"])
                                == Some("opponentDestroyedControlledPermanent")
                            && self.permanent_matches_effective_filter(
                                destroyed,
                                &rule["event"]["where"],
                            )
                    })
                    .cloned()
                    .map(|rule| (source.clone(), rule))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    pub(in crate::engine) fn return_earthbent_card(
        &mut self,
        instance_id: &str,
        source_zone: &str,
    ) -> Result<(), EngineError> {
        let found = self
            .prepare_card_movement_source(instance_id, None)?
            .filter(|source| source.zone.name() == source_zone)
            .map(|source| self.take_prepared_movement_card(source))
            .transpose()?;
        let Some(mut card) = found else {
            return Ok(());
        };
        card_zone_transition::reset_owned_movement_card(&mut card)?;
        let owner_index = self.player_index(&card.owner)?;
        card.controller = card.owner.clone();
        card.tapped = true;
        card.summoning_sick = true;
        self.commit_movement_identity(
            &mut card,
            &card_zone_transition::ObjectZone::Battlefield,
            card_zone_transition::ObjectTransitionReason::Move,
        )?;
        let trigger_source = card.clone();
        self.state.players[owner_index].battlefield.push(card.card);
        self.record_event(
            "earthbentLandReturned",
            Some(trigger_source.controller.clone()),
            Some(instance_id.to_string()),
            json!({ "from": source_zone, "tapped": true }),
        );
        self.enqueue_enter_battlefield_triggers(&trigger_source);
        Ok(())
    }

    fn restore_stored_copy_aura(&mut self, source_id: &str) {
        let restorations = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("storedCopyAura")
                    && modifier["sourceCardInstanceId"].as_str() == Some(source_id)
            })
            .cloned()
            .collect::<Vec<_>>();
        for restoration in &restorations {
            let Some(target_id) = restoration["targetCardInstanceId"].as_str() else {
                continue;
            };
            let Ok(original_definition) =
                serde_json::from_value::<CardDefinition>(restoration["originalDefinition"].clone())
            else {
                continue;
            };
            if let Some((player_index, card_index)) = self.permanent_position(target_id) {
                self.state.players[player_index].battlefield[card_index].definition =
                    original_definition.into();
            }
        }
        self.state.rule_modifiers.retain(|modifier| {
            !restorations
                .iter()
                .any(|restoration| restoration == modifier)
        });
    }

    pub(in crate::engine) fn apply_stored_copy_aura(&mut self, source_id: &str) {
        self.restore_stored_copy_aura(source_id);
        let Some((source_player, source_index)) = self.permanent_position(source_id) else {
            return;
        };
        let source = self.state.players[source_player].battlefield[source_index].clone();
        let Some(modifier) = source.definition.printed_rules().iter().find_map(|rule| {
            (value_kind(rule) == Some("staticAbility"))
                .then(|| rule["modifiers"].as_array())
                .flatten()
                .and_then(|modifiers| {
                    modifiers.iter().find(|modifier| {
                        value_kind(modifier) == Some("copyAttachedFromStoredCreature")
                    })
                })
        }) else {
            return;
        };
        let decision_id = modifier["decisionId"].as_str().unwrap_or("chosenCreature");
        let Some(chosen_id) = stored_decision_value(&source.definition, decision_id) else {
            return;
        };
        let Some(target_id) = source.attached_to.as_deref() else {
            return;
        };
        let Some((chosen_player, chosen_index)) = self.permanent_position(chosen_id) else {
            return;
        };
        let Some((target_player, target_index)) = self.permanent_position(target_id) else {
            return;
        };
        let chosen_definition = self.state.players[chosen_player].battlefield[chosen_index]
            .definition
            .clone();
        let original_definition = self.state.players[target_player].battlefield[target_index]
            .definition
            .clone();
        let mut copied_definition = chosen_definition;
        copied_definition.is_commander = original_definition.is_commander;
        copied_definition.is_token = original_definition.is_token;
        copied_definition.is_game_piece = original_definition.is_game_piece;
        copied_definition.is_sideboard = original_definition.is_sideboard;
        self.state.players[target_player].battlefield[target_index].definition = copied_definition;
        self.state.rule_modifiers.push(json!({
            "kind": "storedCopyAura",
            "sourceCardInstanceId": source_id,
            "targetCardInstanceId": target_id,
            "originalDefinition": original_definition,
        }));
    }

    /// CR 704.5m / 303.4d: Auras whose enchant restriction (or protection of
    /// the enchanted permanent) no longer permits their attachment. An Aura
    /// whose restriction names a card zone (`creature card in a graveyard`)
    /// is legally attached only to a card still matching it in that zone
    /// (CR 303.4a, 704.5m).
    pub(in crate::engine) fn illegally_attached_auras(&self) -> Vec<String> {
        self.state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|aura| !aura.flags.get("phasedOut").copied().unwrap_or(false))
            .filter_map(|aura| {
                let enchant_ability = enchant_ability_of(&aura.definition)?;
                if enchant_ability.get("players").is_some() {
                    let legal = aura
                        .attached_to
                        .as_deref()
                        .is_some_and(|player_id| self.aura_may_enchant_player(aura, player_id));
                    return (!legal).then(|| aura.instance_id.clone());
                }
                if enchant_ability.get("where").is_none() {
                    return None;
                }
                if enchant_ability.get("zone").is_some() {
                    let legal = aura.attached_to.as_deref().is_some_and(|attached_id| {
                        self.selection_candidates_with_decisions(
                            &aura.controller,
                            &enchant_candidates_shape(enchant_ability),
                            &BTreeMap::new(),
                            false,
                        )
                        .is_some_and(|candidates| {
                            candidates.contains(&TargetRef::Card {
                                instance_id: attached_id.to_string(),
                            })
                        })
                    });
                    return (!legal).then(|| aura.instance_id.clone());
                }
                let legal = aura.attached_to.as_deref().is_some_and(|attached_id| {
                    // CR 607.2a: `enchant creature put onto the battlefield
                    // with this Aura` permits only the object its linked
                    // ability recorded.
                    if enchant_ability["linkedToSource"].as_bool() == Some(true)
                        && self.linked_object_target(&aura.instance_id)
                            != Some(TargetRef::Permanent {
                                instance_id: attached_id.to_string(),
                            })
                    {
                        return false;
                    }
                    let Some((player_index, card_index)) = self.permanent_position(attached_id)
                    else {
                        return false;
                    };
                    let host = &self.state.players[player_index].battlefield[card_index];
                    host.flags.get("phasedOut").copied().unwrap_or(false)
                        || ((!self.permanent_is_protected_from_card(host, &aura.definition)
                            || self.protection_spares_aura(host, aura))
                            && !self.permanent_is_protected_from_player(host, &aura.controller)
                            && self
                                .selection_candidates_with_decisions(
                                    &aura.controller,
                                    &enchant_candidates_shape(enchant_ability),
                                    &BTreeMap::new(),
                                    false,
                                )
                                .is_some_and(|candidates| {
                                    candidates.contains(&TargetRef::Permanent {
                                        instance_id: attached_id.to_string(),
                                    })
                                }))
                });
                (!legal).then(|| aura.instance_id.clone())
            })
            .collect()
    }

    pub(in crate::engine) fn handle_attachment_target_left(&mut self, instance_id: &str) {
        self.restore_stored_copy_aura(instance_id);
        let mut auras = Vec::new();
        let mut unattached = Vec::new();
        for player in &mut self.state.players {
            for attachment in &mut player.battlefield {
                if attachment.attached_to.as_deref() != Some(instance_id) {
                    continue;
                }
                if attachment.flags.remove("bestowedAura").unwrap_or(false) {
                    attachment.attached_to = None;
                    unattached.push(attachment.instance_id.clone());
                    if let Some(original_type_line) = attachment
                        .definition
                        .printed_rules()
                        .iter()
                        .find(|rule| value_kind(rule) == Some("bestowOriginalTypeLine"))
                        .and_then(|rule| rule["value"].as_str())
                        .map(ToOwned::to_owned)
                    {
                        attachment.definition.type_line = original_type_line;
                    }
                    attachment
                        .definition
                        .printed_rules_mut()
                        .retain(|rule| value_kind(rule) != Some("bestowOriginalTypeLine"));
                    continue;
                }
                let is_aura = attachment.definition.printed_rules().iter().any(|rule| {
                    value_kind(rule) == Some("keywordAbility")
                        && value_kind(&rule["ability"]) == Some("enchant")
                });
                if is_aura {
                    auras.push(attachment.instance_id.clone());
                } else {
                    attachment.attached_to = None;
                    unattached.push(attachment.instance_id.clone());
                }
            }
        }
        // CR 301.5c: an Equipment or bestowed Aura stays on the battlefield
        // unattached from the permanent that left.
        for attachment_id in unattached {
            self.publish_attachment_changed(&attachment_id, Some(instance_id), None);
        }
        for aura_id in auras {
            // Nobody is asked here: an Aura whose controller has to choose
            // between replacements stays attached to nothing until the next
            // state-based action moves it (CR 704.5m), which asks.
            if self.graveyard_move_needs_a_choice(&aura_id) {
                continue;
            }
            if let Err(error) = self.move_permanent_to_graveyard(&aura_id, "unattachedAura") {
                self.defer_quantity_failure(error);
                return;
            }
        }
    }

    pub(in crate::engine) fn exile_permanent(
        &mut self,
        instance_id: &str,
    ) -> Result<(), EngineError> {
        let Some(movement) = self.install_permanent_exile_move(instance_id)? else {
            return Ok(());
        };
        self.publish_installed_battlefield_departure(&movement, "exiled")
    }

    pub(in crate::engine) fn return_permanent_to_hand(
        &mut self,
        instance_id: &str,
    ) -> Result<(), EngineError> {
        if self.permanent_position(instance_id).is_none() {
            return Ok(());
        }
        if self.replace_leaving_battlefield_with_exile(instance_id, "hand")? {
            return Ok(());
        }
        let observers = self.capture_battlefield_departure_trigger_sources();
        self.remove_prepared_spell_copy(instance_id);
        let Some((controller_index, card_index)) = self.permanent_position(instance_id) else {
            return Ok(());
        };
        let movement_source = self
            .prepare_card_movement_source(instance_id, None)?
            .ok_or_else(|| EngineError::new("battlefield return source identity is missing"))?;
        let target_numeric_departure = self.prepare_target_numeric_departure(instance_id);
        self.capture_pending_source_lki(instance_id);
        let mut card = self.state.players[controller_index]
            .battlefield
            .remove(card_index);
        self.confirm_target_numeric_departure(target_numeric_departure);
        let last_known = card.clone();
        // CR 608.2h: the last-known creature status, read while the
        // permanent's continuous effects still describe it.
        let last_known_was_creature = self.permanent_is_creature(&last_known);
        card_zone_transition::reset_movement_card(&mut card, &movement_source)?;
        let owner_index = self.player_index(&card.owner)?;
        let destination = card_zone_transition::ObjectZone::Hand(card.owner.clone());
        self.commit_card_zone_transition(
            &mut card,
            &movement_source,
            &destination,
            card_zone_transition::ObjectTransitionReason::Move,
        )?;
        self.state.players[owner_index].hand.push(card);
        self.record_event(
            "permanentReturned",
            None,
            Some(instance_id.to_string()),
            json!({}),
        );
        self.record_permanent_left_battlefield(&last_known, "hand", last_known_was_creature);
        self.enqueue_permanent_left_triggers_with_sources(&last_known, "hand", &observers, None);
        self.handle_attachment_target_left(instance_id);
        self.refresh_control_effects();
        Ok(())
    }

    pub(in crate::engine) fn put_permanent_on_owner_library(
        &mut self,
        instance_id: &str,
        position: &str,
    ) -> Result<(), EngineError> {
        if self.replace_leaving_battlefield_with_exile(instance_id, "library")? {
            return Ok(());
        }
        let observers = self.capture_battlefield_departure_trigger_sources();
        self.remove_prepared_spell_copy(instance_id);
        let Some((controller_index, card_index)) = self.permanent_position(instance_id) else {
            return Ok(());
        };
        let movement_source = self
            .prepare_card_movement_source(instance_id, None)?
            .ok_or_else(|| EngineError::new("battlefield return source identity is missing"))?;
        let target_numeric_departure = self.prepare_target_numeric_departure(instance_id);
        self.capture_pending_source_lki(instance_id);
        let mut card = self.state.players[controller_index]
            .battlefield
            .remove(card_index);
        self.confirm_target_numeric_departure(target_numeric_departure);
        let last_known = card.clone();
        // CR 608.2h: the last-known creature status, read while the
        // permanent's continuous effects still describe it.
        let last_known_was_creature = self.permanent_is_creature(&last_known);
        card_zone_transition::reset_movement_card(&mut card, &movement_source)?;
        let owner_index = self.player_index(&card.owner)?;
        let destination = card_zone_transition::ObjectZone::Library(card.owner.clone());
        self.commit_card_zone_transition(
            &mut card,
            &movement_source,
            &destination,
            card_zone_transition::ObjectTransitionReason::Move,
        )?;
        if position == "bottom" {
            self.state.players[owner_index].library.insert(0, card);
        } else if position == "secondFromTop" {
            let insert_at = self.state.players[owner_index]
                .library
                .len()
                .saturating_sub(1);
            self.state.players[owner_index]
                .library
                .insert(insert_at, card);
        } else {
            self.state.players[owner_index].library.push(card);
        }
        self.record_event(
            if position == "bottom" {
                "permanentPutOnLibraryBottom"
            } else {
                "permanentPutOnLibraryTop"
            },
            Some(last_known.controller.clone()),
            Some(instance_id.to_string()),
            json!({ "owner": last_known.owner, "position": position }),
        );
        self.record_permanent_left_battlefield(&last_known, "library", last_known_was_creature);
        self.enqueue_permanent_left_triggers_with_sources(&last_known, "library", &observers, None);
        self.handle_attachment_target_left(instance_id);
        self.refresh_control_effects();
        Ok(())
    }
}
