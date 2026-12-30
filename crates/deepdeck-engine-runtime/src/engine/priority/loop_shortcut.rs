use super::super::*;
use super::loop_protocol::{
    bare_priority_request, option_identities, request_signature, stack_size,
};

#[derive(Clone)]
pub(in crate::engine) struct ReusedLoopChoice {
    pub(in crate::engine) option_index: usize,
    pub(in crate::engine) action: LegalAction,
}

#[derive(Clone, Copy)]
pub(in crate::engine) enum LoopChoicePolicy {
    Repeat,
    AskEachTime,
}

/// What an answer was given to. The same answer repeats only while all of it
/// stands (CR 732.2a: a shortcut states choices whose results are known).
struct AnsweredDecision {
    /// Player, kind, source and choice, without the ids a repeat renews.
    signature: String,
    /// What the player could do: its options, or the cards it was told of.
    offered: BTreeSet<String>,
    /// The height of the stack above the start of the iteration.
    stack: i64,
    /// The object that resolves next if nobody responds.
    top: String,
}

impl AnsweredDecision {
    /// Whether an answer to `self` answers `now`: the player has nothing new
    /// to consider. An option that is gone changes nothing for the one taken.
    fn stands_for(&self, now: &Self) -> bool {
        self.signature == now.signature
            && self.stack == now.stack
            && self.top == now.top
            && now.offered.is_subset(&self.offered)
    }
}

pub(in crate::engine) struct LoopChoiceSlot {
    player_id: String,
    kind: DecisionKind,
    choice: Option<DecisionChoice>,
    answered: AnsweredDecision,
    policy: LoopChoicePolicy,
    selected: ReusedLoopChoice,
}

pub(in crate::engine) struct ActiveLoopShortcut {
    player_id: String,
    action_id: String,
    remaining_iterations: usize,
    decision_cursor: usize,
    /// The stack as the iteration's first decision found it.
    stack_base: Option<i64>,
    slots: Vec<LoopChoiceSlot>,
}

pub(in crate::engine) struct LoopShortcutDecisionProvider<'a> {
    inner: &'a mut dyn DecisionProvider,
    active: Option<ActiveLoopShortcut>,
    /// What the player whose priority decision comes next can do, when its
    /// request does not list it.
    unlisted: Option<BTreeSet<String>>,
}

impl<'a> LoopShortcutDecisionProvider<'a> {
    pub(in crate::engine) fn new(inner: &'a mut dyn DecisionProvider) -> Self {
        Self {
            inner,
            active: None,
            unlisted: None,
        }
    }

    /// The players' own provider, bypassing the legacy choice reuse.
    pub(in crate::engine) fn players_provider(&mut self) -> &mut dyn DecisionProvider {
        &mut *self.inner
    }

    /// Whether earlier answers are reused for the iterations of a repeated
    /// action.
    pub(in crate::engine) fn reuses_choices(&self) -> bool {
        self.active.is_some()
    }

    /// Whether `request` is answered inside an iteration of the repeated
    /// action, by a player that had a choice. One that submits is asked only
    /// when it has one, whatever its options are now.
    fn manages(&self, state: &GameState, request: &EngineDecisionRequest) -> bool {
        self.active.as_ref().is_some_and(|active| {
            (request.options.len() > 1
                || (request.kind == DecisionKind::Priority
                    && self.inner.submits_priority_actions(&request.player_id)))
                && request.kind != DecisionKind::Chance
                && !(request.kind == DecisionKind::Priority
                    && request.player_id == active.player_id
                    && state.stack.is_empty())
        })
    }

    /// Names what the player whose priority decision comes next can do now,
    /// for a request that lists only the pass and its own action.
    pub(in crate::engine) fn tell_unlisted_actions(&mut self, actions: Option<BTreeSet<String>>) {
        self.unlisted = actions;
    }

    /// The decision `request` asks now, as an answer to it is remembered.
    fn asked_decision(
        &self,
        state: &GameState,
        request: &EngineDecisionRequest,
        base: i64,
    ) -> AnsweredDecision {
        let priority = request.kind == DecisionKind::Priority;
        let mut offered = if priority {
            option_identities(request)
        } else {
            request.options.iter().map(loop_action_key).collect()
        };
        if priority {
            offered.extend(self.unlisted.iter().flatten().cloned());
        }
        AnsweredDecision {
            signature: format!("{}|{}", request.player_id, request_signature(request)),
            offered,
            stack: stack_size(state) - base,
            top: stack_top_identity(state),
        }
    }

