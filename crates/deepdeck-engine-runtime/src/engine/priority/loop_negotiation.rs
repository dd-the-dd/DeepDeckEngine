//! Proposing and answering a loop shortcut (CR 732.2a–732.2c): the looping
//! player names an iteration count, then each other player in turn order
//! accepts it or names a smaller one and chooses where the shortcut stops.

use super::super::*;

/// Number decision of the looping player: how many more iterations.
pub(in crate::engine) const LOOP_SHORTCUT_ITERATIONS_DECISION: &str = "loopShortcutIterations";
/// Number decision of each defending player: how many of them it accepts.
pub(in crate::engine) const LOOP_SHORTCUT_ACCEPTED_DECISION: &str =
    "loopShortcutAcceptedIterations";
/// Option decision of each defending player: the breakpoints it keeps.
pub(in crate::engine) const LOOP_SHORTCUT_BREAKPOINTS_DECISION: &str = "loopShortcutBreakpoints";

/// Whether a rule modifier is a damage prevention or redirection shield.
pub(in crate::engine) fn is_damage_shield(modifier: &Value) -> bool {
    matches!(
        value_kind(modifier),
        Some("damageRedirectionShield" | "damagePreventionShield")
    )
}

impl GameEngine {
    /// A value that changes whenever the engine's random generator is used.
    pub(in crate::engine) fn rng_peek(&self) -> u64 {
        self.rng.clone().next_u64()
    }

    /// The quantities two loop iterations must change by the same amounts.
    pub(in crate::engine) fn loop_delta_snapshot(&self) -> LoopDeltaSnapshot {
        let mut context = DefaultHasher::new();
        self.state.turn_number.hash(&mut context);
        self.state.active_player.hash(&mut context);
        format!("{:?}", self.state.status).hash(&mut context);
        format!("{:?}", self.state.step).hash(&mut context);
        format!("{:?}", self.state.combat).hash(&mut context);
        self.rng_peek().hash(&mut context);

        let mut resources = BTreeMap::<String, i64>::new();
        let mut add = |key: String, amount: i64| *resources.entry(key).or_default() += amount;
        add(STACK_SIZE.to_string(), self.state.stack.len() as i64);
        add(
            "permissions".to_string(),
            self.state.permissions.len() as i64,
        );
        for modifier in &self.state.rule_modifiers {
            let key = if is_damage_shield(modifier) {
                DAMAGE_SHIELDS
            } else {
                "ruleModifiers"
            };
            add(key.to_string(), 1);
        }
        for player in &self.state.players {
            let id = &player.id;
            add(format!("{id}|life"), i64::from(player.life));
            add(format!("{id}|lost"), i64::from(player.has_lost));
            add(
                format!("{id}|landPlays"),
                i64::from(player.land_plays_remaining),
            );
            for (counter, count) in &player.counters {
                add(format!("{id}|counter|{counter}"), i64::from(*count));
            }
            for mana in &player.mana_pool {
                let restriction = mana
                    .spend_restriction
                    .as_ref()
                    .map(Value::to_string)
                    .unwrap_or_default();
                add(format!("{id}|mana|{}|{restriction}", mana.symbol), 1);
            }
            for (zone, cards) in [
                ("library", &player.library),
                ("hand", &player.hand),
                ("graveyard", &player.graveyard),
                ("exile", &player.exile),
                ("sideboard", &player.sideboard),
                ("command", &player.command_zone),
            ] {
                add(format!("{id}|{zone}"), cards.len() as i64);
            }
            for card in &player.battlefield {
                let counters = serde_json::to_string(&card.counters).unwrap_or_default();
                add(
                    format!(
                        "{id}|battlefield|{}|{}|tapped:{}|sick:{}|damage:{}|power:{}|toughness:{}|attached:{}|counters:{counters}",
                        card.definition.id,
                        card.controller,
                        card.tapped,
                        card.summoning_sick,
                        card.damage_marked,
                        card.power_modifier,
                        card.toughness_modifier,
                        card.attached_to.is_some(),
                    ),
                    1,
                );
            }
        }
        LoopDeltaSnapshot {
            context: context.finish(),
            resources,
        }
    }

