//! Players: turn order, elimination, life totals, draws and milling.

use super::*;

impl GameEngine {
    pub(super) fn player_index(&self, player_id: &str) -> Result<usize, EngineError> {
        self.state.player_index(player_id)
    }

    pub(super) fn live_player_count(&self) -> usize {
        self.state.live_player_count()
    }

    pub(super) fn next_live_player_index(&self, player_index: usize) -> usize {
        self.state.next_live_player_index(player_index)
    }

    pub(super) fn first_live_player_from(&self, player_index: usize) -> usize {
        if !self.state.players[player_index].has_lost {
            player_index
        } else {
            self.next_live_player_index(player_index)
        }
    }

    pub(super) fn next_turn_number_for_player(&self, player_id: &str) -> Option<u32> {
        let target_index = self
            .state
            .players
            .iter()
            .position(|player| player.id == player_id && !player.has_lost)?;
        let mut candidate_index = self.state.active_player;
        let mut turn_number = self.state.turn_number;
        for _ in 0..self.state.players.len() {
            candidate_index = self.next_live_player_index(candidate_index);
            turn_number += 1;
            if candidate_index == target_index {
                return Some(turn_number);
            }
        }
        None
    }

    pub(super) fn record_event(
        &mut self,
        kind: &str,
        player_id: Option<String>,
        card_instance_id: Option<String>,
        detail: Value,
    ) {
        let event = GameEvent {
            sequence: self.state.events.len() + 1,
            turn_number: self.state.turn_number,
            step: self.state.step.clone(),
            kind: kind.to_string(),
            player_id,
            card_instance_id,
            detail,
        };
        self.state.events.push(event.into());
    }

