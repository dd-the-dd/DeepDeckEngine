//! The priority window, loop shortcuts and state fingerprints.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn run_priority_window(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let mut protocol = LoopProtocol::new(LoopShortcutDecisionProvider::new(provider));
        let mut passes = super::stack_pass::StackPasses::default();
        let result = self.run_priority_window_with_shortcuts(&mut protocol, &mut passes);
        passes.end();
        self.flush_stack_passes(&mut passes);
        self.finish_loop_shortcut(&mut protocol);
        result
    }

    fn run_priority_window_with_shortcuts(
        &mut self,
        provider: &mut LoopProtocol<'_>,
        passes: &mut super::stack_pass::StackPasses,
    ) -> Result<(), EngineError> {
        self.check_quantity_failure()?;
        let started = Instant::now();
        let mut priority_player = self.first_live_player_from(self.state.active_player);
        let mut consecutive_passes = 0;
        let mut nonpass_action_taken = false;
        let mut action_occurrences = BTreeMap::<String, usize>::new();
        let mut repeated_states = BTreeMap::<u64, usize>::new();
        let mut actions_chosen_by_state = BTreeMap::<(u64, String), BTreeSet<String>>::new();
        let mut loop_resource_history =
            BTreeMap::<(String, String), Vec<LoopResourceSnapshot>>::new();
        let mut loop_iteration_allowances = BTreeMap::<(String, String), usize>::new();
        // The safety budget used when each action's repeats were named.
        let mut budget_at_named_count = BTreeMap::<(String, String), usize>::new();
        let mut automatic_resolution_states = BTreeSet::<u64>::new();
        let mut next_action_number = 0_usize;
        let mut manual_actions = 0_usize;
        let mut replay_options = ReplayOptionCache::default();
        // Actions the current decision was refused (their repeats are used
        // up, or the Engine failed them): the player is asked again without
        // them.
        let mut refused_actions = BTreeSet::<String>::new();
        let mut failed_actions = 0_usize;
        // The kinds of stack object each proposing player already answered
        // above without a list of its actions.
        let mut proposed_above = BTreeSet::<(usize, String)>::new();
        // Whether something happened since state-based actions were last
        // performed here. A pass, or a refused action, changes nothing.
        let mut state_changed = true;
        loop {
            let action_number = next_action_number;
            next_action_number += 1;
            // Replayed loop-shortcut iterations are bounded by the agreed
            // count, objects that resolve on a standing pass by its own
            // limit, and the repeats a player named by that number (below);
            // only the other decisions use the safety budget.
            if !provider.replay_active() && !passes.active() {
                if manual_actions == MAX_PRIORITY_ACTIONS {
                    break;
                }
                manual_actions += 1;
            }
            self.flush_loop_shortcut_summary(provider);
            self.check_quantity_failure()?;
            if provider.is_cancelled() {
                return Err(EngineError::new("game session cancelled"));
            }
            if action_number > 0
                && action_number % 64 == 0
                && started.elapsed() >= Duration::from_secs(2)
            {
                eprintln!(
                    "[engine-loop] priority elapsedMs={} turn={} step={:?} action={} player={} passes={} stack={} events={}",
                    started.elapsed().as_millis(),
                    self.state.turn_number,
                    self.state.step,
                    action_number,
                    self.state.players[priority_player].id,
                    consecutive_passes,
                    self.state.stack.len(),
                    self.state.events.len(),
                );
            }
            if self.state.outcome.is_some() {
                return Ok(());
            }
            // CR 723.1: an `end the turn` effect resolved; no player receives
            // priority until the turn runner reaches the cleanup step.
            if self.force_end_turn {
                self.state.priority_player = None;
                return Ok(());
            }
            // CR 117.5, 704.3: state-based actions, and the choices they ask
            // for, come before any player receives priority, whatever the
            // action, resolution or turn-based action just before.
            if std::mem::take(&mut state_changed) {
                self.check_state_based_actions_with_provider(Some(&mut *provider))?;
                if self.state.outcome.is_some() {
                    return Ok(());
                }
                priority_player = self.first_live_player_from(priority_player);
            }
            self.resolve_commander_zone_choices(provider)?;
            self.order_simultaneous_triggers(provider)?;
            self.commit_pending_triggered_targets(provider)?;
            self.state.priority_player = Some(priority_player);
            self.flush_stack_passes(passes);
            // A replayed decision is answered from the loop body without
            // enumerating the player's legal actions (loop_replay.rs).
            let mut replay_stopped_here = false;
            if provider.replay_active() {
                let player_id = &self.state.players[priority_player].id;
                if provider.replay_ends_cycle(&self.state, player_id) {
                    provider.end_replayed_cycle(self.loop_delta_snapshot());
                }
            }
            let replayed = if provider.replay_active() {
                match self.replayed_priority_action(
                    provider,
                    &mut replay_options,
                    priority_player,
                    nonpass_action_taken,
                )? {
                    ReplayedPriority::Answered(action) => Some(action),
                    ReplayedPriority::Stopped => {
                        replay_stopped_here = true;
                        None
                    }
                    ReplayedPriority::AskAsUsual => None,
                }
            } else {
                replay_options.clear();
                None
            };
            let action = if replayed.is_none()
                && !provider.replay_active()
                && (failed_actions >= super::refused_actions::MAX_REFUSED_ACTIONS
                    || passes.answers(&self.state, priority_player))
            {
                self.pass_priority_action(priority_player)
            } else if let Some(action) = replayed {
                if provider.replay_piles()
                    && let Some(remaining) = loop_iteration_allowances
                        .get_mut(&(action.player_id.clone(), action.id.clone()))
                {
                    *remaining = remaining.saturating_sub(1);
                }
                action
            } else {
                let player_id = self.state.players[priority_player].id.clone();
                let decision_id = format!(
                    "priority:{}:{}:{action_number}",
                    self.state.turn_number, priority_player
                );
                // A player that proposes is asked before anything is listed.
                // Once the window may be looping it is asked from the list
                // like any other. One that submits never is: a loop is told
                // from its answers alone.
                // CR 724.5: whoever controls the player answers, its own way.
                let decider_id = self.state.deciding_player_id(&player_id).to_string();
                let submits = provider.submits_priority_actions(&decider_id);
                let told = provider.told_playable_cards(&decider_id);
                let asked_to_propose = submits
                    || (provider.proposes_priority_actions(&decider_id)
                        && !replay_stopped_here
                        && !provider.answers_from_a_loop()
                        && action_occurrences.values().all(|count| *count < 2)
                        && (self.state.stack.is_empty()
                            || proposed_above
                                .insert((priority_player, stack_top_identity(&self.state)))));
                // A player that submits is asked only when it can act, as
                // when its actions are listed.
                // The state stands still until it answers: what is learned
                // about it now holds for everything it then states.
                let requires_explicit_pass = provider.requests_explicit_priority_pass(&decider_id);
                let discovery = self.discovery();
                let (mut playable, mut sourceless) = (Vec::new(), Vec::new());
                let nothing_to_play = if told {
                    (playable, sourceless) = self.playable_cards(&discovery, priority_player)?;
                    if !refused_actions.is_empty() {
                        // A card with nothing else than what it was refused
                        // is not playable.
                        let mut kept = Vec::new();
                        for card in playable {
                            let (left, _) = self.opened_choices(
                                &discovery,
                                priority_player,
                                &card.card_instance_id,
                                &ActionSelection::default(),
                            )?;
                            if left.iter().any(|action| {
                                !super::proposals::is_refused(&refused_actions, action)
                            }) {
                                kept.push(card);
                            }
                        }
                        playable = kept;
                    }
                    let acts = playable.iter().any(|card| !card.mana_only)
                        || sourceless
                            .iter()
                            .any(|action| !action_selection_frame::is_mana_ability(action));
                    // As from a list: mana alone is worth a stop only to a
                    // player who asked to keep priority.
                    let stops = requires_explicit_pass
                        && (nonpass_action_taken || !playable.is_empty() || !sourceless.is_empty());
                    !acts && !stops
                } else {
                    submits && !self.has_priority_action(&discovery, priority_player)?
                };
                let asked_to_propose = asked_to_propose && !nothing_to_play;
                let standing_pass = (!provider.replay_active())
                    .then(|| self.standing_pass_action(priority_player))
                    .flatten();
                if asked_to_propose {
                    sourceless.extend(standing_pass.clone());
                }
                // A player told its cards repeats an answer only while they
                // are the same; one that only submits is asked each time.
                provider.tell_unlisted_actions(told.then(|| {
                    playable
                        .iter()
                        .filter(|card| !card.mana_only)
                        .map(|card| format!("{card:?}"))
                        .chain(sourceless.iter().filter_map(loop_option_identity))
                        .collect()
                }));
                let reused = match provider.reused_priority_action(&self.state, &player_id) {
                    Some(reused) if submits && !nothing_to_play => {
                        self.reused_priority_options(&discovery, priority_player, reused)?
                    }
                    _ => None,
                };
                // Told of a loop with its cards, not after it chose one.
                let mut offer_made = false;
                if told && asked_to_propose && reused.is_none() {
                    offer_made = true;
                    sourceless.extend(self.offered_loop_shortcut(
                        provider,
                        &player_id,
                        replay_stopped_here,
                        &loop_iteration_allowances,
                        action_number,
                    ));
                }
                let proposed = if nothing_to_play {
                    Some(vec![self.pass_priority_action(priority_player)])
                } else if reused.is_some() {
                    reused
                } else if asked_to_propose {
                    self.proposed_priority_options(
                        &discovery,
                        provider,
                        priority_player,
                        &decision_id,
                        &refused_actions,
                        &playable,
                        &sourceless,
                    )?
                } else {
                    None
                };
                let actions_unlisted = proposed.is_some();
                let mut options = match proposed {
                    Some(options) => options,
                    None => self.try_legal_priority_actions(priority_player)?,
                };
                options.retain(|action| !super::proposals::is_refused(&refused_actions, action));
                let has_non_mana_action = options.iter().any(|action| {
                    action.kind != ActionKind::PassPriority
                        && !action
                            .decisions
                            .get("manaAbility")
                            .and_then(Value::as_bool)
                            .unwrap_or(false)
                });
                let has_mana_action = options.iter().any(|action| {
                    action
                        .decisions
                        .get("manaAbility")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                });
                let should_prompt = asked_to_propose
                    || has_non_mana_action
                    || (requires_explicit_pass && (has_mana_action || nonpass_action_taken));
                let action = if !should_prompt {
                    options
                        .iter()
                        .find(|action| action.kind == ActionKind::PassPriority)
                        .cloned()
                        .ok_or_else(|| EngineError::new("priority window has no pass action"))?
                } else {
                    if provider.replay_active()
                        && provider.replay_rng_peek() != Some(self.rng_peek())
                    {
                        // CR 732.3: a shortcut cannot depend on a random result.
                        provider.stop_replay(&self.state, "randomness", None);
                    }
                    if let Some(standing) = standing_pass
                        && !options.iter().any(super::stack_pass::is_standing_pass)
                    {
                        options.push(standing);
                    }
                    if !offer_made {
                        options.extend(self.offered_loop_shortcut(
                            provider,
                            &player_id,
                            replay_stopped_here,
                            &loop_iteration_allowances,
                            action_number,
                        ));
                    }
                    let request = EngineDecisionRequest {
                        decided_by_player_id: None,
                        id: decision_id,
                        kind: DecisionKind::Priority,
                        player_id: player_id.clone(),
                        source_card: None,
                        source_card_instance_id: None,
                        choice: None,
                        options,
                    };
                    if request.options.len() > 1 {
                        self.branching_decision_sequence
                            .set(self.branching_decision_sequence.get().saturating_add(1));
                    }
                    self.check_quantity_failure()?;
                    let option_index =
                        provider.choose(&self.state, &self.state.addressed_request(&request))?;
                    let selected = request.options.get(option_index).cloned().ok_or_else(|| {
                        EngineError::new(format!(
                            "decision provider selected invalid option {option_index} for {}",
                            request.id
                        ))
                    })?;
                    self.flush_loop_shortcut_summary(provider);
                    if selected.kind == ActionKind::ProposeLoopShortcut {
                        self.negotiate_loop_shortcut(provider, priority_player, action_number)?;
                        continue;
                    }
                    let selected = if super::stack_pass::is_standing_pass(&selected) {
                        passes.start(&self.state, priority_player);
                        self.pass_priority_action(priority_player)
                    } else {
                        selected
                    };
                    if provider.replay_active() {
                        // A replayed answer: the legacy repetition bookkeeping
                        // below would ask the players again.
                        selected
                    } else {
                        let fingerprint = self.priority_state_fingerprint();
                        let loop_key = (fingerprint, player_id.clone());
                        let seen = actions_chosen_by_state
                            .get(&loop_key)
                            .cloned()
                            .unwrap_or_default();
                        let repetition_key = (player_id.clone(), selected.id.clone());
                        let resource_snapshot = self.loop_resource_snapshot(&player_id);
                        let prior_action_occurrence = loop_resource_history.get(&repetition_key);
                        let state_is_equal_or_greater =
                            prior_action_occurrence.is_some_and(|history| {
                                history
                                    .iter()
                                    .any(|earlier| resource_snapshot.dominates(earlier))
                            });
                        let bounded_progress_loop = !state_is_equal_or_greater
                            && prior_action_occurrence.is_some()
                            && self.priority_action_has_renewable_cost(&selected);
                        loop_resource_history
                            .entry(repetition_key.clone())
                            .or_default()
                            .push(resource_snapshot);
                        // CR 732 applies when the sequence can return to a functionally
                        // equivalent state, or to one that retains every previously
                        // available resource. We also allow a bounded shortcut when the
                        // repeated action itself has a renewable cost: its useful effects
                        // may still change life totals, hands, or libraries. Every chosen
                        // iteration is executed normally, so those finite effects can end
                        // the sequence without being incorrectly treated as unbounded.
                        let repeated_action = seen.contains(&selected.id)
                            || state_is_equal_or_greater
                            || bounded_progress_loop;
                        let loop_kind = if bounded_progress_loop {
                            "boundedProgressLoop"
                        } else {
                            "optionalStateLoop"
                        };
                        let repetition_allowed = if !repeated_action {
                            true
                        } else if let Some(remaining) =
                            loop_iteration_allowances.get_mut(&repetition_key)
                        {
                            if *remaining == 0 {
                                false
                            } else {
                                *remaining -= 1;
                                // The count bounds these repeats: each one
                                // gives back what the last one used.
                                if let Some(budget) = budget_at_named_count.get(&repetition_key) {
                                    manual_actions = manual_actions.min(*budget);
                                }
                                true
                            }
                        } else {
                            // Asked outside the loop-shortcut recording: it is not
                            // part of the repeated action sequence.
                            let repeat_count = self.choose_number(
                        provider.players_provider(),
                        format!(
                            "loop-iterations:{}:{}:{action_number}",
                            self.state.turn_number, priority_player
                        ),
                        player_id.clone(),
                        "loopIterations".to_string(),
                        0,
                        MAX_OPTIONAL_LOOP_ITERATIONS,
                        if bounded_progress_loop {
                            "Choose how many additional times to repeat this action".to_string()
                        } else {
                            "Choose how many additional times to repeat this non-depleting action"
                                .to_string()
                        },
                        selected.card_instance_id.clone(),
                    )?;
                            budget_at_named_count.insert(repetition_key.clone(), manual_actions);
                            loop_iteration_allowances.insert(
                                repetition_key.clone(),
                                usize::try_from(repeat_count.saturating_sub(1)).unwrap_or(0),
                            );
                            self.record_event(
                                "loopIterationCountChosen",
                                Some(player_id.clone()),
                                selected.card_instance_id.clone(),
                                json!({
                                    "actionId": selected.id,
                                    "iterations": repeat_count,
                                    "loopKind": loop_kind,
                                    "stateNonDepleting": !bounded_progress_loop,
                                    "iterationsAreExecuted": true,
                                }),
                            );
                            if repeat_count > 0 {
                                provider.begin_loop_shortcut(
                                    &player_id,
                                    &selected.id,
                                    usize::try_from(repeat_count).unwrap_or(0),
                                );
                            }
                            repeat_count > 0
                        };
                        if repetition_allowed {
                            provider.begin_loop_iteration(&player_id, &selected.id);
                        }
                        let selected = if !repetition_allowed {
                            // The named repeats are done: later decisions are
                            // the players' own again.
                            provider.end_reused_choices();
                            // The player named how often it repeats this
                            // action, so it must now choose differently (as in
                            // CR 732.3). The engine never picks another action
                            // for it: with objects on the stack the player
                            // passes, so they resolve and it gets priority
                            // back; otherwise it is asked again without the
                            // action, or passes when nothing else is left.
                            let is_alternative = |candidate: &LegalAction| {
                                candidate.kind != ActionKind::PassPriority
                                    && candidate.kind != ActionKind::ProposeLoopShortcut
                                    && candidate.id != selected.id
                                    && !super::proposals::is_refused(&refused_actions, candidate)
                            };
                            let has_alternative = self.state.stack.is_empty()
                                && (request.options.iter().any(is_alternative)
                                    || (actions_unlisted && submits)
                                    || (actions_unlisted
                                        && self
                                            .try_legal_priority_actions(priority_player)?
                                            .iter()
                                            .any(is_alternative)));
                            if has_alternative {
                                self.record_event(
                                    "decisionLoopAvoided",
                                    Some(player_id.clone()),
                                    selected.card_instance_id.clone(),
                                    json!({
                                        "decisionKind": "priority",
                                        "repeatedActionId": selected.id,
                                        "askedAgain": true,
                                        "loopKind": loop_kind,
                                    }),
                                );
                                provider.forget_last_answer(&player_id);
                                refused_actions.insert(loop_action_key(&selected));
                                refused_actions.insert(selected.id);
                                continue;
                            }
                            let replacement = request
                                .options
                                .iter()
                                .find(|candidate| candidate.kind == ActionKind::PassPriority)
                                .cloned();
                            if let Some(replacement) = replacement {
                                provider.replace_last_answer(&replacement);
                                self.record_event(
                                    "decisionLoopAvoided",
                                    Some(player_id.clone()),
                                    selected.card_instance_id.clone(),
                                    json!({
                                        "decisionKind": "priority",
                                        "repeatedActionId": selected.id,
                                        "replacementActionId": replacement.id,
                                        "loopKind": loop_kind,
                                    }),
                                );
                                replacement
                            } else {
                                selected
                            }
                        } else {
                            selected
                        };
                        actions_chosen_by_state
                            .entry(loop_key)
                            .or_default()
                            .insert(selected.id.clone());
                        selected
                    }
                };
                action
            };

            if action.kind == ActionKind::PassPriority {
                refused_actions.clear();
                failed_actions = 0;
                passes.note_pass(&self.state, priority_player);
                consecutive_passes += 1;
                self.record_event("priorityPassed", Some(action.player_id), None, json!({}));
                if consecutive_passes == self.live_player_count() {
                    if self.state.stack.is_empty() {
                        self.state.priority_player = None;
                        return Ok(());
                    }
                    let branching_before = self.branching_decision_sequence.get();
                    automatic_resolution_states.insert(self.loop_state_fingerprint());
                    passes.note_resolution(&self.state);
                    self.resolve_top_stack(provider)?;
                    state_changed = true;
                    if self.branching_decision_sequence.get() != branching_before {
                        automatic_resolution_states.clear();
                    } else if !automatic_resolution_states.insert(self.loop_state_fingerprint()) {
                        self.end_game_as_draw(GameEndReason::MandatoryLoop);
                        return Ok(());
                    }
                    consecutive_passes = 0;
                    priority_player = self.first_live_player_from(self.state.active_player);
                } else {
                    priority_player = self.next_live_player_index(priority_player);
                }
                continue;
            }

            passes.end();
            self.flush_stack_passes(passes);
            if !self.carry_out_priority_action(&action, provider)? {
                failed_actions += 1;
                if let Some(history) =
                    loop_resource_history.get_mut(&(action.player_id.clone(), action.id.clone()))
                {
                    history.pop();
                }
                for chosen in actions_chosen_by_state.values_mut() {
                    chosen.remove(&action.id);
                }
                refused_actions.insert(loop_action_key(&action));
                refused_actions.insert(action.id);
                continue;
            }
            state_changed = true;
            refused_actions.clear();
            failed_actions = 0;
            automatic_resolution_states.clear();
            let action_count = action_occurrences.entry(action.id.clone()).or_default();
            *action_count += 1;
            if *action_count >= 2 && !provider.replay_active() {
                let fingerprint = self.priority_state_fingerprint();
                let occurrences = repeated_states.entry(fingerprint).or_default();
                *occurrences += 1;
                if *occurrences >= MAX_REPEATED_PRIORITY_STATES {
                    self.record_event(
                        "priorityLoopTerminated",
                        Some(action.player_id.clone()),
                        action.card_instance_id.clone(),
                        json!({
                            "actionId": action.id,
                            "reason": "repeatedState",
                        }),
                    );
                    consecutive_passes = 1;
                    priority_player = self.next_live_player_index(priority_player);
                    continue;
                }
            }
            consecutive_passes = 0;
            nonpass_action_taken = true;
            priority_player = self.first_live_player_from(priority_player);
        }
        self.force_end_turn = true;
        self.state.priority_player = None;
        self.record_event(
            "decisionLoopTurnEndRequested",
            self.state
                .players
                .get(priority_player)
                .map(|player| player.id.clone()),
            None,
            json!({
                "elapsedMs": started.elapsed().as_millis(),
                "reason": "priorityActionSafetyLimit",
            }),
        );
        Ok(())
    }

    /// The loop shortcut this decision may propose, if the game loops.
    fn offered_loop_shortcut(
        &self,
        provider: &mut LoopProtocol<'_>,
        player_id: &str,
        replay_stopped_here: bool,
        loop_iteration_allowances: &BTreeMap<(String, String), usize>,
        action_number: usize,
    ) -> Option<LegalAction> {
        // A replay that stopped at this decision leaves it as the asked
        // decision it would have been, without a checkpoint.
        if provider.replay_active()
            || replay_stopped_here
            || !provider.mark_checkpoint(&self.state, player_id, self.loop_delta_snapshot())
        {
            return None;
        }
        // Piling up an action is repeating it: the offer cannot exceed the
        // repeats the player named.
        let repeats_left = provider
            .offer()
            .and_then(LoopOffer::held_action_ids)
            .into_iter()
            .flatten()
            .filter_map(|action_id| {
                loop_iteration_allowances.get(&(player_id.to_string(), action_id.to_string()))
            })
            .min()
            .copied();
        if let Some(repeats) = repeats_left {
            provider.limit_offer(i32::try_from(repeats).unwrap_or(i32::MAX));
        }
        provider
            .offer()
            .map(|offer| self.loop_shortcut_offer_action(offer, action_number))
    }

    pub(in crate::engine) fn priority_state_fingerprint(&self) -> u64 {
        self.state_fingerprint(true)
    }

    fn loop_state_fingerprint(&self) -> u64 {
        self.state_fingerprint(false)
    }

    fn priority_action_has_renewable_cost(&self, action: &LegalAction) -> bool {
        if action.kind != ActionKind::CastSpell
            || action
                .decisions
                .get("castSourceZone")
                .and_then(Value::as_str)
                != Some("hand")
            || !action.payment_sources.is_empty()
            || action
                .decisions
                .get("manaPayment")
                .and_then(Value::as_array)
                .is_some_and(|payments| payments.iter().any(spends_something))
            || action
                .decisions
                .get("manaPoolPayment")
                .and_then(Value::as_array)
                .is_some_and(|payments| !payments.is_empty())
            || action
                .decisions
                .get("castingLifePayment")
                .and_then(Value::as_i64)
                .is_some_and(|amount| amount > 0)
            || action
                .decisions
                .get("useAlternativePlayerCounterCost")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            || action.decisions.contains_key("assistPlayerId")
            || action.decisions.contains_key("staticCastingSacrifice")
            || action.decisions.contains_key("staticCastingCounterRemoval")
            || action
                .decisions
                .get(DELVE_CARDS)
                .and_then(Value::as_array)
                .is_some_and(|cards| !cards.is_empty())
            || declared_payment_count(&action.decisions, DELVE_CARDS).is_some_and(|count| count > 0)
            || action
                .decisions
                .get("historicExileCost")
                .and_then(Value::as_array)
                .is_some_and(|cards| !cards.is_empty())
        {
            return false;
        }

        let Some(card) = action
            .card_instance_id
            .as_deref()
            .and_then(|instance_id| self.card_outside_battlefield(instance_id))
            .map(|card| &card.definition)
        else {
            return false;
        };

        self.casting_sacrifice_cost_targets(card, &action.player_id, &action.decisions)
            .is_empty()
            && self
                .casting_discard_cost_targets(card, &action.player_id, &action.decisions)
                .is_empty()
            && self
                .casting_put_counter_costs(card, &action.player_id, &action.decisions)
                .is_empty()
            && Self::escalate_cost_target_ids(card, &action.decisions).is_empty()
            && self.splice_cost_target_ids(action).is_empty()
    }

    /// The resources a repeated action of `player_id` is compared by. A stack
    /// of only its own objects is left out: letting some of them resolve
    /// without any other change does not make its next repeat a new action.
    fn loop_resource_snapshot(&self, player_id: &str) -> LoopResourceSnapshot {
        fn add_resource(resources: &mut BTreeMap<String, i64>, key: String, amount: i64) {
            *resources.entry(key).or_default() += amount;
        }

        fn card_group_key(zone: &str, card: &CardInstance) -> String {
            // Equivalent objects are grouped by characteristics and status. A
            // per-object incarnation marker is identity, not a resource, so
            // it must not make otherwise identical loop states distinct.
            let flags = card
                .flags
                .iter()
                .filter(|(flag, _)| !flag.starts_with(zone_change_triggers::TRACKED_ZONE_PREFIX))
                .collect::<BTreeMap<_, _>>();
            format!(
                "{zone}|{}|{}|{}|{}|{}|{}",
                card.definition.id,
                card.definition.name,
                card.definition.type_line,
                card.owner,
                card.controller,
                serde_json::to_string(&flags).unwrap_or_default(),
            )
        }

        let mut context = DefaultHasher::new();
        self.state.turn_number.hash(&mut context);
        self.state.active_player.hash(&mut context);
        format!("{:?}", self.state.status).hash(&mut context);
        format!("{:?}", self.state.step).hash(&mut context);
        serde_json::to_string(&self.state.combat)
            .unwrap_or_default()
            .hash(&mut context);
        serde_json::to_string(&self.state.permissions)
            .unwrap_or_default()
            .hash(&mut context);
        // Damage shields wait for damage and only add up: they are a
        // resource, not a different position.
        let (shields, modifiers) = self
            .state
            .rule_modifiers
            .iter()
            .partition::<Vec<_>, _>(|modifier| is_damage_shield(modifier));
        serde_json::to_string(&modifiers)
            .unwrap_or_default()
            .hash(&mut context);
        serde_json::to_string(&self.state.outcome)
            .unwrap_or_default()
            .hash(&mut context);

        let mut resources = BTreeMap::new();
        for shield in shields {
            let mut shield = shield.clone();
            if let Some(fields) = shield.as_object_mut() {
                fields.remove("shieldId");
            }
            add_resource(&mut resources, format!("shield|{shield}"), 1);
        }
        for player in &self.state.players {
            player.id.hash(&mut context);
            player.has_lost.hash(&mut context);
            player.max_hand_size.hash(&mut context);
            player
                .library
                .iter()
                .map(|card| card.definition.id.as_str())
                .collect::<Vec<_>>()
                .hash(&mut context);

            resources.insert(format!("player|{}|life", player.id), i64::from(player.life));
            resources.insert(
                format!("player|{}|landPlays", player.id),
                i64::from(player.land_plays_remaining),
            );
            for (counter, count) in &player.counters {
                resources.insert(
                    format!("player|{}|counter|{counter}", player.id),
                    i64::from(*count),
                );
            }
            for mana in &player.mana_pool {
                add_resource(
                    &mut resources,
                    format!(
                        "player|{}|mana|{}|{}",
                        player.id,
                        mana.symbol,
                        mana.spend_restriction
                            .as_ref()
                            .map(Value::to_string)
                            .unwrap_or_default(),
                    ),
                    1,
                );
            }
            for damage in &player.commander_damage {
                resources.insert(
                    format!(
                        "player|{}|commanderDamage|{}|{}",
                        player.id, damage.commander_id, damage.owner_id
                    ),
                    -i64::from(damage.amount),
                );
            }
            for (zone_name, zone) in [
                ("library", &player.library),
                ("hand", &player.hand),
                ("graveyard", &player.graveyard),
                ("exile", &player.exile),
                ("sideboard", &player.sideboard),
                ("command", &player.command_zone),
            ] {
                for card in zone {
                    add_resource(
                        &mut resources,
                        card_group_key(&format!("player|{}|{zone_name}", player.id), card),
                        1,
                    );
                }
            }
            for card in &player.battlefield {
                let base = format!(
                    "{}|tapped:{}|sick:{}|attached:{}|protected:{}",
                    card_group_key(&format!("player|{}|battlefield", player.id), card),
                    card.tapped,
                    card.summoning_sick,
                    card.attached_to.is_some(),
                    card.battle_protector.is_some(),
                );
                add_resource(&mut resources, format!("{base}|count"), 1);
                add_resource(
                    &mut resources,
                    format!("{base}|damageCapacity"),
                    -i64::from(card.damage_marked),
                );
                add_resource(
                    &mut resources,
                    format!("{base}|powerModifier"),
                    i64::from(card.power_modifier),
                );
                add_resource(
                    &mut resources,
                    format!("{base}|toughnessModifier"),
                    i64::from(card.toughness_modifier),
                );
                for (counter, count) in &card.counters {
                    add_resource(
                        &mut resources,
                        format!("{base}|counter|{counter}"),
                        i64::from(*count),
                    );
                }
            }
        }
        for commander in &self.state.commanders {
            commander.card_instance_id.hash(&mut context);
            commander.owner_id.hash(&mut context);
            resources.insert(
                format!("commander|{}|castCapacity", commander.card_instance_id),
                -i64::from(commander.casts_from_command_zone),
            );
        }
        let only_own_objects = self
            .state
            .stack
            .iter()
            .all(|object| object.controller == player_id);
        for object in self.state.stack.iter().filter(|_| !only_own_objects) {
            add_resource(
                &mut resources,
                format!(
                    "stack|{}|{}|{}|{}|{}",
                    object.controller,
                    object.card.definition.id,
                    object.ability_kind.as_deref().unwrap_or_default(),
                    object
                        .ability_rule
                        .as_ref()
                        .map(Value::to_string)
                        .unwrap_or_default(),
                    serde_json::to_string(&object.decisions).unwrap_or_default(),
                ),
                1,
            );
        }

        LoopResourceSnapshot {
            context_fingerprint: context.finish(),
            resources,
        }
    }

    fn state_fingerprint(&self, include_stack_ids: bool) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.state.turn_number.hash(&mut hasher);
        self.state.active_player.hash(&mut hasher);
        format!("{:?}", self.state.status).hash(&mut hasher);
        format!("{:?}", self.state.step).hash(&mut hasher);
        for player in &self.state.players {
            player.id.hash(&mut hasher);
            player.life.hash(&mut hasher);
            player.has_lost.hash(&mut hasher);
            player.land_plays_remaining.hash(&mut hasher);
            player.max_hand_size.hash(&mut hasher);
            for zone in [
                &player.library,
                &player.hand,
                &player.graveyard,
                &player.exile,
                &player.sideboard,
                &player.command_zone,
            ] {
                zone.len().hash(&mut hasher);
                for card in zone {
                    card.instance_id.hash(&mut hasher);
                    card.flags.iter().for_each(|entry| entry.hash(&mut hasher));
                }
            }
            for card in &player.battlefield {
                card.instance_id.hash(&mut hasher);
                card.controller.hash(&mut hasher);
                card.tapped.hash(&mut hasher);
                card.summoning_sick.hash(&mut hasher);
                card.damage_marked.hash(&mut hasher);
                card.power_modifier.hash(&mut hasher);
                card.toughness_modifier.hash(&mut hasher);
                card.counters
                    .iter()
                    .for_each(|entry| entry.hash(&mut hasher));
                card.flags.iter().for_each(|entry| entry.hash(&mut hasher));
                card.battle_protector.hash(&mut hasher);
                card.attached_to.hash(&mut hasher);
                card.definition.name.hash(&mut hasher);
                card.definition.type_line.hash(&mut hasher);
                card.definition.power.hash(&mut hasher);
                card.definition.toughness.hash(&mut hasher);
            }
            for damage in &player.commander_damage {
                damage.commander_id.hash(&mut hasher);
                damage.owner_id.hash(&mut hasher);
                damage.controller_id.hash(&mut hasher);
                damage.amount.hash(&mut hasher);
            }
            for mana in &player.mana_pool {
                mana.symbol.hash(&mut hasher);
                mana.spend_restriction
                    .as_ref()
                    .map(Value::to_string)
                    .hash(&mut hasher);
            }
            player
                .counters
                .iter()
                .for_each(|entry| entry.hash(&mut hasher));
        }
        for commander in &self.state.commanders {
            commander.card_instance_id.hash(&mut hasher);
            commander.owner_id.hash(&mut hasher);
            commander.casts_from_command_zone.hash(&mut hasher);
        }
        for object in &self.state.stack {
            if include_stack_ids {
                object.id.hash(&mut hasher);
            }
            object.controller.hash(&mut hasher);
            object.card.instance_id.hash(&mut hasher);
            object.cant_be_countered.hash(&mut hasher);
            object.exile_on_leave_stack.hash(&mut hasher);
            object.ability_kind.hash(&mut hasher);
            object
                .ability_rule
                .as_ref()
                .map(Value::to_string)
                .hash(&mut hasher);
            object
                .decisions
                .iter()
                .for_each(|(key, value)| (key, value.to_string()).hash(&mut hasher));
            format!("{:?}", object.targets).hash(&mut hasher);
        }
        format!("{:?}", self.state.combat).hash(&mut hasher);
        serde_json::to_string(&self.state.permissions)
            .unwrap_or_default()
            .hash(&mut hasher);
        serde_json::to_string(&self.state.rule_modifiers)
            .unwrap_or_default()
            .hash(&mut hasher);
        serde_json::to_string(&self.state.outcome)
            .unwrap_or_default()
            .hash(&mut hasher);
        hasher.finish()
    }

    fn end_game_as_draw(&mut self, reason: GameEndReason) {
        if self.state.outcome.is_some() {
            return;
        }
        self.record_event("gameDraw", None, None, json!({ "reason": reason }));
        self.state.status = GameStatus::Completed;
        self.state.priority_player = None;
        self.state.outcome = Some(GameOutcome {
            winner: None,
            losers: Vec::new(),
            reason,
            turn_number: self.state.turn_number,
        });
    }
}

/// Whether an entry of `manaPayment` is a cost. The metadata only tells how
/// the payment is made, and a free cast has one too while its player has
/// mana sources, unless it names mana taken from the pool.
fn spends_something(entry: &Value) -> bool {
    value_kind(entry) != Some("manaPaymentMetadata")
        || entry
            .get("manaPoolSymbols")
            .and_then(Value::as_array)
            .is_some_and(|symbols| !symbols.is_empty())
}