    /// The priority option proposing to shortcut the detected loop.
    pub(in crate::engine) fn loop_shortcut_offer_action(
        &self,
        offer: &LoopOffer,
        action_number: usize,
    ) -> LegalAction {
        let labels = offer.action_labels();
        let shown = match offer.kind {
            CycleKind::Resolving => "Resolve the stack",
            CycleKind::Piling => "Repeat without resolving",
            CycleKind::EmptyStack | CycleKind::OnStack => "Shortcut the loop",
        };
        LegalAction {
            id: format!(
                "loop-shortcut:propose:{}:{}:{action_number}",
                self.state.turn_number, offer.player_id
            ),
            kind: ActionKind::ProposeLoopShortcut,
            player_id: offer.player_id.clone(),
            label: format!("{shown}: {}", labels.join(" -> ")),
            card_instance_id: None,
            payment_sources: Vec::new(),
            decisions: BTreeMap::from([
                ("loopBody".to_string(), json!(labels)),
                (
                    "loopBodyDecisionCount".to_string(),
                    Value::from(offer.body.len()),
                ),
                ("loopPeriod".to_string(), Value::from(offer.period)),
                ("maximumIterations".to_string(), Value::from(offer.maximum)),
                (
                    "loopMakesProgress".to_string(),
                    Value::Bool(offer.makes_progress),
                ),
                (
                    "loopKind".to_string(),
                    Value::String(offer.kind.name().to_string()),
                ),
            ]),
            targets: BTreeMap::new(),
            target_order: Vec::new(),
            attacker_id: None,
            blocker_id: None,
        }
    }

    /// Runs the proposal chosen by the looping player: its iteration count,
    /// then each other player's answer (CR 732.2b), then starts the replay.
    pub(in crate::engine) fn negotiate_loop_shortcut(
        &mut self,
        protocol: &mut LoopProtocol<'_>,
        looper_index: usize,
        action_number: usize,
    ) -> Result<(), EngineError> {
        let Some(offer) = protocol.take_offer() else {
            return Ok(());
        };
        let turn = self.state.turn_number;
        let looper = self.state.players[looper_index].id.clone();
        let labels = offer.action_labels();
        let proposed = self.choose_number(
            protocol.players_provider(),
            format!("loop-shortcut:iterations:{turn}:{looper}:{action_number}"),
            looper.clone(),
            LOOP_SHORTCUT_ITERATIONS_DECISION.to_string(),
            1,
            offer.maximum,
            format!(
                "Shortcut the loop ({}): how many more times?",
                labels.join(" -> ")
            ),
            None,
        )?;
        let mut accepted = proposed;
        let mut breakpoints = BTreeMap::new();
        let mut responses = Vec::new();
        let mut index = looper_index;
        for _ in 1..self.state.players.len() {
            index = self.next_live_player_index(index);
            if index == looper_index || accepted == 0 {
                break;
            }
            let defender = self.state.players[index].id.clone();
            accepted = self.choose_number(
                protocol.players_provider(),
                format!("loop-shortcut:response:{turn}:{defender}:{action_number}"),
                defender.clone(),
                LOOP_SHORTCUT_ACCEPTED_DECISION.to_string(),
                0,
                accepted,
                format!(
                    "{looper} proposes to repeat {} {accepted} times. How many do you accept?",
                    labels.join(" -> ")
                ),
                None,
            )?;
            let chosen = if accepted > 0 {
                self.choose_loop_breakpoints(protocol.players_provider(), &defender, action_number)?
            } else {
                BTreeSet::new()
            };
            responses.push(json!({
                "playerId": defender,
                "acceptedIterations": accepted,
                "breakpoints": chosen.iter().map(|breakpoint| breakpoint.name()).collect::<Vec<_>>(),
            }));
            breakpoints.insert(defender, chosen);
        }
        let negotiation = json!({
            "proposedIterations": proposed,
            "acceptedIterations": accepted,
            "loopBody": labels,
            "loopPeriod": offer.period,
            "loopKind": offer.kind.name(),
            "responses": responses,
        });
        if accepted <= 0 {
            protocol.restart_recording();
            self.record_event(
                "loopShortcutCompleted",
                Some(looper.clone()),
                None,
                json!({
                    "loopingPlayerId": looper,
                    "requestedIterations": 0,
                    "performedIterations": 0,
                    "stopReason": "shortened",
                    "negotiation": negotiation,
                }),
            );
            return Ok(());
        }
        let rng_peek = self.rng_peek();
        // What is new to a player is told from the options its recorded
        // decisions had. One that submits had none: its options now.
        let mut unlisted = BTreeMap::new();
        for index in 0..self.state.players.len() {
            let player_id = &self.state.players[index].id;
            let watches =
                breakpoints
                    .get(player_id)
                    .is_some_and(|breakpoints: &BTreeSet<LoopBreakpoint>| {
                        breakpoints.contains(&LoopBreakpoint::NewLegalAction)
                    })
                    || (*player_id == looper && offer.only_passes());
            if watches && protocol.submits_priority_actions(player_id) {
                let identities = self
                    .try_legal_priority_actions(index)?
                    .iter()
                    .filter_map(loop_option_identity)
                    .collect::<BTreeSet<_>>();
                unlisted.insert(player_id.clone(), identities);
            }
        }
        protocol.start_replay(
            &self.state,
            offer,
            usize::try_from(accepted).unwrap_or(0),
            &breakpoints,
            &unlisted,
            rng_peek,
            negotiation,
        );
        Ok(())
    }

