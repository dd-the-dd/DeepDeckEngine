//! State-based actions (CR 704).

use super::*;

impl GameEngine {
    pub(super) fn check_state_based_actions(&mut self) {
        let _ = self.check_state_based_actions_with_provider(None);
    }

    pub(super) fn check_state_based_actions_pass_with_provider(
        &mut self,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        loop {
            // All state-based actions of one pass happen simultaneously (CR
            // 704.3). CR 113.6: card-population grants follow their
            // populations.
            self.refresh_card_rule_grants();
            self.refresh_card_color_effects();
            let scope = self.begin_event_batch();
            let result = self.check_state_based_actions_pass_in_batch(
                replacement_pipeline::reborrow_chooser(&mut provider),
            );
            self.end_event_batch(scope);
            self.refresh_card_rule_grants();
            self.refresh_card_color_effects();
            // CR 704.3: a creature its unattached Equipment kept alive is
            // seen by the next check.
            if !result? {
                return Ok(());
            }
        }
    }

    /// Whether an attachment came off, which calls for another check.
    fn check_state_based_actions_pass_in_batch(
        &mut self,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<bool, EngineError> {
        self.check_quantity_failure()?;
        self.expire_watched_durations();
        self.remove_ineligible_permanents_from_combat();
        // CR 702.145c-d, 702.145f-g: immediate checks, not state-based
        // actions, performed whenever those are checked.
        self.apply_day_night_keywords();
        let enduring_story_players = self
            .state
            .players
            .iter()
            .filter(|player| {
                player.battlefield.iter().any(|permanent| {
                    permanent.definition.printed_rules().iter().any(|rule| {
                        value_kind(rule) == Some("keywordAbility")
                            && value_kind(&rule["ability"]) == Some("storied")
                    })
                })
            })
            .filter(|player| {
                player
                    .battlefield
                    .iter()
                    .filter(|permanent| {
                        has_card_type(&permanent.definition, "Artifact")
                            || self.permanent_is_legendary(permanent)
                            || type_line_contains(&permanent.definition.type_line, "Saga")
                    })
                    .count()
                    >= 3
            })
            .filter(|player| {
                !self.state.rule_modifiers.iter().any(|modifier| {
                    value_kind(modifier) == Some("enduringStory")
                        && modifier["playerId"].as_str() == Some(player.id.as_str())
                })
            })
            .map(|player| player.id.clone())
            .collect::<Vec<_>>();
        for player_id in enduring_story_players {
            self.state.rule_modifiers.push(json!({
                "kind": "enduringStory",
                "playerId": player_id,
            }));
            self.record_event("enduringStoryGained", Some(player_id), None, json!({}));
        }
        let blessing_players = self
            .state
            .players
            .iter()
            .filter(|player| player.battlefield.len() >= 10)
            .filter(|player| {
                player.battlefield.iter().any(|permanent| {
                    permanent.definition.printed_rules().iter().any(|rule| {
                        value_kind(rule) == Some("keywordAbility")
                            && value_kind(&rule["ability"]) == Some("ascend")
                    })
                })
            })
            .filter(|player| {
                !self.state.rule_modifiers.iter().any(|modifier| {
                    value_kind(modifier) == Some("cityBlessing")
                        && modifier["playerId"].as_str() == Some(player.id.as_str())
                })
            })
            .map(|player| player.id.clone())
            .collect::<Vec<_>>();
        for player_id in blessing_players {
            self.state.rule_modifiers.push(json!({
                "kind": "cityBlessing",
                "playerId": player_id,
            }));
            self.record_event("cityBlessingGained", Some(player_id), None, json!({}));
        }
        // CR 702.179a: start your engines! sets a player's missing speed.
        self.start_engines_state_based_action();
        let mut legend_rule_exemptions = self
            .battlefield_static_modifiers()
            .into_iter()
            .filter(|(_, modifier)| value_kind(modifier) == Some("ignoreLegendRuleForSubtype"))
            .flat_map(|(source, modifier)| {
                self.state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(move |permanent| {
                        permanent.controller == source.controller
                            && modifier["subtype"].as_str().is_some_and(|subtype| {
                                type_line_contains(&permanent.definition.type_line, subtype)
                            })
                    })
                    .map(|permanent| permanent.instance_id.clone())
            })
            .collect::<BTreeSet<_>>();
        legend_rule_exemptions.extend(self.legend_rule_waived_permanents());
        let legendary_groups = self
            .state
            .players
            .iter()
            .filter(|player| {
                !self.state.rule_modifiers.iter().any(|modifier| {
                    value_kind(modifier) == Some("ignoreLegendRule")
                        && modifier["playerId"].as_str() == Some(player.id.as_str())
                        && modifier["expiresAfterTurn"].as_u64()
                            == Some(u64::from(self.state.turn_number))
                })
            })
            .flat_map(|player| {
                let mut groups = BTreeMap::<String, Vec<CardInstance>>::new();
                for permanent in &player.battlefield {
                    if !legend_rule_exemptions.contains(&permanent.instance_id)
                        && self.permanent_is_legendary(permanent)
                    {
                        groups
                            .entry(permanent.definition.name.clone())
                            .or_default()
                            .push(permanent.clone());
                    }
                }
                groups
                    .into_iter()
                    .filter(|(_, permanents)| permanents.len() > 1)
                    .map(|(name, permanents)| (player.id.clone(), name, permanents))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let mut legend_rule_moves = Vec::new();
        for (player_id, name, permanents) in legendary_groups {
            let options = permanents
                .iter()
                .map(|permanent| LegalAction {
                    id: format!("legend-rule:{}:{}", player_id, permanent.instance_id),
                    kind: ActionKind::ChooseResolution,
                    player_id: player_id.clone(),
                    label: format!("Keep {}", permanent.definition.name),
                    card_instance_id: Some(permanent.instance_id.clone()),
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::from([(
                        "legendRuleKeep".to_string(),
                        Value::String(permanent.instance_id.clone()),
                    )]),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                })
                .collect::<Vec<_>>();
            let request = EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("legend-rule:{}:{}", player_id, self.state.events.len()),
                kind: DecisionKind::ResolutionChoice,
                player_id: player_id.clone(),
                source_card: None,
                source_card_instance_id: None,
                choice: Some(DecisionChoice::OptionSelection {
                    decision_id: "legendRuleKeep".to_string(),
                    options: permanents
                        .iter()
                        .map(|permanent| permanent.instance_id.clone())
                        .collect(),
                    prompt: format!("Choose one {name} to keep"),
                }),
                options,
            };
            let selected_index = if let Some(decision_provider) = provider.as_deref_mut() {
                if request.options.len() > 1 {
                    self.branching_decision_sequence
                        .set(self.branching_decision_sequence.get().saturating_add(1));
                }
                self.check_quantity_failure()?;
                decision_provider.choose(&self.state, &self.state.addressed_request(&request))?
            } else {
                0
            };
            let kept_id = request
                .options
                .get(selected_index)
                .and_then(|option| option.card_instance_id.clone())
                .ok_or_else(|| {
                    EngineError::new(format!(
                        "decision provider selected invalid legend-rule option {selected_index}"
                    ))
                })?;
            let moved_ids = permanents
                .iter()
                .filter(|permanent| permanent.instance_id != kept_id)
                .map(|permanent| permanent.instance_id.clone())
                .collect::<Vec<_>>();
            legend_rule_moves.push((player_id, name, kept_id, moved_ids));
        }
        for (player_id, name, kept_id, moved_ids) in legend_rule_moves {
            for instance_id in &moved_ids {
                self.move_permanent_to_graveyard_with(
                    instance_id,
                    "legendRule",
                    replacement_pipeline::reborrow_chooser(&mut provider),
                )?;
            }
            self.record_event(
                "legendRuleApplied",
                Some(player_id),
                Some(kept_id.clone()),
                json!({
                    "name": name,
                    "keptCardInstanceId": kept_id,
                    "movedCardInstanceIds": moved_ids,
                }),
            );
        }
        let completed_sagas = self.completed_sagas_ready_to_sacrifice();
        for instance_id in completed_sagas {
            self.move_permanent_to_graveyard_with(
                &instance_id,
                "sacrificed",
                replacement_pipeline::reborrow_chooser(&mut provider),
            )?;
        }
        // CR 704.5f-g read every creature of one unchanged board: its static
        // modifiers are collected once for the whole check, not per creature.
        let (zero_toughness, lethal) = {
            let _static_modifier_frame = statics::StaticModifierFrame::enter(self);
            self.state
                .players
                .iter()
                .flat_map(|player| player.battlefield.iter())
                .filter(|card| {
                    self.permanent_is_creature(card)
                        && card.damage_marked >= self.current_toughness(card)
                })
                .map(|card| {
                    (
                        card.instance_id.clone(),
                        self.current_toughness(card) <= 0,
                        self.permanent_has_keyword(card, "indestructible"),
                    )
                })
                .filter(|(_, zero_toughness, indestructible)| *zero_toughness || !indestructible)
                .map(|(instance_id, zero_toughness, _)| (instance_id, zero_toughness))
                .partition::<Vec<_>, _>(|(_, zero_toughness)| *zero_toughness)
        };
        if !lethal.is_empty() || !zero_toughness.is_empty() {
            let lethal_trigger_sources = self.capture_death_trigger_source_snapshot();
            let previous_frame = self.enter_graveyard_observer_frame(&lethal_trigger_sources);
            // CR 704.5f: a creature with toughness 0 or less is not destroyed,
            // so neither indestructible nor regeneration keeps it.
            let dying = zero_toughness.into_iter().chain(lethal);
            let moved = dying
                .into_iter()
                .try_for_each(|(instance_id, zero_toughness)| {
                    self.move_permanent_to_graveyard_internal_with_death_sources(
                        &instance_id,
                        if zero_toughness {
                            "zeroToughness"
                        } else {
                            "lethalDamage"
                        },
                        &lethal_trigger_sources,
                        replacement_pipeline::reborrow_chooser(&mut provider),
                    )
                });
            self.leave_graveyard_observer_frame(previous_frame);
            moved?;
        }
        self.cancel_opposite_counters();
        let zero_loyalty = self
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|card| has_card_type(&card.definition, "Planeswalker"))
            .filter(|card| card.counters.get("loyalty").copied().unwrap_or(0) <= 0)
            .filter(|card| {
                !self
                    .shared_battlefield_static_modifiers()
                    .iter()
                    .any(|(source, modifier)| {
                        source.controller == card.controller
                            && value_kind(modifier) == Some("ignoreZeroLoyaltyStateAction")
                    })
            })
            .map(|card| card.instance_id.clone())
            .collect::<Vec<_>>();
        for instance_id in zero_loyalty {
            self.move_permanent_to_graveyard_with(
                &instance_id,
                "zeroLoyalty",
                replacement_pipeline::reborrow_chooser(&mut provider),
            )?;
        }
        // CR 704.5m: an Aura attached to an illegal object, or to nothing,
        // is put into its owner's graveyard.
        let illegal_auras = self.illegally_attached_auras();
        for instance_id in illegal_auras {
            self.move_permanent_to_graveyard_with(
                &instance_id,
                "illegalAuraAttachment",
                replacement_pipeline::reborrow_chooser(&mut provider),
            )?;
        }
        let unattached = self.unattach_from_illegal_hosts();
        self.put_superseded_roles_into_graveyard(replacement_pipeline::reborrow_chooser(
            &mut provider,
        ))?;
        let mut vanished_tokens = Vec::new();
        for player in &mut self.state.players {
            for (zone_name, zone) in [
                ("library", &mut player.library),
                ("hand", &mut player.hand),
                ("graveyard", &mut player.graveyard),
                ("exile", &mut player.exile),
                ("sideboard", &mut player.sideboard),
                ("commandZone", &mut player.command_zone),
            ] {
                let mut card_index = 0;
                while card_index < zone.len() {
                    if zone[card_index].definition.is_token {
                        let card = zone.remove(card_index);
                        vanished_tokens.push((
                            card.owner,
                            card.controller,
                            card.instance_id,
                            zone_name,
                        ));
                    } else {
                        card_index += 1;
                    }
                }
            }
        }
        for (owner, controller, instance_id, zone) in vanished_tokens {
            self.record_event(
                "tokenCeasedToExist",
                Some(owner),
                Some(instance_id),
                json!({ "lastKnownController": controller, "zone": zone }),
            );
        }
        self.check_command_zone_state_based_actions();
        self.check_life_totals_with_provider(provider)?;
        if self.state.outcome.is_none() {
            self.enqueue_state_triggers();
        }
        Ok(unattached && self.state.outcome.is_none())
    }

    /// CR 704.5q: of a permanent with both +1/+1 and -1/-1 counters, as many
    /// of each are removed as it has of the fewer.
    fn cancel_opposite_counters(&mut self) {
        const KINDS: [&str; 2] = ["+1/+1", "-1/-1"];
        let held = |card: &CardInstance, kind: &str| card.counters.get(kind).copied().unwrap_or(0);
        let mut cancelled = Vec::new();
        for player in &mut self.state.players {
            for card in &mut player.battlefield {
                let count = held(card, KINDS[0]).min(held(card, KINDS[1]));
                if count <= 0 {
                    continue;
                }
                for kind in KINDS {
                    let remaining = held(card, kind) - count;
                    if remaining == 0 {
                        card.counters.remove(kind);
                    } else {
                        card.counters.insert(kind.to_string(), remaining);
                    }
                }
                cancelled.push((card.clone(), count));
            }
        }
        for (card, count) in cancelled {
            for kind in KINDS {
                let remaining = held(&card, kind);
                self.record_event(
                    "counterRemoved",
                    Some(card.controller.clone()),
                    Some(card.instance_id.clone()),
                    json!({ "counter": kind, "count": count, "remaining": remaining,
                        "reason": "stateBasedAction" }),
                );
                self.enqueue_counter_removed_triggers(&card, "battlefield", kind, count, remaining);
            }
        }
    }
}
