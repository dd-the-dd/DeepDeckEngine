//! Legal priority actions.

mod activations;
mod hand_casts;
mod permanent_activations;
mod playable;
mod special_actions;
mod spells;

#[cfg(test)]
#[path = "perf_tests.rs"]
mod perf_tests;
#[cfg(test)]
#[path = "playable_tests.rs"]
mod playable_tests;
#[cfg(test)]
#[path = "proposal_tests.rs"]
mod proposal_tests;
#[cfg(test)]
#[path = "submission_tests.rs"]
mod submission_tests;

use super::super::*;

/// Per-sub-step timing of one legal-priority computation, printed to stderr
/// when `DEEPDECK_LEGAL_PRIORITY_PROFILE` is set.
struct LegalPriorityProfile {
    steps: Option<Vec<(&'static str, Duration)>>,
}

fn legal_priority_profile_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("DEEPDECK_LEGAL_PRIORITY_PROFILE").is_some())
}

/// Times one spell-cast candidate (card and zone) when profiling is enabled.
struct LegalPriorityCardTimer<'a> {
    started: Option<(Instant, &'a str, &'a str)>,
}

impl<'a> LegalPriorityCardTimer<'a> {
    fn start(card: &'a str, zone: &'a str) -> Self {
        Self {
            started: legal_priority_profile_enabled().then(|| (Instant::now(), card, zone)),
        }
    }
}

thread_local! {
    static CARD_PHASES: std::cell::RefCell<BTreeMap<&'static str, (u32, Duration)>> =
        const { std::cell::RefCell::new(BTreeMap::new()) };
}

/// Times one phase of a spell-cast candidate when profiling is enabled; the
/// enclosing `LegalPriorityCardTimer` prints the accumulated phases.
fn legal_priority_phase<T>(name: &'static str, run: impl FnOnce() -> T) -> T {
    if !legal_priority_profile_enabled() {
        return run();
    }
    let started = Instant::now();
    let value = run();
    let elapsed = started.elapsed();
    CARD_PHASES.with(|phases| {
        let mut phases = phases.borrow_mut();
        let entry = phases.entry(name).or_default();
        entry.0 += 1;
        entry.1 += elapsed;
    });
    value
}

impl Drop for LegalPriorityCardTimer<'_> {
    fn drop(&mut self) {
        if let Some((started, card, zone)) = self.started {
            let elapsed = started.elapsed();
            let phases = CARD_PHASES.with(|phases| std::mem::take(&mut *phases.borrow_mut()));
            if elapsed.as_micros() >= 1000 {
                let phases = phases
                    .iter()
                    .map(|(name, (count, duration))| {
                        format!("{name}={count}x{:.1}", duration.as_secs_f64() * 1000.0)
                    })
                    .collect::<Vec<_>>();
                eprintln!(
                    "[legal-priority-profile] spellCast card={card:?} zone={zone} ms={:.1} {}",
                    elapsed.as_secs_f64() * 1000.0,
                    phases.join(" ")
                );
            }
        }
    }
}

impl LegalPriorityProfile {
    fn from_env() -> Self {
        Self {
            steps: legal_priority_profile_enabled().then(Vec::new),
        }
    }

    fn time<T>(&mut self, name: &'static str, run: impl FnOnce() -> T) -> T {
        let Some(steps) = self.steps.as_mut() else {
            return run();
        };
        let started = Instant::now();
        let value = run();
        steps.push((name, started.elapsed()));
        value
    }

    fn report(&self, elapsed: Duration, options: usize) {
        if let Some(steps) = &self.steps {
            let parts = steps
                .iter()
                .filter(|(_, duration)| duration.as_micros() >= 100)
                .map(|(name, duration)| format!("{name}={:.1}", duration.as_secs_f64() * 1000.0))
                .collect::<Vec<_>>();
            eprintln!(
                "[legal-priority-profile] totalMs={:.1} options={options} {}",
                elapsed.as_secs_f64() * 1000.0,
                parts.join(" ")
            );
        }
    }
}