    /// Asks a defending player which automatic breakpoints to keep. Every
    /// subset is one option, the first one keeping them all.
    fn choose_loop_breakpoints(
        &self,
        provider: &mut dyn DecisionProvider,
        player_id: &str,
        action_number: usize,
    ) -> Result<BTreeSet<LoopBreakpoint>, EngineError> {
        let names = LoopBreakpoint::ALL
            .iter()
            .map(|breakpoint| breakpoint.name().to_string())
            .collect::<Vec<_>>();
        let options = (0..(1_u8 << LoopBreakpoint::ALL.len()))
            .rev()
            .map(|mask| {
                let chosen = LoopBreakpoint::ALL
                    .iter()
                    .enumerate()
                    .filter(|(bit, _)| mask & (1 << bit) != 0)
                    .map(|(_, breakpoint)| breakpoint.name())
                    .collect::<Vec<_>>();
                LegalAction {
                    id: format!("loop-shortcut:breakpoints:{player_id}:{mask}"),
                    kind: ActionKind::ChooseResolution,
                    player_id: player_id.to_string(),
                    label: if chosen.is_empty() {
                        "No breakpoint".to_string()
                    } else {
                        format!("Stop on: {}", chosen.join(", "))
                    },
                    card_instance_id: None,
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::from([(
                        LOOP_SHORTCUT_BREAKPOINTS_DECISION.to_string(),
                        json!(chosen),
                    )]),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                }
            })
            .collect();
        let request = EngineDecisionRequest {
            decided_by_player_id: None,
            id: format!(
                "loop-shortcut:breakpoints:{}:{player_id}:{action_number}",
                self.state.turn_number
            ),
            kind: DecisionKind::ResolutionChoice,
            player_id: player_id.to_string(),
            source_card: None,
            source_card_instance_id: None,
            choice: Some(DecisionChoice::OptionSelection {
                decision_id: LOOP_SHORTCUT_BREAKPOINTS_DECISION.to_string(),
                options: names,
                prompt: "Where should the loop shortcut stop so you can act?".to_string(),
            }),
            options,
        };
        self.branching_decision_sequence
            .set(self.branching_decision_sequence.get().saturating_add(1));
        let index = provider.choose(&self.state, &self.state.addressed_request(&request))?;
        let selected = request.options.get(index).ok_or_else(|| {
            EngineError::new(format!(
                "decision provider selected invalid option {index} for {}",
                request.id
            ))
        })?;
        Ok(selected.decisions[LOOP_SHORTCUT_BREAKPOINTS_DECISION]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(LoopBreakpoint::from_name)
            .collect())
    }

    /// Records the summary event of a shortcut that just ended.
    pub(in crate::engine) fn flush_loop_shortcut_summary(
        &mut self,
        protocol: &mut LoopProtocol<'_>,
    ) {
        if let Some(summary) = protocol.take_summary() {
            self.record_event(
                "loopShortcutCompleted",
                Some(summary.looper),
                None,
                summary.detail,
            );
        }
    }

    /// Ends a shortcut still running when its priority window closes.
    pub(in crate::engine) fn finish_loop_shortcut(&mut self, protocol: &mut LoopProtocol<'_>) {
        if protocol.replay_active() {
            let reason = if self.state.outcome.is_some() {
                "gameEnded"
            } else {
                "windowEnded"
            };
            protocol.stop_replay(&self.state, reason, None);
        }
        self.flush_loop_shortcut_summary(protocol);
    }
}