    /// The answer reused for `player_id`'s priority decision now, when it
    /// asked for the same one in every iteration and can do nothing new.
    /// Without knowing what it can do (`tell_unlisted_actions`), the player
    /// is asked.
    pub(in crate::engine) fn reused_priority_action(
        &self,
        state: &GameState,
        player_id: &str,
    ) -> Option<&LegalAction> {
        self.unlisted.as_ref()?;
        let active = self.active.as_ref()?;
        if player_id == active.player_id && state.stack.is_empty() {
            return None;
        }
        let slot = active.slots.get(active.decision_cursor)?;
        let base = active.stack_base.unwrap_or_else(|| stack_size(state));
        let now = self.asked_decision(state, &bare_priority_request(player_id), base);
        (slot.player_id == player_id
            && slot.kind == DecisionKind::Priority
            && matches!(slot.policy, LoopChoicePolicy::Repeat)
            && slot.answered.stands_for(&now))
        .then_some(&slot.selected.action)
    }

    /// Drops the legacy choice reuse: an accepted loop shortcut replays
    /// its own recorded decisions instead.
    pub(in crate::engine) fn end_reused_choices(&mut self) {
        self.active = None;
    }

    fn action_matches_reused_choice(
        request: &EngineDecisionRequest,
        candidate: &LegalAction,
        reused: &LegalAction,
    ) -> bool {
        candidate.kind == reused.kind
            && candidate.card_instance_id == reused.card_instance_id
            && candidate.label == reused.label
            && (request.kind == DecisionKind::Priority
                || (candidate.decisions == reused.decisions && candidate.targets == reused.targets))
    }

    pub(in crate::engine) fn reusable_option_index(
        request: &EngineDecisionRequest,
        reused: &ReusedLoopChoice,
    ) -> Option<usize> {
        request
            .options
            .get(reused.option_index)
            .filter(|candidate| {
                Self::action_matches_reused_choice(request, candidate, &reused.action)
            })
            .map(|_| reused.option_index)
            .or_else(|| {
                let matches = request
                    .options
                    .iter()
                    .enumerate()
                    .filter(|(_, candidate)| {
                        Self::action_matches_reused_choice(request, candidate, &reused.action)
                    })
                    .map(|(index, _)| index)
                    .collect::<Vec<_>>();
                (matches.len() == 1).then(|| matches[0])
            })
    }

    fn choose_reuse_policy(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
        selected: &LegalAction,
        slot_index: usize,
    ) -> Result<LoopChoicePolicy, EngineError> {
        let priority = request.kind == DecisionKind::Priority;
        let prompt = if priority {
            "Use this same priority response for the remaining loop iterations?"
        } else {
            "Use this same choice for the remaining loop iterations?"
        };
        let policy_request = EngineDecisionRequest {
            decided_by_player_id: None,
            id: format!(
                "loop-choice-policy:{}:{}:{slot_index}",
                request.player_id, request.id
            ),
            kind: DecisionKind::ResolutionChoice,
            player_id: request.player_id.clone(),
            source_card: request.source_card.clone(),
            source_card_instance_id: request.source_card_instance_id.clone(),
            choice: None,
            options: vec![
                LegalAction {
                    id: format!("repeat-loop-choice:{slot_index}"),
                    kind: ActionKind::ChooseResolution,
                    player_id: request.player_id.clone(),
                    label: format!("Repeat '{}' for the whole loop", selected.label),
                    card_instance_id: selected.card_instance_id.clone(),
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::from([(
                        "loopChoicePolicy".to_string(),
                        Value::String("repeat".to_string()),
                    )]),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                },
                LegalAction {
                    id: format!("step-loop-choice:{slot_index}"),
                    kind: ActionKind::DeclinePayment,
                    player_id: request.player_id.clone(),
                    label: "Ask me again on every iteration".to_string(),
                    card_instance_id: selected.card_instance_id.clone(),
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::from([(
                        "loopChoicePolicy".to_string(),
                        Value::String("step".to_string()),
                    )]),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                },
            ],
        };
        let selected_policy = self
            .inner
            .choose_loop_shortcut_policy(state, &policy_request)?;
        match selected_policy {
            0 => Ok(LoopChoicePolicy::Repeat),
            1 => Ok(LoopChoicePolicy::AskEachTime),
            _ => Err(EngineError::new(format!(
                "decision provider selected invalid option {selected_policy} for {} ({prompt})",
                policy_request.id
            ))),
        }
    }
}

