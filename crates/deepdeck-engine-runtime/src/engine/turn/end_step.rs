//! End-step and end-of-combat processing: delayed sacrifices, returns,
//! exiles, Dash and warp returns, and synthetic destiny.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn process_synthetic_destiny(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let required = self.state.rule_modifiers.iter().any(|modifier| {
            matches!(value_kind(modifier), Some("syntheticDestinyReturn"))
                && modifier["notBeforeTurn"]
                    .as_u64()
                    .is_none_or(|turn| turn <= u64::from(self.state.turn_number))
        });
        self.with_replacement_checkpoint(required, |engine| {
            engine.process_synthetic_destiny_identity_inner(provider)
        })
    }

    fn process_synthetic_destiny_identity_inner(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let entries = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| value_kind(modifier) == Some("syntheticDestinyReturn"))
            .filter(|modifier| {
                modifier["notBeforeTurn"]
                    .as_u64()
                    .is_none_or(|turn| turn <= u64::from(self.state.turn_number))
            })
            .filter_map(|modifier| {
                Some((
                    modifier["playerId"].as_str()?.to_string(),
                    modifier["count"].as_u64()? as usize,
                    modifier["sourceCardInstanceId"].as_str()?.to_string(),
                ))
            })
            .collect::<Vec<_>>();
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("syntheticDestinyReturn")
                || !entries.iter().any(|(player_id, _, source_id)| {
                    modifier["playerId"].as_str() == Some(player_id.as_str())
                        && modifier["sourceCardInstanceId"].as_str() == Some(source_id.as_str())
                })
        });
        for (player_id, count, source_id) in entries {
            self.reveal_creatures_to_battlefield(&player_id, count, &source_id, provider)?;
        }
        Ok(())
    }

    pub(in crate::engine) fn process_end_step_sacrifices(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        // Payment discovery may reject a source context. Snapshot before the
        // scheduler is consumed, so unsupported is never treated as decline.
        let fallible_payment = self.state.rule_modifiers.iter().any(|modifier| {
            matches!(
                value_kind(modifier),
                Some("ashlingPayOrSacrificeAtEndStep" | "sacrificeAtEndStep")
            ) && modifier["notBeforeTurn"]
                .as_u64()
                .is_none_or(|turn| turn <= u64::from(self.state.turn_number))
        });
        self.with_replacement_checkpoint(fallible_payment, |engine| {
            engine.process_end_step_sacrifices_checked_inner(provider)
        })
    }

    fn process_end_step_sacrifices_checked_inner(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let turn_number = self.state.turn_number;
        let ashling_entries = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("ashlingPayOrSacrificeAtEndStep")
                    && modifier["notBeforeTurn"]
                        .as_u64()
                        .is_none_or(|turn| turn <= u64::from(turn_number))
            })
            .filter_map(|modifier| {
                Some((
                    modifier["cardInstanceId"].as_str()?.to_string(),
                    modifier["playerId"].as_str()?.to_string(),
                    modifier["manaCost"].as_str()?.to_string(),
                ))
            })
            .collect::<Vec<_>>();
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("ashlingPayOrSacrificeAtEndStep")
                || !ashling_entries.iter().any(|(instance_id, _, _)| {
                    modifier["cardInstanceId"].as_str() == Some(instance_id.as_str())
                })
        });
        for (instance_id, player_id, mana_cost) in ashling_entries {
            if self.permanent_position(&instance_id).is_none() {
                continue;
            }
            let player_index = self.player_index(&player_id)?;
            let payment = mana_discovery_session::ManaDiscoverySession::new(self)
                .payment_for_mana_costs(
                    player_index,
                    std::slice::from_ref(&mana_cost),
                    &CostReservations::new(),
                    None,
                )?;
            let mut options = vec![LegalAction {
                id: format!("ashlingSacrifice:{instance_id}"),
                kind: ActionKind::ChooseResolution,
                player_id: player_id.clone(),
                label: "Sacrifice the Elemental token".to_string(),
                card_instance_id: Some(instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::new(),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            }];
            if let Some(payment) = payment {
                options.push(LegalAction {
                    id: format!("ashlingPay:{instance_id}"),
                    kind: ActionKind::ChooseResolution,
                    player_id: player_id.clone(),
                    label: format!("Pay {mana_cost}"),
                    card_instance_id: Some(instance_id.clone()),
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::from([(
                        "manaPayment".to_string(),
                        mana_payment_decision(&payment),
                    )]),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                });
            }
            let choice = self.choose_action(
                provider,
                EngineDecisionRequest {
                    decided_by_player_id: None,
                    id: format!("ashlingEndStep:{instance_id}"),
                    kind: DecisionKind::ResolutionChoice,
                    player_id: player_id.clone(),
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
            if choice.id.starts_with("ashlingPay:") {
                let sources = self.apply_payment(player_index, &choice, Some(&mut *provider))?;
                for source in sources {
                    self.enqueue_permanent_tapped_triggers(&source);
                }
            } else {
                self.move_permanent_to_graveyard_with(
                    &instance_id,
                    "sacrificed",
                    Some(&mut *provider),
                )?;
            }
        }
        let instance_ids = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("sacrificeAtEndStep")
                    && modifier["notBeforeTurn"]
                        .as_u64()
                        .is_none_or(|turn| turn <= u64::from(turn_number))
            })
            .filter_map(|modifier| modifier["cardInstanceId"].as_str().map(ToOwned::to_owned))
            .collect::<Vec<_>>();
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("sacrificeAtEndStep")
                || !instance_ids
                    .iter()
                    .any(|instance_id| modifier["cardInstanceId"].as_str() == Some(instance_id))
        });
        for instance_id in instance_ids {
            self.move_permanent_to_graveyard_with(
                &instance_id,
                "sacrificed",
                Some(&mut *provider),
            )?;
        }
        Ok(())
    }

    pub(in crate::engine) fn process_end_step_dash_returns(&mut self) -> Result<(), EngineError> {
        let required = self.state.rule_modifiers.iter().any(|modifier| {
            matches!(
                value_kind(modifier),
                Some("returnToHandAtEndStep" | "returnGraveyardCardToHandAtEndStep")
            ) && modifier["notBeforeTurn"]
                .as_u64()
                .is_none_or(|turn| turn <= u64::from(self.state.turn_number))
        });
        self.with_replacement_checkpoint(required, |engine| {
            engine.process_end_step_dash_returns_identity_inner()
        })
    }

    fn process_end_step_dash_returns_identity_inner(&mut self) -> Result<(), EngineError> {
        let turn_number = self.state.turn_number;
        let instance_ids = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("returnToHandAtEndStep")
                    && modifier["notBeforeTurn"]
                        .as_u64()
                        .is_none_or(|turn| turn <= u64::from(turn_number))
            })
            .filter_map(|modifier| modifier["cardInstanceId"].as_str().map(ToOwned::to_owned))
            .collect::<Vec<_>>();
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("returnToHandAtEndStep")
                || !instance_ids
                    .iter()
                    .any(|instance_id| modifier["cardInstanceId"].as_str() == Some(instance_id))
        });
        for instance_id in instance_ids {
            self.return_permanent_to_hand(&instance_id)?;
        }
        let graveyard_ids = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("returnGraveyardCardToHandAtEndStep")
                    && modifier["notBeforeTurn"]
                        .as_u64()
                        .is_none_or(|turn| turn <= u64::from(turn_number))
            })
            .filter_map(|modifier| modifier["cardInstanceId"].as_str().map(ToOwned::to_owned))
            .collect::<Vec<_>>();
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("returnGraveyardCardToHandAtEndStep")
                || !graveyard_ids
                    .iter()
                    .any(|instance_id| modifier["cardInstanceId"].as_str() == Some(instance_id))
        });
        for instance_id in graveyard_ids {
            let found = self
                .prepare_card_movement_source(&instance_id, None)?
                .filter(|source| {
                    matches!(source.zone, card_zone_transition::ObjectZone::Graveyard(_))
                })
                .map(|source| self.take_prepared_movement_card(source))
                .transpose()?;
            if let Some(card) = found {
                let owner_index = self.player_index(&card.owner)?;
                self.put_owned_cards_in_owners_private_zones(
                    vec![card],
                    card_movement::PrivateZoneDestination::Hand,
                )?;
            }
        }
        Ok(())
    }

    pub(in crate::engine) fn process_end_step_warp(&mut self) -> Result<(), EngineError> {
        let required = self.state.rule_modifiers.iter().any(|modifier| {
            matches!(value_kind(modifier), Some("warpExileAtEndStep"))
                && modifier["notBeforeTurn"]
                    .as_u64()
                    .is_none_or(|turn| turn <= u64::from(self.state.turn_number))
        });
        self.with_replacement_checkpoint(required, |engine| {
            engine.process_end_step_warp_identity_inner()
        })
    }

    fn process_end_step_warp_identity_inner(&mut self) -> Result<(), EngineError> {
        let turn_number = self.state.turn_number;
        let instance_ids = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("warpExileAtEndStep")
                    && modifier["notBeforeTurn"]
                        .as_u64()
                        .is_none_or(|turn| turn <= u64::from(turn_number))
            })
            .filter_map(|modifier| modifier["cardInstanceId"].as_str().map(ToOwned::to_owned))
            .collect::<Vec<_>>();
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("warpExileAtEndStep")
                || !instance_ids
                    .iter()
                    .any(|instance_id| modifier["cardInstanceId"].as_str() == Some(instance_id))
        });
        for instance_id in instance_ids {
            let Some((player_index, card_index)) = self.permanent_position(&instance_id) else {
                continue;
            };
            let owner_id = self.state.players[player_index].battlefield[card_index]
                .owner
                .clone();
            self.exile_permanent(&instance_id)?;
            let permission = json!({
                "kind": "warpPermission",
                "action": "play",
                "cardInstanceId": instance_id,
                "normalCostsApply": true,
                "normalTimingApplies": true,
                "playerId": owner_id,
            });
            self.state.permissions.push(permission.clone());
            self.record_event(
                "warpPermissionGranted",
                Some(owner_id),
                Some(instance_id),
                permission,
            );
        }
        Ok(())
    }

    pub(in crate::engine) fn process_end_step_exiles(&mut self) -> Result<(), EngineError> {
        let required = self.state.rule_modifiers.iter().any(|modifier| {
            matches!(value_kind(modifier), Some("exileAtEndStep"))
                && modifier["notBeforeTurn"]
                    .as_u64()
                    .is_none_or(|turn| turn <= u64::from(self.state.turn_number))
        });
        self.with_replacement_checkpoint(required, |engine| {
            engine.process_end_step_exiles_identity_inner()
        })
    }

    fn process_end_step_exiles_identity_inner(&mut self) -> Result<(), EngineError> {
        let turn_number = self.state.turn_number;
        let instance_ids = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("exileAtEndStep")
                    && modifier["notBeforeTurn"]
                        .as_u64()
                        .is_none_or(|turn| turn <= u64::from(turn_number))
            })
            .filter_map(|modifier| modifier["cardInstanceId"].as_str().map(ToOwned::to_owned))
            .collect::<Vec<_>>();
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("exileAtEndStep")
                || !instance_ids
                    .iter()
                    .any(|instance_id| modifier["cardInstanceId"].as_str() == Some(instance_id))
        });
        for instance_id in instance_ids {
            self.exile_permanent(&instance_id)?;
        }
        Ok(())
    }

    pub(in crate::engine) fn process_end_step_returns(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let required = self.state.rule_modifiers.iter().any(|modifier| {
            matches!(
                value_kind(modifier),
                Some(
                    "returnFromExileAtEndStep"
                        | "returnGraveyardCardAtEndStep"
                        | "returnPermanentAtEndStep"
                )
            ) && modifier["notBeforeTurn"]
                .as_u64()
                .is_none_or(|turn| turn <= u64::from(self.state.turn_number))
        });
        self.with_replacement_checkpoint(required, |engine| {
            engine.process_end_step_returns_identity_inner(provider)
        })
    }

    fn process_end_step_returns_identity_inner(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let graveyard_entries = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| value_kind(modifier) == Some("returnGraveyardCardAtEndStep"))
            .filter(|modifier| {
                modifier["notBeforeTurn"]
                    .as_u64()
                    .is_none_or(|turn| turn <= u64::from(self.state.turn_number))
            })
            .filter_map(|modifier| {
                Some((
                    modifier["cardInstanceId"].as_str()?.to_string(),
                    modifier["controllerId"].as_str()?.to_string(),
                ))
            })
            .collect::<Vec<_>>();
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("returnGraveyardCardAtEndStep")
                || !graveyard_entries.iter().any(|(instance_id, _)| {
                    modifier["cardInstanceId"].as_str() == Some(instance_id.as_str())
                })
        });
        for (instance_id, controller_id) in graveyard_entries {
            if self
                .battlefield_entry_admission_for_id(&instance_id, "graveyard")
                .is_prohibited()
            {
                continue;
            }
            let Some((owner_index, card_index)) =
                self.state
                    .players
                    .iter()
                    .enumerate()
                    .find_map(|(player_index, player)| {
                        player
                            .graveyard
                            .iter()
                            .position(|card| card.instance_id == instance_id)
                            .map(|card_index| (player_index, card_index))
                    })
            else {
                continue;
            };
            let owner_id = self.state.players[owner_index].id.clone();
            let mut card =
                self.take_zone_card_for_movement(owner_index, "graveyard", card_index)?;
            card_zone_transition::reset_owned_movement_card(&mut card)?;
            card.controller = controller_id.clone();
            card.summoning_sick = true;
            let Some(mut card) = self.apply_enter_replacements_to_moving_card(card, provider)?
            else {
                // Its owner's graveyard replaced the entry.
                continue;
            };
            self.commit_movement_identity(
                &mut card,
                &card_zone_transition::ObjectZone::Battlefield,
                card_zone_transition::ObjectTransitionReason::Move,
            )?;
            let trigger_source = card.clone();
            let controller_index = self.player_index(&controller_id)?;
            self.state.players[controller_index]
                .battlefield
                .push(card.card);
            self.enqueue_cards_left_graveyard_triggers(
                &owner_id,
                std::slice::from_ref(&instance_id),
            );
            self.enqueue_enter_battlefield_triggers(&trigger_source);
        }
        let hand_returns = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| value_kind(modifier) == Some("returnPermanentAtEndStep"))
            .filter(|modifier| {
                modifier["notBeforeTurn"]
                    .as_u64()
                    .is_none_or(|turn| turn <= u64::from(self.state.turn_number))
            })
            .filter_map(|modifier| modifier["cardInstanceId"].as_str().map(ToOwned::to_owned))
            .collect::<Vec<_>>();
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("returnPermanentAtEndStep")
                || !hand_returns.iter().any(|instance_id| {
                    modifier["cardInstanceId"].as_str() == Some(instance_id.as_str())
                })
        });
        for instance_id in hand_returns {
            self.return_permanent_to_hand(&instance_id)?;
        }
        let entries = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| value_kind(modifier) == Some("returnFromExileAtEndStep"))
            .filter(|modifier| {
                modifier["notBeforeTurn"]
                    .as_u64()
                    .is_none_or(|turn| turn <= u64::from(self.state.turn_number))
            })
            .filter_map(|modifier| {
                Some((
                    modifier["cardInstanceId"].as_str()?.to_string(),
                    modifier["ownerId"].as_str()?.to_string(),
                    modifier["creatureCounter"].as_str().map(ToOwned::to_owned),
                    modifier["planeswalkerCounter"]
                        .as_str()
                        .map(ToOwned::to_owned),
                    modifier["rewardSourceId"].as_str().map(ToOwned::to_owned),
                    modifier["rewardControllerId"]
                        .as_str()
                        .map(ToOwned::to_owned),
                    modifier["rewardSourceCounter"]
                        .as_str()
                        .filter(|counter| !counter.is_empty())
                        .map(ToOwned::to_owned),
                    modifier["returnTapped"].as_bool().unwrap_or(false),
                ))
            })
            .collect::<Vec<_>>();
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("returnFromExileAtEndStep")
                || !entries.iter().any(|(instance_id, _, _, _, _, _, _, _)| {
                    modifier["cardInstanceId"].as_str() == Some(instance_id)
                })
        });
        for (
            instance_id,
            owner_id,
            creature_counter,
            planeswalker_counter,
            reward_source_id,
            reward_controller_id,
            reward_source_counter,
            return_tapped,
        ) in entries
        {
            let owner_index = self.player_index(&owner_id)?;
            let Some(card_index) = self.state.players[owner_index]
                .exile
                .iter()
                .position(|card| card.instance_id == instance_id)
            else {
                continue;
            };
            let mut card = self.take_zone_card_for_movement(owner_index, "exile", card_index)?;
            card.controller = owner_id.clone();
            card.tapped = return_tapped;
            card.summoning_sick = true;
            for counter in [creature_counter, planeswalker_counter]
                .into_iter()
                .flatten()
            {
                *card.counters.entry(counter).or_default() += 1;
            }
            let Some(mut card) = self.apply_enter_replacements_to_moving_card(card, provider)?
            else {
                // Its owner's graveyard replaced the return from exile.
                continue;
            };
            self.commit_movement_identity(
                &mut card,
                &card_zone_transition::ObjectZone::Battlefield,
                card_zone_transition::ObjectTransitionReason::Move,
            )?;
            let trigger_source = card.clone();
            self.state.players[owner_index].battlefield.push(card.card);
            self.record_event(
                "cardReturnedFromExile",
                Some(owner_id.clone()),
                Some(instance_id),
                json!({ "timing": "endStep" }),
            );
            if reward_controller_id.as_deref() == Some(owner_id.as_str())
                && let (Some(source_id), Some(counter)) = (
                    reward_source_id.as_deref(),
                    reward_source_counter.as_deref(),
                )
            {
                self.place_counters(
                    source_id,
                    counter,
                    1,
                    QuantityOrigin::Effect,
                    None,
                    provider,
                )?;
            }
            self.enqueue_enter_battlefield_triggers(&trigger_source);
        }
        Ok(())
    }

    pub(in crate::engine) fn process_end_combat_exiles(
        &mut self,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        let sacrifice_ids = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| value_kind(modifier) == Some("sacrificeAtEndCombat"))
            .filter_map(|modifier| modifier["cardInstanceId"].as_str().map(ToOwned::to_owned))
            .collect::<Vec<_>>();
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("sacrificeAtEndCombat")
                || !sacrifice_ids.iter().any(|instance_id| {
                    modifier["cardInstanceId"].as_str() == Some(instance_id.as_str())
                })
        });
        for instance_id in sacrifice_ids {
            self.move_permanent_to_graveyard_with(
                &instance_id,
                "sacrificed",
                replacement_pipeline::reborrow_chooser(&mut provider),
            )?;
        }
        let destroy_ids = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| value_kind(modifier) == Some("destroyAtEndCombat"))
            .filter_map(|modifier| modifier["cardInstanceId"].as_str().map(ToOwned::to_owned))
            .collect::<Vec<_>>();
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("destroyAtEndCombat")
                || !destroy_ids.iter().any(|instance_id| {
                    modifier["cardInstanceId"].as_str() == Some(instance_id.as_str())
                })
        });
        for instance_id in destroy_ids {
            self.move_permanent_to_graveyard_with(
                &instance_id,
                "destroyed",
                replacement_pipeline::reborrow_chooser(&mut provider),
            )?;
        }
        let instance_ids = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| value_kind(modifier) == Some("exileAtEndCombat"))
            .filter_map(|modifier| modifier["cardInstanceId"].as_str().map(ToOwned::to_owned))
            .collect::<Vec<_>>();
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("exileAtEndCombat")
                || !instance_ids
                    .iter()
                    .any(|instance_id| modifier["cardInstanceId"].as_str() == Some(instance_id))
        });
        for instance_id in instance_ids {
            self.exile_permanent(&instance_id)?;
        }
        Ok(())
    }
}
