//! The combat phase driver and combat damage assignment and resolution.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn run_combat(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        if self.skip_combat_phase_if_scheduled() {
            return Ok(());
        }
        self.run_combat_from(provider, None)
    }

    /// Runs one combat phase. A configured position may resume it inside a
    /// step, with its attackers (and blockers) already declared in state.
    pub(in crate::engine) fn run_combat_from(
        &mut self,
        provider: &mut dyn DecisionProvider,
        resume: Option<game_position::TurnEntry>,
    ) -> Result<(), EngineError> {
        let resume_step = resume
            .as_ref()
            .map(|entry| (entry.step.clone(), entry.begin_step));
        // (begin combat, its priority window, attackers already declared,
        // their priority window still due, blockers already declared)
        let (
            begins_combat,
            runs_beginning,
            attackers_declared,
            attackers_window,
            blockers_declared,
        ) = match resume_step {
            None => (true, true, false, false, false),
            Some((GameStep::BeginningOfCombat, begin)) => (begin, true, false, false, false),
            Some((GameStep::DeclareAttackers, true)) => (false, false, false, false, false),
            Some((GameStep::DeclareAttackers, false)) => (false, false, true, true, false),
            Some((GameStep::DeclareBlockers, begin)) => (false, false, true, false, !begin),
            Some(_) => {
                return Err(EngineError::new(
                    "combat can resume only in beginning of combat, declare attackers or declare blockers",
                ));
            }
        };
        if begins_combat {
            self.clear_combat_state();
            self.transition_to_step(GameStep::BeginningOfCombat);
            self.record_event(
                "combatPhaseStarted",
                Some(self.state.players[self.state.active_player].id.clone()),
                None,
                json!({}),
            );
            self.enqueue_step_triggers("beginCombat");
        }
        if runs_beginning {
            self.run_priority_window(provider)?;
            if self.state.outcome.is_some() || self.force_end_turn {
                return Ok(());
            }
        }
        let mut attacks = BTreeMap::<String, AttackAssignment>::new();
        if attackers_declared {
            if self.state.combat.attackers.is_empty() {
                return self.end_combat_without_attackers(provider);
            }
            if attackers_window {
                self.run_priority_window(provider)?;
                if self.state.outcome.is_some() || self.force_end_turn {
                    self.clear_combat_state();
                    return Ok(());
                }
            }
        } else {
            self.transition_to_step(GameStep::DeclareAttackers);
            let mut selected = BTreeSet::new();
            let mut tapped_attackers = Vec::new();
            let active_player_id = self.state.players[self.state.active_player].id.clone();
            let allow_revisions = provider.allows_combat_declaration_revisions(
                self.state.deciding_player_id(&active_player_id),
            );
            let declaration_start_state = allow_revisions.then(|| self.state.clone());
            let mut declared_actions = Vec::<LegalAction>::new();
            loop {
                if provider.is_cancelled() {
                    return Err(EngineError::new("game session cancelled"));
                }
                let options =
                    self.legal_attacker_actions_with_revisions(&selected, allow_revisions)?;
                if selected.is_empty()
                    && options.len() == 1
                    && options[0].kind == ActionKind::FinishAttackers
                {
                    break;
                }
                let action = self.choose_action(
                    provider,
                    EngineDecisionRequest {
                        decided_by_player_id: None,
                        id: format!("attackers:{}", self.state.turn_number),
                        kind: DecisionKind::Attackers,
                        player_id: self.state.players[self.state.active_player].id.clone(),
                        source_card: None,
                        source_card_instance_id: None,
                        choice: None,
                        options,
                    },
                )?;
                if action.kind == ActionKind::FinishAttackers {
                    break;
                }
                if action.kind == ActionKind::CancelAttacker {
                    let attacker_id = action.attacker_id.as_deref().ok_or_else(|| {
                        EngineError::new("cancel attacker action has no attacker")
                    })?;
                    declared_actions
                        .retain(|declared| declared.attacker_id.as_deref() != Some(attacker_id));
                    self.state = declaration_start_state.clone().ok_or_else(|| {
                        EngineError::new("combat declaration revision is unavailable")
                    })?;
                    selected.clear();
                    attacks.clear();
                    tapped_attackers.clear();
                    for declared in &declared_actions {
                        self.apply_attacker_declaration(
                            declared,
                            &mut selected,
                            &mut attacks,
                            &mut tapped_attackers,
                            provider,
                        )?;
                    }
                    continue;
                }
                self.apply_attacker_declaration(
                    &action,
                    &mut selected,
                    &mut attacks,
                    &mut tapped_attackers,
                    provider,
                )?;
                declared_actions.push(action);
            }
            if attacks.is_empty() {
                return self.end_combat_without_attackers(provider);
            }
            let attacker_ids = attacks.keys().cloned().collect::<Vec<_>>();
            self.record_event(
                "attackDeclared",
                Some(active_player_id),
                None,
                json!({ "attackerIds": attacker_ids }),
            );
            for source in tapped_attackers {
                self.enqueue_permanent_tapped_triggers(&source);
            }
            self.record_attacking_bands();
            self.enqueue_declared_attacker_triggers(&attacker_ids);
            self.enqueue_exert_reflexive_triggers();
            self.run_priority_window(provider)?;
            if self.state.outcome.is_some() || self.force_end_turn {
                self.clear_combat_state();
                return Ok(());
            }
        }
        let mut blocks = BTreeMap::<String, Vec<String>>::new();
        self.prune_removed_from_combat(&mut attacks, &mut blocks);
        if blockers_declared {
            for declared in &self.state.combat.blockers {
                blocks
                    .entry(declared.attacker_id.clone())
                    .or_default()
                    .push(declared.blocker_id.clone());
            }
        } else {
            self.transition_to_step(GameStep::DeclareBlockers);
            let active_index = self.state.active_player;
            let defending_indices = (1..self.state.players.len())
                .map(|offset| (active_index + offset) % self.state.players.len())
                .filter(|index| !self.state.players[*index].has_lost)
                .filter(|index| {
                    attacks
                        .values()
                        .any(|attack| attack.defending_player_id == self.state.players[*index].id)
                })
                .collect::<Vec<_>>();
            // Blockers are declared simultaneously (CR 509.1): one event for
            // observers that aggregate the declaration.
            let block_declaration = self.begin_event_batch();
            for defending_index in defending_indices {
                let defender_id = self.state.players[defending_index].id.clone();
                let block_chooser_id = self
                    .state
                    .rule_modifiers
                    .iter()
                    .find(|modifier| {
                        value_kind(modifier) == Some("odricChoosesBlocks")
                            && modifier["expiresAfterTurn"].as_u64()
                                == Some(u64::from(self.state.turn_number))
                    })
                    .and_then(|modifier| modifier["playerId"].as_str())
                    .unwrap_or(defender_id.as_str())
                    .to_string();
                let attackers = attacks
                    .iter()
                    .filter(|(_, attack)| attack.defending_player_id == defender_id)
                    .map(|(attacker_id, _)| attacker_id.clone())
                    .collect::<Vec<_>>();
                let mut used_blockers = BTreeSet::new();
                // A declaration that reaches a state with no legal way to
                // finish is illegal as a whole (CR 509.1b-c): it is undone
                // to the state before its first block and asked again
                // without that sequence of blocks.
                let mut declared_pairs = Vec::<(String, String)>::new();
                let mut dead_ends = BTreeSet::<Vec<(String, String)>>::new();
                let mut restart_point: Option<(
                    super::super::resolution_checkpoint::ResolutionCheckpoint,
                    BTreeMap<String, Vec<String>>,
                )> = None;
                loop {
                    if provider.is_cancelled() {
                        return Err(EngineError::new("game session cancelled"));
                    }
                    let mut options = self.legal_blocker_actions(
                        defending_index,
                        &attackers,
                        &used_blockers,
                        &blocks,
                    );
                    if !dead_ends.is_empty() {
                        options.retain(|action| {
                            let (Some(attacker_id), Some(blocker_id)) =
                                (&action.attacker_id, &action.blocker_id)
                            else {
                                return true;
                            };
                            let mut path = declared_pairs.clone();
                            path.push((attacker_id.clone(), blocker_id.clone()));
                            !dead_ends.contains(&path)
                        });
                    }
                    if used_blockers.is_empty()
                        && options.len() == 1
                        && options[0].kind == ActionKind::FinishBlockers
                    {
                        break;
                    }
                    if options.is_empty() {
                        let Some((checkpoint, blocks_before)) = restart_point.take() else {
                            return Err(EngineError::new(
                                "block declaration can't end: no legal block declaration \
                                 remains (CR 509.1b-c, CR 506.5)",
                            ));
                        };
                        dead_ends.insert(std::mem::take(&mut declared_pairs));
                        checkpoint.rollback(self);
                        blocks = blocks_before;
                        used_blockers.clear();
                        continue;
                    }
                    let action = self.choose_action(
                        provider,
                        EngineDecisionRequest {
                            decided_by_player_id: None,
                            id: format!("blockers:{}:{}", self.state.turn_number, defender_id),
                            kind: DecisionKind::Blockers,
                            player_id: block_chooser_id.clone(),
                            source_card: None,
                            source_card_instance_id: None,
                            choice: None,
                            options,
                        },
                    )?;
                    if action.kind == ActionKind::FinishBlockers {
                        break;
                    }
                    let attacker_id = action
                        .attacker_id
                        .ok_or_else(|| EngineError::new("block action has no attacker"))?;
                    let blocker_id = action
                        .blocker_id
                        .ok_or_else(|| EngineError::new("block action has no blocker"))?;
                    if restart_point.is_none() {
                        restart_point = Some((
                            super::super::resolution_checkpoint::ResolutionCheckpoint::capture(
                                self,
                            ),
                            blocks.clone(),
                        ));
                    }
                    declared_pairs.push((attacker_id.clone(), blocker_id.clone()));
                    used_blockers.insert(blocker_id.clone());
                    if let Some((player_index, card_index)) = self.permanent_position(&blocker_id) {
                        self.state.players[player_index].battlefield[card_index]
                            .flags
                            .insert("blocking".to_string(), true);
                    }
                    self.state.combat.blockers.push(DeclaredBlocker {
                        attacker_id: attacker_id.clone(),
                        blocker_id: blocker_id.clone(),
                    });
                    self.record_event(
                        "blockerDeclared",
                        Some(defender_id.clone()),
                        Some(blocker_id.clone()),
                        json!({
                            "attackerId": attacker_id,
                            "attackerIdentity": self.object_identity_value(&attacker_id),
                            "objectIdentity": self.object_identity_value(&blocker_id),
                        }),
                    );
                    // One typed record per declared block pair (event_model).
                    let block_record = self.block_record(&attacker_id, &blocker_id, &defender_id);
                    self.publish_block_observer_triggers(&block_record)?;
                    if let Some((blocker_player_index, blocker_card_index)) =
                        self.permanent_position(&blocker_id)
                    {
                        let blocker = self.state.players[blocker_player_index].battlefield
                            [blocker_card_index]
                            .clone();
                        if self.current_power(&blocker) <= 1
                            || self.current_toughness(&blocker) <= 1
                        {
                            let sources = self
                                .state
                                .players
                                .iter()
                                .flat_map(|player| player.battlefield.iter().cloned())
                                .collect::<Vec<_>>();
                            for source in sources {
                                if source.controller == blocker.controller {
                                    continue;
                                }
                                let rules = source
                                    .definition
                                    .printed_rules()
                                    .iter()
                                    .filter(|rule| {
                                        triggered_rule_supported(rule)
                                            && triggered_event_variants(&rule["event"]).iter().any(
                                                |event| {
                                                    value_kind(event)
                                                        == Some("opponentSmallCreatureBlocks")
                                                },
                                            )
                                    })
                                    .cloned()
                                    .collect::<Vec<_>>();
                                for rule in rules {
                                    self.put_triggered_ability_on_stack_with_decisions(
                                        &source,
                                        rule,
                                        BTreeMap::from([(
                                            "triggeringPlayerId".to_string(),
                                            Value::String(blocker.controller.clone()),
                                        )]),
                                    );
                                    self.check_quantity_failure()?;
                                }
                            }
                        }
                    }
                    self.publish_flanking_trigger(&attacker_id, &blocker_id)?;
                    self.enqueue_ring_bearer_blocked_trigger(&attacker_id, &blocker_id);
                    self.publish_block_attachment_triggers(&block_record)?;
                    blocks.entry(attacker_id).or_default().push(blocker_id);
                }
                self.block_attacking_bands(&defender_id, &mut blocks)?;
                if !used_blockers.is_empty() {
                    self.record_event(
                        "blockDeclared",
                        Some(defender_id),
                        None,
                        json!({ "blockerIds": used_blockers }),
                    );
                }
            }

            self.end_event_batch(block_declaration);
            // CR 509.1h: attacking creatures without blockers become unblocked.
            self.publish_unblocked_triggers(&blocks)?;
        }
        self.run_priority_window(provider)?;
        if self.state.outcome.is_some() || self.force_end_turn {
            self.clear_combat_state();
            return Ok(());
        }
        self.transition_to_step(GameStep::CombatDamage);
        self.prune_removed_from_combat(&mut attacks, &mut blocks);
        let combat_event_start = self.state.events.len();
        let result = if self.combat_has_first_strike(&attacks, &blocks) {
            let first_strike_assignments = self.choose_combat_damage_assignments(
                provider,
                &attacks,
                &blocks,
                CombatDamageStep::FirstStrike,
            )?;
            self.resolve_combat_damage_step_with_provider(
                &attacks,
                &blocks,
                &first_strike_assignments,
                CombatDamageStep::FirstStrike,
                Some(provider),
            )?;
            if self.state.outcome.is_some() {
                Ok(())
            } else {
                self.run_combat_damage_priority_window(provider)?;
                if self.state.outcome.is_some() || self.force_end_turn {
                    Ok(())
                } else {
                    self.prune_removed_from_combat(&mut attacks, &mut blocks);
                    let normal_assignments = self.choose_combat_damage_assignments(
                        provider,
                        &attacks,
                        &blocks,
                        CombatDamageStep::Normal,
                    )?;
                    self.resolve_combat_damage_step_with_provider(
                        &attacks,
                        &blocks,
                        &normal_assignments,
                        CombatDamageStep::Normal,
                        Some(provider),
                    )
                }
            }
        } else {
            let assignments = self.choose_combat_damage_assignments(
                provider,
                &attacks,
                &blocks,
                CombatDamageStep::All,
            )?;
            self.resolve_combat_damage_step_with_provider(
                &attacks,
                &blocks,
                &assignments,
                CombatDamageStep::All,
                Some(provider),
            )
        };
        result?;
        self.record_attack_outcomes(&attacks, &blocks, combat_event_start);
        self.run_combat_damage_priority_window(provider)?;
        if self.state.outcome.is_some() || self.force_end_turn {
            self.clear_combat_state();
            return Ok(());
        }
        // The end of combat step (CR 511): delayed `at end of combat` triggers.
        if self.begin_end_of_combat_step() > 0 {
            self.run_priority_window(provider)?;
            if self.state.outcome.is_some() || self.force_end_turn {
                self.clear_combat_state();
                return Ok(());
            }
        }
        self.process_end_combat_exiles(Some(&mut *provider))?;
        self.drain_linked_exile_returns(provider)?;
        self.clear_combat_state();
        self.check_state_based_actions_with_provider(Some(provider))
    }

    /// The players receive priority once combat damage was dealt (CR 510.3):
    /// the abilities it triggered resolve in the combat damage step, each of
    /// the two steps of a combat with first strike (CR 510.4) having its own
    /// window. A card exiled until a permanent leaves is back before it (CR
    /// 610.3).
    fn run_combat_damage_priority_window(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        if self.state.outcome.is_some() || self.force_end_turn {
            return Ok(());
        }
        self.drain_linked_exile_returns(provider)?;
        self.check_state_based_actions_with_provider(Some(&mut *provider))?;
        self.run_priority_window(provider)
    }

    pub(in crate::engine) fn record_attack_outcomes(
        &mut self,
        attacks: &BTreeMap<String, AttackAssignment>,
        blocks: &BTreeMap<String, Vec<String>>,
        combat_event_start: usize,
    ) {
        let combat_events = &self.state.events[combat_event_start..];
        let combat_deaths = combat_events
            .iter()
            .filter(|event| {
                event.kind == "permanentDied"
                    && event.step == GameStep::CombatDamage
                    && event.detail["reason"].as_str() == Some("lethalDamage")
            })
            .filter_map(|event| event.card_instance_id.clone())
            .collect::<BTreeSet<_>>();
        let player_damage_by_source = combat_events
            .iter()
            .filter(|event| {
                event.kind == "damageDealt"
                    && event.detail["combat"].as_bool() == Some(true)
                    && event.player_id.is_some()
                    && event.card_instance_id.is_none()
                    && event.detail["amount"].as_i64().unwrap_or_default() > 0
            })
            .filter_map(|event| event.detail["source"].as_str().map(str::to_string))
            .collect::<BTreeSet<_>>();
        let active_player_id = self.state.players[self.state.active_player].id.clone();
        let outcomes = attacks
            .keys()
            .map(|attacker_id| {
                let blocker_ids = blocks.get(attacker_id).cloned().unwrap_or_default();
                let blockers_died = blocker_ids
                    .iter()
                    .filter(|blocker_id| combat_deaths.contains(*blocker_id))
                    .count();
                let attacker_died = combat_deaths.contains(attacker_id);
                let player_damage = player_damage_by_source.contains(attacker_id);
                (
                    attacker_id.clone(),
                    !blocker_ids.is_empty(),
                    attacker_died,
                    blockers_died,
                    player_damage,
                )
            })
            .collect::<Vec<_>>();
        for (attacker_id, blocked, attacker_died, blockers_died, player_damage) in outcomes {
            self.record_event(
                "attackResolved",
                Some(active_player_id.clone()),
                Some(attacker_id),
                json!({
                    "blocked": blocked,
                    "attackerDied": attacker_died,
                    "blockersDied": blockers_died,
                    "playerDamage": player_damage,
                    "suicidal": blocked && attacker_died && blockers_died == 0 && !player_damage,
                }),
            );
        }
    }

    /// CR 702.25a: flanking triggers when its creature becomes blocked by a
    /// creature without flanking.
    pub(in crate::engine) fn publish_flanking_trigger(
        &mut self,
        attacker_id: &str,
        blocker_id: &str,
    ) -> Result<(), EngineError> {
        let flanking_source = self
            .permanent_position(attacker_id)
            .map(|(player_index, card_index)| {
                self.state.players[player_index].battlefield[card_index].clone()
            })
            .filter(|attacker| self.permanent_has_keyword(attacker, "flanking"));
        let blocker_has_flanking =
            self.permanent_position(blocker_id)
                .is_some_and(|(player_index, card_index)| {
                    self.permanent_has_keyword(
                        &self.state.players[player_index].battlefield[card_index],
                        "flanking",
                    )
                });
        if let Some(source) = flanking_source.filter(|_| !blocker_has_flanking) {
            self.put_triggered_ability_on_stack_with_decisions(
                &source,
                json!({
                    "kind": "triggeredAbility",
                    "source": { "kind": "self" },
                    "event": { "kind": "becameBlocked", "object": { "kind": "self" } },
                    "effects": [{
                        "kind": "modifyPowerToughness",
                        "object": { "kind": "blockingPermanent" },
                        "power": { "kind": "integer", "value": -1 },
                        "toughness": { "kind": "integer", "value": -1 },
                        "duration": { "kind": "untilEndOfCurrentTurn" },
                    }],
                }),
                BTreeMap::from([(
                    "blockingPermanentId".to_string(),
                    Value::String(blocker_id.to_string()),
                )]),
            );
            self.check_quantity_failure()?;
        }
        Ok(())
    }

    /// How each creature dealing combat damage in `step` assigns it (CR
    /// 510.1): the blocked attackers among their blockers, and the blockers
    /// of several attackers among those.
    pub(in crate::engine) fn choose_combat_damage_assignments(
        &mut self,
        provider: &mut dyn DecisionProvider,
        attacks: &BTreeMap<String, AttackAssignment>,
        blocks: &BTreeMap<String, Vec<String>>,
        step: CombatDamageStep,
    ) -> Result<BTreeMap<String, BTreeMap<String, i32>>, EngineError> {
        let mut assignments = BTreeMap::new();
        for attacker_id in attacks.keys() {
            let Some((attacker_player, attacker_index)) = self.permanent_position(attacker_id)
            else {
                continue;
            };
            let attacker = self.state.players[attacker_player].battlefield[attacker_index].clone();
            if !self.deals_combat_damage_in_step(&attacker, step) {
                continue;
            }
            let attacker_power = self.combat_damage_power(&attacker).max(0);
            let blocker_ids = blocks
                .get(attacker_id)
                .into_iter()
                .flatten()
                .filter(|blocker_id| self.permanent_position(blocker_id).is_some())
                .cloned()
                .collect::<Vec<_>>();
            // A blocked attacker without a blocker assigns no combat damage
            // (CR 509.1h), unless it assigns it as though it weren't blocked.
            if blocker_ids.is_empty()
                && !self.permanent_has_keyword(
                    &attacker,
                    static_player_permissions::ASSIGNS_AS_THOUGH_UNBLOCKED,
                )
            {
                continue;
            }
            if let Some(unblocked) =
                self.choose_unblocked_combat_damage(provider, &attacker, attacker_power)?
            {
                assignments.insert(attacker_id.clone(), unblocked);
                continue;
            }

            // CR 702.22j: the defending player divides it instead.
            let banded = self.any_has_banding(&blocker_ids);
            let divider = if banded {
                attacks[attacker_id].defending_player_id.clone()
            } else {
                attacker.controller.clone()
            };
            let mut attacker_assignments = BTreeMap::new();
            if !banded && self.permanent_has_keyword(&attacker, "trample") {
                let has_deathtouch = self.permanent_has_keyword(&attacker, "deathtouch");
                let mut remaining_damage = attacker_power;
                for blocker_id in &blocker_ids {
                    let lethal_damage = self
                        .permanent_position(blocker_id)
                        .map(|(player_index, card_index)| {
                            let blocker = &self.state.players[player_index].battlefield[card_index];
                            if has_deathtouch && remaining_damage > 0 {
                                1
                            } else {
                                (self.current_toughness(blocker) - blocker.damage_marked).max(0)
                            }
                        })
                        .unwrap_or(0);
                    let assigned_damage = remaining_damage.min(lethal_damage);
                    attacker_assignments.insert(blocker_id.clone(), assigned_damage);
                    remaining_damage -= assigned_damage;
                }
            } else {
                attacker_assignments = self.divide_combat_damage(
                    provider,
                    &attacker,
                    &divider,
                    &blocker_ids,
                    attacker_power,
                    true,
                )?;
            }
            self.record_event(
                "combatDamageAssigned",
                Some(divider),
                Some(attacker_id.clone()),
                json!({ "assignments": attacker_assignments }),
            );
            assignments.insert(attacker_id.clone(), attacker_assignments);
        }
        self.choose_blocker_damage_divisions(provider, blocks, step, &mut assignments)?;
        Ok(assignments)
    }

    /// CR 510.1d: a creature blocking several attackers divides its combat
    /// damage among them. It is asked only when banding is involved: the
    /// human table cannot yet divide a blocker's damage, so any other blocker
    /// keeps the division of `blocker_damage_share`.
    fn choose_blocker_damage_divisions(
        &mut self,
        provider: &mut dyn DecisionProvider,
        blocks: &BTreeMap<String, Vec<String>>,
        step: CombatDamageStep,
        assignments: &mut BTreeMap<String, BTreeMap<String, i32>>,
    ) -> Result<(), EngineError> {
        let mut blocked = BTreeMap::<String, Vec<String>>::new();
        for (attacker_id, blocker_ids) in blocks {
            if self.permanent_position(attacker_id).is_none() {
                continue;
            }
            for blocker_id in blocker_ids {
                blocked
                    .entry(blocker_id.clone())
                    .or_default()
                    .push(attacker_id.clone());
            }
        }
        for (blocker_id, attacker_ids) in blocked {
            let banding = self.any_has_banding(&attacker_ids);
            let banded = attacker_ids
                .iter()
                .any(|attacker_id| self.attacking_band_of(attacker_id).len() > 1);
            if attacker_ids.len() < 2 || !(banding || banded) {
                continue;
            }
            let Some((player_index, card_index)) = self.permanent_position(&blocker_id) else {
                continue;
            };
            let blocker = self.state.players[player_index].battlefield[card_index].clone();
            let power = self.combat_damage_power(&blocker);
            if power <= 0 || !self.deals_combat_damage_in_step(&blocker, step) {
                continue;
            }
            // CR 702.22k: the active player divides it instead.
            let divider = if banding {
                self.state.players[self.state.active_player].id.clone()
            } else {
                blocker.controller.clone()
            };
            let division = self.divide_combat_damage(
                provider,
                &blocker,
                &divider,
                &attacker_ids,
                power,
                false,
            )?;
            self.record_event(
                "combatDamageAssigned",
                Some(divider),
                Some(blocker_id.clone()),
                json!({ "assignments": division }),
            );
            assignments.insert(blocker_id, division);
        }
        Ok(())
    }

    /// `divider` divides all of `power` as they choose among `recipients`,
    /// one recipient at a time. `source_attacks` tells the attacker of each
    /// option from its blocker.
    fn divide_combat_damage(
        &self,
        provider: &mut dyn DecisionProvider,
        source: &CardInstance,
        divider: &str,
        recipients: &[String],
        power: i32,
        source_attacks: bool,
    ) -> Result<BTreeMap<String, i32>, EngineError> {
        let source_id = &source.instance_id;
        let mut division = BTreeMap::new();
        let mut remaining_damage = power;
        let Some((last, choices)) = recipients.split_last() else {
            return Ok(division);
        };
        for (index, recipient_id) in choices.iter().enumerate() {
            if remaining_damage == 0 {
                division.insert(recipient_id.clone(), 0);
                continue;
            }
            let recipient_name = self
                .permanent_position(recipient_id)
                .map(|(player_index, card_index)| {
                    self.state.players[player_index].battlefield[card_index]
                        .definition
                        .name
                        .clone()
                })
                .unwrap_or_else(|| recipient_id.clone());
            let (attacker_id, blocker_id) = if source_attacks {
                (source_id, recipient_id)
            } else {
                (recipient_id, source_id)
            };
            let options = (0..=remaining_damage)
                .map(|amount| {
                    let mut decisions = BTreeMap::from([
                        (
                            "combatDamageRecipient".to_string(),
                            Value::String(recipient_id.clone()),
                        ),
                        ("combatDamageAmount".to_string(), Value::from(amount)),
                    ]);
                    if index + 1 == choices.len() {
                        let mut completed = division.clone();
                        completed.insert(recipient_id.clone(), amount);
                        completed.insert(last.clone(), remaining_damage - amount);
                        decisions.insert(
                            "combatDamageAssignments".to_string(),
                            serde_json::to_value(completed)
                                .expect("combat damage assignments serialize"),
                        );
                    }
                    LegalAction {
                        id: format!("combatDamage:{source_id}:{recipient_id}:{amount}"),
                        kind: ActionKind::AssignCombatDamage,
                        player_id: divider.to_string(),
                        label: format!(
                            "Assign {amount} damage from {} to {recipient_name}",
                            source.definition.name
                        ),
                        card_instance_id: Some(source_id.clone()),
                        payment_sources: Vec::new(),
                        decisions,
                        targets: BTreeMap::new(),
                        target_order: Vec::new(),
                        attacker_id: Some(attacker_id.clone()),
                        blocker_id: Some(blocker_id.clone()),
                    }
                })
                .collect::<Vec<_>>();
            let action = self.choose_action(
                provider,
                EngineDecisionRequest {
                    decided_by_player_id: None,
                    id: format!(
                        "combatDamage:{}:{source_id}:{index}",
                        self.state.turn_number
                    ),
                    kind: DecisionKind::CombatDamage,
                    player_id: divider.to_string(),
                    source_card: Some(source.clone()),
                    source_card_instance_id: Some(source_id.clone()),
                    choice: None,
                    options,
                },
            )?;
            let amount = action
                .decisions
                .get("combatDamageAmount")
                .and_then(Value::as_i64)
                .and_then(|value| i32::try_from(value).ok())
                .filter(|amount| *amount >= 0 && *amount <= remaining_damage)
                .ok_or_else(|| EngineError::new("combat damage action has an invalid amount"))?;
            division.insert(recipient_id.clone(), amount);
            remaining_damage -= amount;
        }
        division.insert(last.clone(), remaining_damage);
        Ok(division)
    }

    pub(in crate::engine) fn resolve_combat_damage(
        &mut self,
        attacks: &BTreeMap<String, AttackAssignment>,
        blocks: &BTreeMap<String, Vec<String>>,
        assignments: &BTreeMap<String, BTreeMap<String, i32>>,
    ) -> Result<(), EngineError> {
        self.resolve_combat_damage_step(attacks, blocks, assignments, CombatDamageStep::All)
    }

    pub(in crate::engine) fn resolve_combat_damage_step_quantity_inner(
        &mut self,
        attacks: &BTreeMap<String, AttackAssignment>,
        blocks: &BTreeMap<String, Vec<String>>,
        assignments: &BTreeMap<String, BTreeMap<String, i32>>,
        step: CombatDamageStep,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        if self
            .state
            .rule_modifiers
            .iter()
            .any(|modifier| value_kind(modifier) == Some("preventCombatDamage"))
        {
            self.record_event(
                "combatDamagePrevented",
                None,
                None,
                json!({ "step": format!("{step:?}") }),
            );
            return Ok(());
        }
        let mut damage_instances = Vec::<(String, TargetRef, i32)>::new();
        let mut player_damage = BTreeMap::<String, i32>::new();
        let mut permanent_damage = BTreeMap::<String, i32>::new();
        for (attacker_id, attack) in attacks {
            let Some((attacker_player, attacker_index)) = self.permanent_position(attacker_id)
            else {
                continue;
            };
            let attacker = &self.state.players[attacker_player].battlefield[attacker_index];
            let attacker_power = self.combat_damage_power(attacker);
            let attacker_deals_damage = self.deals_combat_damage_in_step(attacker, step);
            let attacker_has_trample = self.permanent_has_keyword(attacker, "trample");
            if let Some(blocker_ids) = blocks.get(attacker_id) {
                // CR 510.1c-d: the attacker's damage goes to what it attacks;
                // its blockers still deal theirs.
                let as_though_unblocked = static_player_permissions::assigned_as_though_unblocked(
                    assignments.get(attacker_id),
                );
                if attacker_deals_damage && as_though_unblocked {
                    damage_instances.extend(self.as_though_unblocked_damage(
                        attacker_id,
                        &attack.defender,
                        attacker_power,
                    ));
                }
                let current_blockers = blocker_ids
                    .iter()
                    .filter_map(|blocker_id| {
                        self.permanent_position(blocker_id)
                            .map(|(player_index, card_index)| {
                                let blocker =
                                    &self.state.players[player_index].battlefield[card_index];
                                (
                                    blocker_id.clone(),
                                    self.combat_damage_power(blocker),
                                    self.deals_combat_damage_in_step(blocker, step),
                                )
                            })
                    })
                    .collect::<Vec<_>>();
                if current_blockers.is_empty() {
                    if attacker_deals_damage
                        && !as_though_unblocked
                        && attacker_has_trample
                        && attacker_power > 0
                    {
                        match &attack.defender {
                            TargetRef::Player { player_id } => damage_instances.push((
                                attacker_id.clone(),
                                TargetRef::Player {
                                    player_id: player_id.clone(),
                                },
                                attacker_power,
                            )),
                            TargetRef::Permanent { instance_id }
                                if self.permanent_position(instance_id).is_some() =>
                            {
                                damage_instances.push((
                                    attacker_id.clone(),
                                    TargetRef::Permanent {
                                        instance_id: instance_id.clone(),
                                    },
                                    attacker_power,
                                ));
                            }
                            _ => {}
                        }
                    }
                    continue;
                }
                if attacker_deals_damage && !as_though_unblocked {
                    let attacker_assignments = assignments.get(attacker_id).ok_or_else(|| {
                        EngineError::new("blocked attacker has no combat damage assignment")
                    })?;
                    let assigned_total = current_blockers
                        .iter()
                        .map(|(blocker_id, _, _)| {
                            attacker_assignments
                                .get(blocker_id)
                                .copied()
                                .unwrap_or_default()
                        })
                        .sum::<i32>();
                    let legal_total = if attacker_has_trample {
                        assigned_total <= attacker_power.max(0)
                    } else {
                        assigned_total == attacker_power.max(0)
                    };
                    if !legal_total {
                        return Err(EngineError::new(
                            "blocked attacker assigned an illegal combat damage total",
                        ));
                    }
                    for (blocker_id, _, _) in &current_blockers {
                        let assigned_damage = attacker_assignments
                            .get(blocker_id)
                            .copied()
                            .unwrap_or_default();
                        if assigned_damage > 0 {
                            damage_instances.push((
                                attacker_id.clone(),
                                TargetRef::Permanent {
                                    instance_id: blocker_id.clone(),
                                },
                                assigned_damage,
                            ));
                        }
                    }
                    let excess_damage = attacker_power.max(0) - assigned_total;
                    if attacker_has_trample && excess_damage > 0 {
                        match &attack.defender {
                            TargetRef::Player { player_id } => damage_instances.push((
                                attacker_id.clone(),
                                TargetRef::Player {
                                    player_id: player_id.clone(),
                                },
                                excess_damage,
                            )),
                            TargetRef::Permanent { instance_id }
                                if self.permanent_position(instance_id).is_some() =>
                            {
                                damage_instances.push((
                                    attacker_id.clone(),
                                    TargetRef::Permanent {
                                        instance_id: instance_id.clone(),
                                    },
                                    excess_damage,
                                ));
                            }
                            _ => {}
                        }
                    }
                }
                for (blocker_id, blocker_power, blocker_deals_damage) in current_blockers {
                    let blocker_power = match assignments.get(&blocker_id) {
                        Some(division) => division.get(attacker_id).copied().unwrap_or_default(),
                        None => self.blocker_damage_share(
                            &blocker_id,
                            attacker_id,
                            blocker_power,
                            blocks,
                        ),
                    };
                    if blocker_deals_damage && blocker_power > 0 {
                        damage_instances.push((
                            blocker_id,
                            TargetRef::Permanent {
                                instance_id: attacker_id.clone(),
                            },
                            blocker_power,
                        ));
                    }
                }
            } else if attacker_deals_damage {
                match &attack.defender {
                    TargetRef::Player { player_id } => {
                        if attacker_power > 0 {
                            damage_instances.push((
                                attacker_id.clone(),
                                TargetRef::Player {
                                    player_id: player_id.clone(),
                                },
                                attacker_power,
                            ));
                        }
                    }
                    TargetRef::Permanent { instance_id } => {
                        if attacker_power > 0 && self.permanent_position(instance_id).is_some() {
                            damage_instances.push((
                                attacker_id.clone(),
                                TargetRef::Permanent {
                                    instance_id: instance_id.clone(),
                                },
                                attacker_power,
                            ));
                        }
                    }
                    _ => {
                        return Err(EngineError::new(
                            "combat damage has an unsupported defender",
                        ));
                    }
                }
            }
        }
        // Every combat damage of one step is dealt simultaneously (CR 510.2).
        let damage_event = self.begin_combat_damage_event();
        for (source, target, damage) in damage_instances {
            let damaged_player = match &target {
                TargetRef::Player { player_id } => Some(player_id.clone()),
                _ => None,
            };
            let damaged_permanent = match &target {
                TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                _ => None,
            };
            let damaged_planeswalker = damaged_permanent.as_deref().is_some_and(|instance_id| {
                self.permanent_position(instance_id)
                    .is_some_and(|(player_index, card_index)| {
                        has_card_type(
                            &self.state.players[player_index].battlefield[card_index].definition,
                            "Planeswalker",
                        )
                    })
            });
            let damaged_player_target = damaged_player.is_some();
            let dealt_damage = match self.deal_damage_amount_with_kind_and_origin(
                target,
                damage,
                &source,
                true,
                QuantityOrigin::RuleAction,
                match provider.as_mut() {
                    Some(p) => Some(&mut **p),
                    None => None,
                },
            ) {
                Ok(dealt_damage) => dealt_damage,
                Err(error) => {
                    self.end_combat_damage_event(damage_event);
                    return Err(error);
                }
            };
            if let Some(player_id) = damaged_player {
                *player_damage.entry(player_id.clone()).or_default() += dealt_damage;
                if let Err(error) =
                    self.record_commander_combat_damage(&source, &player_id, dealt_damage)
                {
                    self.end_combat_damage_event(damage_event);
                    return Err(error);
                }
                self.enqueue_combat_damage_to_player_triggers(&source, &player_id, dealt_damage);
            }
            if dealt_damage > 0 && (damaged_planeswalker || damaged_player_target) {
                self.enqueue_controlled_combat_damage_draw_triggers(&source, dealt_damage);
            }
            if let Some(instance_id) = damaged_permanent {
                *permanent_damage.entry(instance_id).or_default() += dealt_damage;
            }
        }
        // CR 615.5: the additional effects of the step's preventions, once
        // all its simultaneous damage is dealt.
        let batch = self.event_batches.current_damage_batch();
        self.end_combat_damage_event(damage_event);
        self.finish_prevention_riders(
            batch,
            true,
            match provider.as_mut() {
                Some(p) => Some(&mut **p),
                None => None,
            },
        )?;
        for (instance_id, damage) in permanent_damage {
            self.record_event(
                "combatDamage",
                None,
                Some(instance_id),
                json!({ "permanentDamage": damage }),
            );
        }
        for (defending_player_id, damage) in player_damage {
            self.record_event(
                "combatDamage",
                Some(defending_player_id),
                None,
                json!({ "playerDamage": damage }),
            );
        }
        self.check_state_based_actions_with_provider(provider)?;
        Ok(())
    }
}