impl DecisionProvider for LoopShortcutDecisionProvider<'_> {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        if !self.manages(state, request) {
            self.unlisted = None;
            return self.inner.choose(state, request);
        }

        let base = self.active.as_mut().map_or(0, |active| {
            *active.stack_base.get_or_insert_with(|| stack_size(state))
        });
        let answered = self.asked_decision(state, request, base);
        self.unlisted = None;
        let slot_index = self
            .active
            .as_ref()
            .map_or(0, |active| active.decision_cursor);
        let existing_policy = self.active.as_ref().and_then(|active| {
            active.slots.get(slot_index).and_then(|slot| {
                (slot.player_id == request.player_id
                    && slot.kind == request.kind
                    && slot.choice == request.choice)
                    .then_some(slot.policy)
            })
        });
        let reusable = self.active.as_ref().and_then(|active| {
            active.slots.get(slot_index).and_then(|slot| {
                (matches!(existing_policy, Some(LoopChoicePolicy::Repeat))
                    && slot.answered.stands_for(&answered))
                .then(|| Self::reusable_option_index(request, &slot.selected))
                .flatten()
            })
        });
        if let Some(active) = self.active.as_mut() {
            active.decision_cursor = active.decision_cursor.saturating_add(1);
        }
        if let Some(option_index) = reusable {
            return Ok(option_index);
        }

        let option_index = self.inner.choose(state, request)?;
        let selected = request.options.get(option_index).cloned().ok_or_else(|| {
            EngineError::new(format!(
                "decision provider selected invalid option {option_index} for {}",
                request.id
            ))
        })?;
        // Acting again before the stack resolves is not an answer inside the
        // iteration but the next iteration itself: the player makes it each
        // time (or proposes a shortcut), it is never answered for it.
        if request.kind == DecisionKind::Priority
            && self.active.as_ref().is_some_and(|active| {
                active.player_id == request.player_id && active.action_id == selected.id
            })
        {
            return Ok(option_index);
        }
        let policy = if matches!(existing_policy, Some(LoopChoicePolicy::AskEachTime)) {
            LoopChoicePolicy::AskEachTime
        } else {
            self.choose_reuse_policy(state, request, &selected, slot_index)?
        };
        let slot = LoopChoiceSlot {
            player_id: request.player_id.clone(),
            kind: request.kind.clone(),
            choice: request.choice.clone(),
            answered,
            policy,
            selected: ReusedLoopChoice {
                option_index,
                action: selected,
            },
        };
        if let Some(active) = self.active.as_mut() {
            if slot_index < active.slots.len() {
                active.slots[slot_index] = slot;
            } else {
                active.slots.push(slot);
            }
        }
        Ok(option_index)
    }

    fn choose_number(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        self.inner.choose_number(state, request)
    }

    fn choose_card_instance_ids(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<Vec<String>, EngineError> {
        self.inner.choose_card_instance_ids(state, request)
    }

    fn choose_card_name(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<String, EngineError> {
        self.inner.choose_card_name(state, request)
    }

    fn proposes_priority_actions(&self, player_id: &str) -> bool {
        self.inner.proposes_priority_actions(player_id)
    }

    fn submits_priority_actions(&self, player_id: &str) -> bool {
        self.inner.submits_priority_actions(player_id)
    }

    fn told_playable_cards(&self, player_id: &str) -> bool {
        self.inner.told_playable_cards(player_id)
    }

    fn propose_priority_action(
        &mut self,
        state: &GameState,
        request: &PriorityProposalRequest<'_>,
    ) -> Result<PriorityProposal, EngineError> {
        self.inner.propose_priority_action(state, request)
    }

    fn requests_explicit_priority_pass(&self, player_id: &str) -> bool {
        self.inner.requests_explicit_priority_pass(player_id)
    }

    fn allows_combat_declaration_revisions(&self, player_id: &str) -> bool {
        self.inner.allows_combat_declaration_revisions(player_id)
    }

    fn observe_turn_completed(&mut self, state: &GameState) {
        self.inner.observe_turn_completed(state);
    }

    fn is_cancelled(&self) -> bool {
        self.inner.is_cancelled()
    }

    fn imposes_chance(&self) -> bool {
        self.inner.imposes_chance()
    }

    fn begin_loop_shortcut(
        &mut self,
        player_id: &str,
        action_id: &str,
        additional_iterations: usize,
    ) {
        self.active = Some(ActiveLoopShortcut {
            player_id: player_id.to_string(),
            action_id: action_id.to_string(),
            remaining_iterations: additional_iterations,
            decision_cursor: 0,
            stack_base: None,
            slots: Vec::new(),
        });
    }

    fn begin_loop_iteration(&mut self, player_id: &str, action_id: &str) {
        let Some(active) = self.active.as_mut() else {
            return;
        };
        if active.player_id != player_id || active.action_id != action_id {
            return;
        }
        active.decision_cursor = 0;
        active.stack_base = None;
        active.remaining_iterations = active.remaining_iterations.saturating_sub(1);
    }

    fn choose_loop_shortcut_policy(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.inner.choose_loop_shortcut_policy(state, request)
    }
}