#[cfg(test)]
thread_local! {
    static FULL_LEGAL_PRIORITY_COMPUTATIONS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

/// How many unscoped legal-priority computations this thread has run.
#[cfg(test)]
pub(in crate::engine) fn full_legal_priority_computations() -> usize {
    FULL_LEGAL_PRIORITY_COMPUTATIONS.with(std::cell::Cell::get)
}

impl GameEngine {
    /// What discovery learns about the current state (how each cost is paid):
    /// the questions of one priority decision share it, as the state does not
    /// change between them.
    pub(in crate::engine) fn discovery(&self) -> mana_discovery_session::ManaDiscoverySession<'_> {
        mana_discovery_session::ManaDiscoverySession::new(self)
    }

    pub(in crate::engine) fn try_legal_priority_actions(
        &self,
        player_index: usize,
    ) -> Result<Vec<LegalAction>, EngineError> {
        Ok(self
            .legal_priority_actions_in_scope(&self.discovery(), player_index, None, None)?
            .0)
    }

    /// The legal priority actions of `player_index` whose source object is
    /// `source`: exactly the actions of `try_legal_priority_actions` with
    /// that `card_instance_id`, without generating the other sources'
    /// actions. Validates one chosen action (its card, route, targets and
    /// payment) against the current game.
    pub(in crate::engine) fn legal_priority_actions_of_source(
        &self,
        player_index: usize,
        source: &str,
    ) -> Result<Vec<LegalAction>, EngineError> {
        self.discovered_actions_of_source(&self.discovery(), player_index, source)
    }

    /// `legal_priority_actions_of_source` with a shared discovery.
    pub(in crate::engine) fn discovered_actions_of_source(
        &self,
        discovery: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        source: &str,
    ) -> Result<Vec<LegalAction>, EngineError> {
        let _frame = self.known_object(source).map(|card| {
            let open = ActionSelection::default();
            action_selection_frame::ActionSelectionFrame::enter(self, card, &open, false, false)
        });
        Ok(self
            .legal_priority_actions_in_scope(discovery, player_index, Some(source), None)?
            .0)
    }

    /// The legal priority actions of `source` that agree with what the player
    /// stated about them, without building the others. With `first`, only the
    /// first one: the proof that the statement is legal. Each action is named
    /// after the statement, which chose it, not after its place in a list.
    pub(in crate::engine) fn legal_priority_actions_agreeing(
        &self,
        player_index: usize,
        source: &str,
        selection: &ActionSelection,
        first: bool,
    ) -> Result<Vec<LegalAction>, EngineError> {
        self.discovered_actions_agreeing(&self.discovery(), player_index, source, selection, first)
    }

    /// `legal_priority_actions_agreeing` with a shared discovery.
    pub(in crate::engine) fn discovered_actions_agreeing(
        &self,
        discovery: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        source: &str,
        selection: &ActionSelection,
        first: bool,
    ) -> Result<Vec<LegalAction>, EngineError> {
        // Unknown and hidden objects alike have no action.
        let Some(card) = self.known_object(source) else {
            return Ok(Vec::new());
        };
        let agrees = |action: &LegalAction| {
            action.card_instance_id.as_deref() == Some(source) && selection.agrees_with(action)
        };
        let wanted = first.then_some(&agrees as &dyn Fn(&LegalAction) -> bool);
        // The first proof is looked for at the lowest numbers, then at all.
        let mut lowest = first;
        let mut actions = loop {
            let frame = action_selection_frame::ActionSelectionFrame::enter(
                self, card, selection, first, lowest,
            );
            let generated =
                self.legal_priority_actions_in_scope(discovery, player_index, Some(source), wanted);
            let untried = frame.untried();
            drop(frame);
            let (mut actions, _) = generated?;
            actions.retain(&agrees);
            if !actions.is_empty() || untried.is_empty() {
                break actions;
            }
            lowest = false;
        };
        if first {
            actions.truncate(1);
        }
        if !selection.is_empty() {
            let statement = selection.digest();
            for action in &mut actions {
                action.id = format!("{}~{statement:016x}", action.id);
            }
        }
        Ok(actions)
    }

    /// Why no action of `source` agrees with `selection`: the first statement
    /// without which one would.
    pub(in crate::engine) fn selection_refusal(
        &self,
        discovery: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        source: &str,
        selection: &ActionSelection,
    ) -> Result<ProposalRefusal, EngineError> {
        let playable = |selection: &ActionSelection| {
            self.discovered_actions_agreeing(discovery, player_index, source, selection, true)
                .map(|actions| !actions.is_empty())
        };
        if selection.is_empty() || !playable(&ActionSelection::default())? {
            return Ok(ProposalRefusal::NoLegalAction);
        }
        for (refusal, relaxed) in [
            (ProposalRefusal::IllegalTargets, selection.without_targets()),
            (ProposalRefusal::IllegalNumber, selection.without_numbers()),
            (ProposalRefusal::IllegalModes, selection.without_modes()),
        ] {
            if relaxed != *selection && playable(&relaxed)? {
                return Ok(refusal);
            }
        }
        Ok(ProposalRefusal::IllegalChoice)
    }

    /// Whether the player can do anything besides passing and making mana. It
    /// stops at the first proof.
    pub(in crate::engine) fn has_priority_action(
        &self,
        discovery: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
    ) -> Result<bool, EngineError> {
        let acts = |action: &LegalAction| {
            action.kind != ActionKind::PassPriority
                && !action_selection_frame::is_mana_ability(action)
        };
        for lowest in [true, false] {
            let frame = action_selection_frame::ActionSelectionFrame::enter_any(self, lowest);
            let generated =
                self.legal_priority_actions_in_scope(discovery, player_index, None, Some(&acts));
            let untried = frame.untried();
            drop(frame);
            let (actions, stopped) = generated?;
            if actions.iter().any(acts) {
                return Ok(true);
            }
            if stopped {
                break; // Found, then removed (split second, phasing).
            }
            if untried.is_empty() {
                return Ok(false);
            }
        }
        Ok(self
            .try_legal_priority_actions(player_index)?
            .iter()
            .any(acts))
    }

    fn known_object(&self, source: &str) -> Option<&CardInstance> {
        self.permanent_position(source)
            .map(|(player, card)| &self.state.players[player].battlefield[card])
            .or_else(|| self.card_outside_battlefield(source))
    }

    /// The legal priority actions of `player_index`, unless one satisfying
    /// `wanted` is found first: then the generation stops after the group of
    /// actions it belongs to, and the actions generated so far are returned
    /// with `true`. With `false`, the list is complete.
    pub(in crate::engine) fn legal_priority_actions_until(
        &self,
        player_index: usize,
        wanted: &dyn Fn(&LegalAction) -> bool,
    ) -> Result<(Vec<LegalAction>, bool), EngineError> {
        self.legal_priority_actions_in_scope(&self.discovery(), player_index, None, Some(wanted))
    }

    /// The pass option of `player_index`'s priority decision.
    pub(in crate::engine) fn pass_priority_action(&self, player_index: usize) -> LegalAction {
        let player = &self.state.players[player_index];
        LegalAction {
            id: format!("pass:{}:{}", player.id, self.state.events.len()),
            kind: ActionKind::PassPriority,
            player_id: player.id.clone(),
            label: "Pass priority".to_string(),
            card_instance_id: None,
            payment_sources: Vec::new(),
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
            target_order: Vec::new(),
            attacker_id: None,
            blocker_id: None,
        }
    }

    fn legal_priority_actions_in_scope(
        &self,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        scope: Option<&str>,
        wanted: Option<&dyn Fn(&LegalAction) -> bool>,
    ) -> Result<(Vec<LegalAction>, bool), EngineError> {
        #[cfg(test)]
        if scope.is_none() && wanted.is_none() {
            FULL_LEGAL_PRIORITY_COMPUTATIONS.with(|count| count.set(count.get() + 1));
        }
        let admitted = |card: &CardInstance| scope.is_none_or(|source| card.instance_id == source);
        // Generators that only produce actions of battlefield permanents are
        // skipped when the scope is a card in another zone.
        let battlefield_scope =
            scope.is_none_or(|source| self.permanent_position(source).is_some());
        self.state
            .players
            .get(player_index)
            .ok_or_else(|| EngineError::new("invalid legal-action player index"))?;
        let _source_numeric_frame = cost_query::SourceNumericFrame::enter(self);
        let _target_candidate_frame = targeting::TargetCandidateFrame::enter(self);
        let _static_modifier_frame = statics::StaticModifierFrame::enter(self);
        let mut profile = LegalPriorityProfile::from_env();
        let started = Instant::now();
        let player = &self.state.players[player_index];
        let mut actions = Vec::new();
        let mut card_sources = player
            .hand
            .iter()
            .filter(|card| admitted(card))
            .map(|card| (card, "hand"))
            .collect::<Vec<_>>();
        let mut seen_sources = player
            .hand
            .iter()
            .map(|card| card.instance_id.clone())
            .collect::<BTreeSet<_>>();
        let was_discarded_this_turn = |card: &CardInstance| {
            self.state.events.iter().any(|event| {
                event.turn_number == self.state.turn_number
                    && event.kind == "cardDiscarded"
                    && event.player_id.as_deref() == Some(player.id.as_str())
                    && event.card_instance_id.as_deref() == Some(card.instance_id.as_str())
            })
        };
        let has_mayhem = |card: &CardInstance| mayhem_ability(&card.definition).is_some();
        // One enumeration of casting sources (casting_permission_modes.rs):
        // each candidate is admitted by its route, from the zone it is in.
        let permission_named = self
            .state
            .permissions
            .iter()
            .filter_map(|permission| permission["cardInstanceId"].as_str())
            .filter_map(|instance_id| {
                let zone = self.card_outside_battlefield_zone(instance_id)?;
                Some((self.card_outside_battlefield(instance_id)?, zone))
            });
        // CR 400.11a: the cards a player owns outside the game are played
        // only through a zone permission over them.
        let outside_game_permitted = self.state.permissions.iter().any(|permission| {
            value_kind(permission) == Some(casting_permission_modes::ZONE_PLAY_PERMISSION)
                && permission["sourceZone"].as_str() == Some("outsideGame")
                && permission["playerId"].as_str() == Some(player.id.as_str())
        });
        let outside_game = player
            .sideboard
            .iter()
            .filter(|_| outside_game_permitted)
            .map(|card| (card, "outsideGame"));
        let candidates = player
            .command_zone
            .iter()
            .map(|card| (card, "commandZone"))
            .chain(player.graveyard.iter().map(|card| (card, "graveyard")))
            .chain(player.exile.iter().map(|card| (card, "exile")))
            .chain(player.library.last().map(|card| (card, "library")))
            .chain(
                self.linked_exile_permission_cards(&player.id)
                    .into_iter()
                    .map(|card| (card, "exile")),
            )
            .chain(outside_game)
            .chain(permission_named)
            .filter(|(card, _)| admitted(card))
            .collect::<Vec<_>>();
        profile.time("casting_source_routes", || {
            for (card, zone) in candidates {
                if !seen_sources.contains(&card.instance_id)
                    && self.casting_route(player, card, zone, false).is_some()
                {
                    seen_sources.insert(card.instance_id.clone());
                    card_sources.push((card, zone));
                }
            }
        });
        let active_main = player_index == self.state.active_player
            && matches!(
                self.state.step,
                GameStep::PrecombatMain | GameStep::PostcombatMain
            );
        let found =
            |actions: &[LegalAction]| wanted.is_some_and(|wanted| actions.iter().any(wanted));
        profile.time("push_companion_actions", || {
            self.push_companion_actions(session, player_index, player, active_main, &mut actions)
        })?;
        profile.time("push_planar_die_actions", || {
            self.push_planar_die_actions(session, player_index, player, &mut actions)
        })?;
        profile.time("push_land_play_actions", || {
            self.push_land_play_actions(
                player,
                active_main,
                &card_sources,
                &was_discarded_this_turn,
                &has_mayhem,
                &mut actions,
            )
        })?;

        if found(&actions) {
            let actions = self.finish_legal_priority_actions(
                player_index,
                scope,
                actions,
                &mut profile,
                started,
            );
            return Ok((actions, true));
        }
        profile.time("push_spell_cast_actions", || {
            self.push_spell_cast_actions(
                session,
                player_index,
                player,
                active_main,
                &card_sources,
                &was_discarded_this_turn,
                &has_mayhem,
                scope,
                &mut actions,
            )
        })?;
        if found(&actions) {
            let actions = self.finish_legal_priority_actions(
                player_index,
                scope,
                actions,
                &mut profile,
                started,
            );
            return Ok((actions, true));
        }
        profile.time(
            "alternative_casts_and_hand_keywords",
            || -> Result<(), EngineError> {
                if !self.spell_casting_prohibited(&player.id) {
                    self.push_prototype_cast_actions(
                        session,
                        player_index,
                        player,
                        active_main,
                        &mut actions,
                    )?;
                    self.push_face_down_cast_actions(
                        session,
                        player_index,
                        player,
                        active_main,
                        &mut actions,
                    )?;
                    self.push_blitz_cast_actions(
                        session,
                        player_index,
                        player,
                        active_main,
                        &mut actions,
                    )?;
                    self.push_dash_cast_actions(
                        session,
                        player_index,
                        player,
                        active_main,
                        &mut actions,
                    )?;
                    self.push_warp_cast_actions(
                        session,
                        player_index,
                        player,
                        active_main,
                        &mut actions,
                    )?;
                }
                for card in player.hand.iter().filter(|card| admitted(card)) {
                    if self.player_activations_prohibited(&player.id) {
                        continue;
                    }
                    self.push_foretell_actions(session, player_index, player, card, &mut actions)?;
                    self.push_suspend_actions(
                        session,
                        player_index,
                        player,
                        active_main,
                        card,
                        &mut actions,
                    )?;
                    self.push_plot_actions(
                        session,
                        player_index,
                        player,
                        active_main,
                        card,
                        &mut actions,
                    )?;
                    self.push_cycling_actions(session, player_index, player, card, &mut actions)?;
                    self.push_typed_cycling_actions(
                        session,
                        player_index,
                        player,
                        card,
                        &mut actions,
                    )?;
                }
                Ok(())
            },
        )?;
        if found(&actions) {
            let actions = self.finish_legal_priority_actions(
                player_index,
                scope,
                actions,
                &mut profile,
                started,
            );
            return Ok((actions, true));
        }
        profile.time("push_off_battlefield_activation_actions", || {
            self.push_off_battlefield_activation_actions(
                session,
                player_index,
                player,
                &mut actions,
            )
        })?;
        if found(&actions) {
            let actions = self.finish_legal_priority_actions(
                player_index,
                scope,
                actions,
                &mut profile,
                started,
            );
            return Ok((actions, true));
        }
        if battlefield_scope {
            profile.time("push_equip_actions", || {
                self.push_equip_actions(session, player_index, player, active_main, &mut actions)
            })?;
            profile.time("push_room_unlock_actions", || {
                self.push_room_unlock_actions(
                    session,
                    player_index,
                    player,
                    active_main,
                    &mut actions,
                )
            })?;
            profile.time("push_splinter_twin_actions", || {
                self.push_splinter_twin_actions(player, &mut actions)
            })?;
            profile.time("push_dragon_throne_actions", || {
                self.push_dragon_throne_actions(session, player_index, player, &mut actions)
            })?;
            profile.time("push_turn_face_up_actions", || {
                self.push_turn_face_up_actions(session, player_index, player, &mut actions)
            })?;
            let mana_actions = profile.time("mana_activation_actions", || {
                session.mana_activation_actions(player_index)
            })?;
            actions.extend(mana_actions);
            profile.time("push_permanent_activation_actions", || {
                self.push_permanent_activation_actions(session, player_index, player, &mut actions)
            })?;
        }
        if found(&actions) {
            let actions = self.finish_legal_priority_actions(
                player_index,
                scope,
                actions,
                &mut profile,
                started,
            );
            return Ok((actions, true));
        }
        profile.time("push_life_for_mana_actions", || {
            self.push_life_for_mana_actions(player, &mut actions)
        })?;
        let actions =
            self.finish_legal_priority_actions(player_index, scope, actions, &mut profile, started);
        Ok((actions, false))
    }

    /// Adds the pass option and applies the rules that remove options
    /// (split second, phasing) and the source scope.
    fn finish_legal_priority_actions(
        &self,
        player_index: usize,
        scope: Option<&str>,
        mut actions: Vec<LegalAction>,
        profile: &mut LegalPriorityProfile,
        started: Instant,
    ) -> Vec<LegalAction> {
        let player = &self.state.players[player_index];
        actions.push(self.pass_priority_action(player_index));
        let split_second = profile.time("split_second_check", || {
            self.state.stack.iter().any(|object| {
                stack_object_is_spell(object)
                    && (has_keyword(&object.card.definition, "splitSecond")
                        || self.shared_battlefield_static_modifiers().iter().any(
                            |(source, modifier)| {
                                value_kind(modifier) == Some("grantKeywordToSpells")
                                    && modifier["keyword"].as_str() == Some("splitSecond")
                                    && self.event_player_reference_matches(
                                        &modifier["player"],
                                        source,
                                        &object.controller,
                                    )
                                    && Self::static_card_filter_matches(
                                        source,
                                        &object.card.definition,
                                        &modifier["where"],
                                    )
                            },
                        ))
            })
        });
        if split_second {
            actions.retain(|action| {
                action.kind == ActionKind::PassPriority
                    || (action.kind == ActionKind::ActivateAbility
                        && action.decisions.get("manaAbility") == Some(&Value::Bool(true)))
            });
        }
        // CR 702.26b: phasing keeps the object in its battlefield vector, but
        // it cannot be an action source. Cover all specialized generators too
        // (equip, mana, room, morph, etc.), not only ordinary activated rules.
        let phased_out_sources = self
            .state
            .players
            .iter()
            .flat_map(|candidate| candidate.battlefield.iter())
            .filter(|card| card.flags.get("phasedOut").copied().unwrap_or(false))
            .map(|card| card.instance_id.as_str())
            .collect::<BTreeSet<_>>();
        actions.retain(|action| {
            action
                .card_instance_id
                .as_deref()
                .is_none_or(|source| !phased_out_sources.contains(source))
        });
        if let Some(source) = scope {
            actions.retain(|action| action.card_instance_id.as_deref() == Some(source));
        }
        let elapsed = started.elapsed();
        profile.report(elapsed, actions.len());
        if elapsed >= Duration::from_millis(500) {
            eprintln!(
                "[engine-slow] legal-priority elapsedMs={} turn={} step={:?} player={} hand={} battlefield={} stack={} options={}",
                elapsed.as_millis(),
                self.state.turn_number,
                self.state.step,
                player.id,
                player.hand.len(),
                player.battlefield.len(),
                self.state.stack.len(),
                actions.len(),
            );
        }
        actions
    }
}