    pub(super) fn eliminate_players(&mut self, reason: GameEndReason, losers: Vec<String>) {
        if self.state.outcome.is_some() {
            return;
        }
        let live_before = self.live_player_count();
        let mut newly_eliminated = losers
            .into_iter()
            .filter(|player_id| {
                self.state
                    .players
                    .iter()
                    .any(|player| player.id == *player_id && !player.has_lost)
            })
            .filter(|player_id| {
                !self.player_has_battlefield_static_modifier(player_id, "cantLoseGame")
            })
            .collect::<Vec<_>>();
        newly_eliminated.sort();
        newly_eliminated.dedup();
        if newly_eliminated.is_empty() {
            return;
        }

        let contract_copies = newly_eliminated
            .iter()
            .flat_map(|player_id| {
                let beneficiaries = self
                    .state
                    .rule_modifiers
                    .iter()
                    .filter(|modifier| {
                        value_kind(modifier) == Some("missHighwaterContract")
                            && modifier["playerId"].as_str() == Some(player_id.as_str())
                    })
                    .filter_map(|modifier| modifier["beneficiaryId"].as_str())
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>();
                let permanents = self
                    .state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|card| {
                        card.controller == *player_id
                            && (has_card_type(&card.definition, "Artifact")
                                || has_card_type(&card.definition, "Creature"))
                    })
                    .map(|card| card.definition.clone())
                    .collect::<Vec<_>>();
                beneficiaries
                    .into_iter()
                    .flat_map(move |beneficiary_id| {
                        permanents
                            .clone()
                            .into_iter()
                            .map(move |definition| (beneficiary_id.clone(), definition))
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();

        for player_id in &newly_eliminated {
            let player_index = self
                .state
                .players
                .iter()
                .position(|player| player.id == *player_id)
                .expect("eliminated player was found above");
            self.state.players[player_index].has_lost = true;
            self.record_event(
                "playerLost",
                Some(player_id.clone()),
                None,
                json!({ "reason": reason }),
            );
        }

        let mut entered_contract_tokens = Vec::new();
        for (beneficiary_id, mut definition) in contract_copies {
            let Ok(beneficiary_index) = self.player_index(&beneficiary_id) else {
                continue;
            };
            self.copy_sequence += 1;
            definition.is_token = true;
            definition.is_game_piece = true;
            let mut token = CardInstance {
                instance_id: format!(
                    "{}:highwater-contract:{}",
                    beneficiary_id, self.copy_sequence
                ),
                printed_definition: None,
                definition,
                owner: beneficiary_id.clone(),
                controller: beneficiary_id,
                tapped: false,
                summoning_sick: true,
                damage_marked: 0,
                power_modifier: 0,
                toughness_modifier: 0,
                counters: BTreeMap::new(),
                flags: BTreeMap::new(),
                battle_protector: None,
                attached_to: None,
            };
            self.prepare_battlefield_entry_identity(&mut token);
            entered_contract_tokens.push(token.clone());
            self.state.players[beneficiary_index]
                .battlefield
                .push(token);
        }
        for token in entered_contract_tokens {
            self.enqueue_enter_battlefield_triggers(&token);
        }

        let live_after = self.live_player_count();
        if live_after > 1 {
            // CR 800.4a: a player who leaves a game that goes on takes the
            // objects they own and control with them, and the remaining
            // players observe each loss. A loss that ends the game (CR 104.2a,
            // 104.4a) removes nothing: the final board stays as it was, so
            // every reader (spectators, replays) sees how the game ended.
            self.remove_objects_of_players_who_left();
            for player_id in &newly_eliminated {
                self.publish_player_outcome_event("playerLostGame", player_id, None, |_| true);
            }
            return;
        }

        let simultaneous = live_after == 0 && newly_eliminated.len() == live_before;
        let winner = self
            .state
            .players
            .iter()
            .find(|player| !player.has_lost)
            .map(|player| player.id.clone())
            .filter(|player_id| self.player_can_win(player_id));
        let mut all_losers = self
            .state
            .players
            .iter()
            .filter(|player| player.has_lost)
            .map(|player| player.id.clone())
            .collect::<Vec<_>>();
        all_losers.sort();
        self.state.status = GameStatus::Completed;
        self.state.outcome = Some(GameOutcome {
            winner,
            losers: all_losers,
            reason: if simultaneous {
                GameEndReason::Simultaneous
            } else {
                reason
            },
            turn_number: self.state.turn_number,
        });
    }

    /// CR 800.4a: every object a player who left the game owns or controls
    /// leaves with them, with their stack objects, permissions and rules.
    fn remove_objects_of_players_who_left(&mut self) {
        let eliminated_ids = self
            .state
            .players
            .iter()
            .filter(|player| player.has_lost)
            .map(|player| player.id.clone())
            .collect::<BTreeSet<_>>();
        for player in &mut self.state.players {
            for zone in [
                &mut player.library,
                &mut player.hand,
                &mut player.battlefield,
                &mut player.graveyard,
                &mut player.exile,
                &mut player.sideboard,
                &mut player.command_zone,
            ] {
                zone.retain(|card| {
                    !eliminated_ids.contains(&card.owner)
                        && !eliminated_ids.contains(&card.controller)
                });
            }
        }
        let mut departed_stack_objects = Vec::new();
        self.retain_stack_objects_with_lki(|object| {
            let departs = eliminated_ids.contains(&object.controller)
                || eliminated_ids.contains(&object.card.owner);
            if departs {
                departed_stack_objects.push((
                    object.id.clone(),
                    object.controller.clone(),
                    object.card.instance_id.clone(),
                ));
            }
            !departs
        });
        for (stack_id, controller, card_instance_id) in departed_stack_objects {
            self.record_event(
                "stackObjectCeasedOnPlayerExit",
                Some(controller),
                Some(card_instance_id),
                json!({ "stackId": stack_id }),
            );
        }
        self.state.permissions.retain(|permission| {
            !eliminated_ids
                .iter()
                .any(|player_id| value_contains_string(permission, player_id))
        });
        self.state.rule_modifiers.retain(|modifier| {
            !eliminated_ids
                .iter()
                .any(|player_id| value_contains_string(modifier, player_id))
        });

        if let Some(priority_player) = self.state.priority_player
            && self.state.players[priority_player].has_lost
        {
            self.state.priority_player = Some(self.next_live_player_index(priority_player));
        }
    }

    /// Eliminate a player because an authoritative session resource was
    /// exhausted, such as its decision clock, or because the player
    /// conceded (CR 104.3a).
    pub fn forfeit_player(&mut self, player_id: &str, reason: GameEndReason) {
        self.eliminate_players(reason, vec![player_id.to_string()]);
    }

    pub(super) fn check_life_totals(&mut self) {
        // A game-loss replacement that needs a decision waits for the next
        // state-based check, which can ask (CR 704.3).
        if let Err(error) = self.check_life_totals_with_provider(None) {
            self.defer_quantity_failure(error);
        }
    }

    /// CR 704.5a-c, 704.6c: the state-based losses, each first offered to
    /// the game-loss replacements (CR 104.3, 614.1a).
    pub(super) fn check_life_totals_with_provider(
        &mut self,
        provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        let life_losers = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost && player.life <= 0)
            // CR 704.5a: a static rule may waive this loss condition only.
            .filter(|player| {
                !self.player_has_battlefield_static_modifier(&player.id, "noLifeTotalLoss")
            })
            .map(|player| player.id.clone())
            .collect::<BTreeSet<_>>();
        let draw_losers = std::mem::take(&mut self.pending_empty_draws);
        let commander_losers = self
            .state
            .players
            .iter()
            .filter(|player| {
                !player.has_lost
                    && player
                        .commander_damage
                        .iter()
                        .any(|damage| damage.amount >= COMMANDER_DAMAGE_LIMIT)
            })
            .map(|player| player.id.clone())
            .collect::<BTreeSet<_>>();
        let poison_losers = self
            .state
            .players
            .iter()
            .filter(|player| {
                !player.has_lost && player.counters.get("poison").copied().unwrap_or(0) >= 10
            })
            .map(|player| player.id.clone())
            .collect::<BTreeSet<_>>();
        let losers = life_losers
            .union(&draw_losers)
            .cloned()
            .chain(commander_losers.iter().cloned())
            .chain(poison_losers.iter().cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        if !losers.is_empty() {
            let populated_loss_kinds = [
                !life_losers.is_empty(),
                !draw_losers.is_empty(),
                !commander_losers.is_empty(),
                !poison_losers.is_empty(),
            ]
            .into_iter()
            .filter(|populated| *populated)
            .count();
            let reason = if populated_loss_kinds > 1 {
                GameEndReason::Simultaneous
            } else if !life_losers.is_empty() {
                GameEndReason::LifeTotal
            } else if !draw_losers.is_empty() {
                GameEndReason::DrawFromEmptyLibrary
            } else if !commander_losers.is_empty() {
                GameEndReason::CommanderDamage
            } else {
                GameEndReason::Poison
            };
            let losers = if provider.is_none() && self.game_loss_may_be_replaced(&losers) {
                // Nobody can be asked here. Whatever the replacement needs
                // decided is left whole to the next state-based check.
                let checkpoint = self.clone();
                match self.replace_game_losses(losers, None) {
                    Ok(losers) => losers,
                    Err(_) => {
                        *self = checkpoint;
                        self.pending_empty_draws = draw_losers;
                        return Ok(());
                    }
                }
            } else {
                self.replace_game_losses(losers, provider)?
            };
            if !losers.is_empty() {
                self.eliminate_players(reason, losers);
            }
        }
        Ok(())
    }

    pub(super) fn record_commander_combat_damage(
        &mut self,
        commander_id: &str,
        defending_player_id: &str,
        amount: i32,
    ) -> Result<(), EngineError> {
        if amount <= 0 {
            return Ok(());
        }
        let Some(commander) = self
            .state
            .commanders
            .iter()
            .find(|commander| commander.card_instance_id == commander_id)
            .cloned()
        else {
            return Ok(());
        };
        let controller_id = self
            .permanent_position(commander_id)
            .map(|(player_index, card_index)| {
                self.state.players[player_index].battlefield[card_index]
                    .controller
                    .clone()
            })
            .unwrap_or_else(|| commander.owner_id.clone());
        let player_index = self.player_index(defending_player_id)?;
        let damage = &mut self.state.players[player_index].commander_damage;
        if let Some(existing) = damage
            .iter_mut()
            .find(|entry| entry.commander_id == commander_id)
        {
            existing.amount = existing.amount.saturating_add(amount);
            existing.controller_id = controller_id.clone();
        } else {
            damage.push(CommanderDamage {
                commander_id: commander.card_instance_id.clone(),
                commander_name: commander.name.clone(),
                owner_id: commander.owner_id.clone(),
                controller_id: controller_id.clone(),
                amount,
            });
        }
        self.record_event(
            "commanderDamageDealt",
            Some(defending_player_id.to_string()),
            Some(commander.card_instance_id),
            json!({
                "amount": amount,
                "commanderOwnerId": commander.owner_id,
                "controllerId": controller_id
            }),
        );
        Ok(())
    }

    pub fn lose_life(
        &mut self,
        player_id: &str,
        amount: i32,
        source: &str,
    ) -> Result<(), EngineError> {
        self.with_quantity_transaction(|engine| {
            engine.lose_life_quantity_inner(player_id, amount, source)
        })
    }

    fn lose_life_quantity_inner(
        &mut self,
        player_id: &str,
        amount: i32,
        source: &str,
    ) -> Result<(), EngineError> {
        self.execute_life_loss_batch(
            vec![player_id.to_string()],
            amount,
            source,
            None,
            life::LifeLossEventStyle::Legacy,
        )?;
        // Preserve the public immediate-loss API boundary. An effect program
        // instead checks state-based actions after its complete sequence.
        self.check_life_totals();
        Ok(())
    }

    pub(super) fn gain_life(
        &mut self,
        player_id: &str,
        amount: i32,
        provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        let mut provider = quantity_replacement::OptionalQuantityProvider(provider);
        if let Some(plan) = self.prepare_life_gain(player_id, amount, &mut provider)? {
            self.commit_prepared_life_gain(&plan)?;
            self.publish_prepared_life_gain(&plan);
        }
        Ok(())
    }

    fn adjusted_draw_count(&self, player_id: &str, count: usize) -> usize {
        let additional_count = if count == 0 {
            0
        } else {
            self.shared_battlefield_static_modifiers()
                .iter()
                .filter(|(source, modifier)| {
                    source.controller == player_id
                        && value_kind(modifier) == Some("increaseDrawReplacementCount")
                })
                .filter_map(|(_, modifier)| integer_value(&modifier["amount"]))
                .filter_map(|amount| usize::try_from(amount).ok())
                .sum::<usize>()
        };
        // CR 614.5 and 616.1: each `draw N cards instead` replacement turns
        // every draw it can still apply to into N draws, and the next one
        // applies to the draws the previous one produced, so the counts
        // multiply. A replacement excepting the first draw of the draw step
        // leaves that one draw single. Replacements without the exception
        // apply first, so the exempt draw is the first of their results.
        let first_draw_of_draw_step = self.state.step == GameStep::Draw
            && !self.state.events.iter().any(|event| {
                event.turn_number == self.state.turn_number
                    && event.step == GameStep::Draw
                    && event.kind == "cardDrawn"
                    && event.player_id.as_deref() == Some(player_id)
            });
        let mut per_draw: Vec<(bool, usize)> = self
            .shared_battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                source.controller == player_id
                    && value_kind(modifier) == Some("increaseEachDrawCount")
            })
            .filter_map(|(_, modifier)| {
                let excepts_first = modifier["exceptFirstInDrawStep"].as_bool() == Some(true);
                integer_value(&modifier["amount"])
                    .and_then(|amount| usize::try_from(amount).ok())
                    .map(|amount| (excepts_first, amount))
            })
            .collect();
        per_draw.sort_by_key(|(excepts_first, _)| *excepts_first);
        per_draw.into_iter().fold(
            count.saturating_add(additional_count),
            |total, (excepts_first, amount)| {
                let eligible = if excepts_first && first_draw_of_draw_step {
                    total.saturating_sub(1)
                } else {
                    total
                };
                total.saturating_add(amount.saturating_mul(eligible))
            },
        )
    }

    pub(in crate::engine) fn card_draw_is_prevented(&self, player_id: &str) -> bool {
        self.shared_battlefield_static_modifiers()
            .iter()
            .any(|(_, modifier)| value_kind(modifier) == Some("preventPlayersDrawCards"))
            || self.static_draw_limit_reached(player_id)
            || self.player_draw_prohibited(player_id)
    }

    fn draw_one_card_without_state_check(&mut self, player_id: &str) -> Result<(), EngineError> {
        self.check_quantity_failure()?;
        if self.card_draw_is_prevented(player_id) {
            self.record_event(
                "cardDrawPrevented",
                Some(player_id.to_string()),
                None,
                json!({}),
            );
            return Ok(());
        }
        let player_index = self.player_index(player_id)?;
        let Some(card_index) = self.state.players[player_index]
            .library
            .len()
            .checked_sub(1)
        else {
            self.record_event(
                "drawFailedEmptyLibrary",
                Some(player_id.to_string()),
                None,
                json!({}),
            );
            self.pending_empty_draws.insert(player_id.to_string());
            return Ok(());
        };
        let mut card = self.take_zone_card_for_movement(player_index, "library", card_index)?;
        let card_id = card.instance_id.clone();
        let knowing_viewers = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("knownLibraryCards")
                    && modifier["playerId"].as_str() == Some(player_id)
                    && modifier["cardInstanceIds"].as_array().is_some_and(|known| {
                        known
                            .iter()
                            .any(|value| value.as_str() == Some(card_id.as_str()))
                    })
            })
            .filter_map(|modifier| modifier["viewerId"].as_str().map(ToOwned::to_owned))
            .collect::<Vec<_>>();
        self.forget_known_library_card(player_id, &card_id);
        self.commit_movement_identity(
            &mut card,
            &card_zone_transition::ObjectZone::Hand(player_id.to_string()),
            card_zone_transition::ObjectTransitionReason::Move,
        )?;
        self.state.players[player_index].hand.push(card.card);
        for viewer_id in knowing_viewers {
            self.remember_known_hand_card(player_id, &viewer_id, &card_id);
        }
        self.record_event(
            "cardDrawn",
            Some(player_id.to_string()),
            Some(card_id),
            json!({}),
        );
        self.enqueue_card_drawn_triggers(player_id);
        self.enqueue_miracle_trigger(player_id);
        self.check_quantity_failure()
    }

    pub(super) fn draw_cards_without_state_check(
        &mut self,
        player_id: &str,
        count: usize,
    ) -> Result<(), EngineError> {
        let count = self.adjusted_draw_count(player_id, count);
        let player_index = self.player_index(player_id)?;
        for _ in 0..count {
            if self.state.outcome.is_some() || self.state.players[player_index].has_lost {
                break;
            }
            self.reject_unchosen_draw_replacement(player_id)?;
            self.draw_one_card_without_state_check(player_id)?;
        }
        Ok(())
    }

    pub(super) fn draw_cards_with_replacements(
        &mut self,
        player_id: &str,
        count: usize,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let count = self.adjusted_draw_count(player_id, count);
        let player_index = self.player_index(player_id)?;
        for draw_index in 0..count {
            if self.state.outcome.is_some() || self.state.players[player_index].has_lost {
                break;
            }
            let library_count = self.state.players[player_index].library.len();
            let dredge_cards = self.state.players[player_index]
                .graveyard
                .iter()
                .filter_map(|card| {
                    card.definition.printed_rules().iter().find_map(|rule| {
                        (value_kind(rule) == Some("keywordAbility")
                            && dredge_ability_supported(&rule["ability"]))
                        .then(|| {
                            integer_value(&rule["ability"]["count"])
                                .and_then(|amount| usize::try_from(amount).ok())
                                .filter(|amount| *amount <= library_count)
                                .map(|amount| (card.clone(), amount))
                        })
                        .flatten()
                    })
                })
                .collect::<Vec<_>>();
            if self.replace_draw_with_program(player_id, !dredge_cards.is_empty(), provider)? {
                continue;
            }
            if dredge_cards.is_empty() {
                self.impose_next_draw(provider, player_id)?;
                self.draw_one_card_without_state_check(player_id)?;
                continue;
            }

            let mut options = vec![LegalAction {
                id: format!("drawNormally:{}:{}", self.state.turn_number, draw_index),
                kind: ActionKind::ChooseResolution,
                player_id: player_id.to_string(),
                label: "Draw a card".to_string(),
                card_instance_id: None,
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([("dredgeSource".to_string(), Value::Null)]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            }];
            options.extend(dredge_cards.iter().map(|(card, amount)| LegalAction {
                id: format!("dredge:{}:{}", card.instance_id, draw_index),
                kind: ActionKind::ChooseResolution,
                player_id: player_id.to_string(),
                label: format!("Dredge {} ({amount})", card.definition.name),
                card_instance_id: Some(card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(
                    "dredgeSource".to_string(),
                    Value::String(card.instance_id.clone()),
                )]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            }));
            let choice = self.choose_action(
                provider,
                EngineDecisionRequest {
                    decided_by_player_id: None,
                    id: format!(
                        "replaceDraw:{}:{}:{}",
                        self.state.turn_number,
                        player_id,
                        self.state.events.len()
                    ),
                    kind: DecisionKind::ReplacementChoice,
                    player_id: player_id.to_string(),
                    source_card: None,
                    source_card_instance_id: None,
                    choice: None,
                    options,
                },
            )?;
            let Some(source_id) = choice
                .decisions
                .get("dredgeSource")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
            else {
                self.impose_next_draw(provider, player_id)?;
                self.draw_one_card_without_state_check(player_id)?;
                continue;
            };
            let Some((_, amount)) = dredge_cards
                .iter()
                .find(|(card, _)| card.instance_id == source_id)
            else {
                return Err(EngineError::new(
                    "dredge replacement selected an invalid card",
                ));
            };
            let milled_ids =
                self.mill_cards_with(player_id, *amount, Some(player_id), Some(&mut *provider))?;
            let source_position = self.state.players[player_index]
                .graveyard
                .iter()
                .position(|card| card.instance_id == source_id)
                .ok_or_else(|| EngineError::new("dredge source left its graveyard unexpectedly"))?;
            let card =
                self.take_zone_card_for_movement(player_index, "graveyard", source_position)?;
            self.put_owned_cards_in_owners_private_zones(
                vec![card],
                card_movement::PrivateZoneDestination::Hand,
            )?;
            self.record_event(
                "drawReplacedWithDredge",
                Some(player_id.to_string()),
                Some(source_id),
                json!({ "milledCardIds": milled_ids, "count": amount }),
            );
        }
        Ok(())
    }

    fn enqueue_card_drawn_triggers(&mut self, drawing_player_id: &str) {
        let mut triggers = Vec::new();
        for player in self.state.players.iter().filter(|player| !player.has_lost) {
            for source in &player.battlefield {
                for rule in self.effective_rules(&source).iter() {
                    if triggered_rule_supported(rule)
                        && self.card_drawn_rule_observed(rule, source, drawing_player_id)
                    {
                        triggers.push((source.clone(), rule.clone()));
                    }
                }
            }
        }
        triggers.extend(self.graveyard_card_drawn_triggers(drawing_player_id));
        for (source, rule) in triggers {
            self.put_triggered_ability_on_stack_with_decisions(
                &source,
                rule,
                BTreeMap::from([(
                    "triggeringPlayerId".to_string(),
                    Value::String(drawing_player_id.to_string()),
                )]),
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    pub fn draw_cards(&mut self, player_id: &str, count: usize) -> Result<(), EngineError> {
        self.with_quantity_transaction(|engine| engine.draw_cards_quantity_inner(player_id, count))
    }

    fn draw_cards_quantity_inner(
        &mut self,
        player_id: &str,
        count: usize,
    ) -> Result<(), EngineError> {
        self.draw_cards_without_state_check(player_id, count)?;
        self.check_life_totals();
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn put_card_into_graveyard(
        &mut self,
        player_index: usize,
        card: CardInstance,
    ) -> bool {
        let destination = self
            .prepare_graveyard_destination(player_index, &card)
            .expect("test-only raw placement requires an unambiguous replacement");
        self.commit_graveyard_destination(player_index, card, destination)
            .expect("test-only raw placement requires an unambiguous replacement")
    }

    #[cfg(test)]
    pub(super) fn mill_cards(
        &mut self,
        player_id: &str,
        count: usize,
        source_controller: Option<&str>,
    ) -> Result<Vec<String>, EngineError> {
        self.mill_cards_with(player_id, count, source_controller, None)
    }

    /// `mill_cards` with the chooser of each milled card's CR 616.1 order
    /// between graveyard-destination replacements with different outcomes.
    pub(super) fn mill_cards_with(
        &mut self,
        player_id: &str,
        count: usize,
        source_controller: Option<&str>,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<Vec<String>, EngineError> {
        let player_index = self.player_index(player_id)?;
        let count = count.saturating_mul(self.mill_factor(player_id).max(1) as usize);
        let count = self.replaced_mill_count(
            player_id,
            count,
            provider
                .as_mut()
                .map(|provider| &mut **provider as &mut dyn DecisionProvider),
        )?;
        let mut milled = Vec::new();
        let mut milled_cards = Vec::new();
        for _ in 0..count {
            let Some(card_index) = self.state.players[player_index]
                .library
                .len()
                .checked_sub(1)
            else {
                break;
            };
            let (card, graveyard_destination) = self.take_zone_card_for_graveyard_with(
                player_index,
                "library",
                card_index,
                provider
                    .as_mut()
                    .map(|provider| &mut **provider as &mut dyn DecisionProvider),
            )?;
            let card_id = card.instance_id.clone();
            if self.put_owned_card_into_prepared_graveyard(
                player_index,
                card,
                graveyard_destination,
            )? {
                let committed = self.state.players[player_index]
                    .graveyard
                    .last()
                    .filter(|card| card.instance_id == card_id)
                    .ok_or_else(|| {
                        EngineError::new("milled card destination commitment disappeared")
                    })?;
                milled_cards.push(committed.clone());
            }
            milled.push(card_id.clone());
            self.record_event(
                "cardMilled",
                Some(player_id.to_string()),
                Some(card_id),
                json!({ "sourceControllerId": source_controller }),
            );
        }
        self.enqueue_cards_entered_graveyard_triggers_from(player_id, &milled_cards, "library");
        self.publish_cards_milled(player_id, &milled_cards);
        Ok(milled)
    }
}
