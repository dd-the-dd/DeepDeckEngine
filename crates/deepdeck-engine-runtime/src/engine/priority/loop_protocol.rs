//! The loop-shortcut protocol (CR 732.2–732.3): records the decisions of a
//! priority window, detects a repeated action sequence, and replays an
//! accepted shortcut in-process.
//!
//! A loop iteration of player P is every decision between two of P's
//! priority decisions with an empty stack (its checkpoints). When the last
//! cycle of k iterations (k up to `MAX_LOOP_PERIOD`, the shortest first) made
//! the same decisions as the k before it and changed the game by the same
//! amounts without using randomness, P is offered a `proposeLoopShortcut`
//! priority option; the cycle is the loop body and the count is in cycles. A player who acts
//! or passes with a stack that is not empty loops too: its cycles are compared
//! between any two of its priority decisions, relative to the stack they
//! started from (`CycleKind`). Once every other player has answered (CR 732.2b), the
//! recorded iteration (the loop body) answers each decision again, without
//! asking the players, until the agreed number of iterations is done, a
//! defender's breakpoint fires, or any decision differs from the body. The
//! engine executes every step normally, so state-based actions, triggers and
//! the event history are exactly those of manual play. Mandatory loops
//! (CR 732.4, 732.5) are out of scope and keep their existing handling.

use super::super::*;
use std::rc::Rc;

/// Upper bound of the iteration count a player may propose.
pub(in crate::engine) const MAX_LOOP_SHORTCUT_ITERATIONS: i32 = 1000;
/// Upper bound for a cycle whose repetition only fills the stack, or that
/// makes no progress: what the `loopIterations` prompt lets a player repeat.
pub(in crate::engine) const MAX_IDLE_SHORTCUT_ITERATIONS: i32 = MAX_OPTIONAL_LOOP_ITERATIONS;
/// The damage prevention and redirection shields, in `LoopDeltaSnapshot`.
pub(in crate::engine) const DAMAGE_SHIELDS: &str = "damageShields";
/// The number of objects on the stack, in `LoopDeltaSnapshot`.
pub(in crate::engine) const STACK_SIZE: &str = "stack";
/// Passing on a pile of identical objects is offered as a shortcut when at
/// least this many cycles are left on the stack.
const MIN_RESOLVING_CYCLES: i64 = 8;
/// Above this many recorded decisions in one window the history restarts.
const MAX_RECORDED_STEPS: usize = 20_000;
/// The longest cycle, in iterations of the looping player, that is detected
/// (for example 2 for an equipment moved A -> B -> A).
pub(in crate::engine) const MAX_LOOP_PERIOD: usize = 4;

/// A point where a defending player asks the shortcut to stop (CR 732.2b).
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(in crate::engine) enum LoopBreakpoint {
    NewLegalAction,
    CardToGraveyard,
    Draw,
    LifeChange,
}

impl LoopBreakpoint {
    pub(in crate::engine) const ALL: [Self; 4] = [
        Self::NewLegalAction,
        Self::CardToGraveyard,
        Self::Draw,
        Self::LifeChange,
    ];

    pub(in crate::engine) fn name(self) -> &'static str {
        match self {
            Self::NewLegalAction => "newLegalAction",
            Self::CardToGraveyard => "cardToGraveyard",
            Self::Draw => "draw",
            Self::LifeChange => "lifeChange",
        }
    }

    pub(in crate::engine) fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|breakpoint| breakpoint.name() == name)
    }
}

#[derive(Clone, Debug, PartialEq)]
enum RecordedAnswer {
    Option(String),
    Number(i32),
    Cards(Vec<String>),
    Name(String),
}

/// One answered decision of the recorded history.
#[derive(Clone, Debug)]
pub(in crate::engine) struct RecordedStep {
    player_id: String,
    kind: DecisionKind,
    signature: String,
    /// The stack size, compared relative to the start of the cycle.
    stack: i64,
    /// What the top object of the stack is (`stack_top_identity`).
    top: String,
    answer: RecordedAnswer,
    label: String,
    /// The id of the chosen option of an option decision.
    action_id: String,
    option_identities: BTreeSet<String>,
    /// The source object of a recorded priority action.
    source: Option<String>,
    /// What tells the chosen action apart among those of its source.
    statement: ActionSelection,
    /// The source objects of the decision's non-mana options.
    option_sources: Vec<String>,
}

impl RecordedStep {
    /// Whether both steps are the same decision and answer, each at the same
    /// height above the stack its cycle started from.
    fn equivalent(&self, base: i64, other: &Self, other_base: i64, kind: CycleKind) -> bool {
        self.player_id == other.player_id
            && self.kind == other.kind
            && self.signature == other.signature
            && self.answer == other.answer
            && self.stack - base == other.stack - other_base
            && (!self.compares_top(kind) || self.top == other.top)
    }

    /// In a cycle on a stack that is not empty, passing repeats only when it
    /// lets the same kind of object resolve.
    fn compares_top(&self, kind: CycleKind) -> bool {
        kind != CycleKind::EmptyStack
            && self.kind == DecisionKind::Priority
            && !self.is_nonpass_priority_action_of(&self.player_id)
    }

    fn is_nonpass_priority_action_of(&self, player_id: &str) -> bool {
        self.kind == DecisionKind::Priority
            && self.player_id == player_id
            && matches!(&self.answer, RecordedAnswer::Option(key) if !key.contains("\"kind\":\"passPriority\""))
    }
}

/// Game quantities compared between loop iterations. Hidden or reordered
/// zones count cards; the battlefield groups permanents by characteristics,
/// so returning the same card leaves no difference.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::engine) struct LoopDeltaSnapshot {
    pub(in crate::engine) context: u64,
    pub(in crate::engine) resources: BTreeMap<String, i64>,
}

impl LoopDeltaSnapshot {
    fn delta_to(&self, later: &Self) -> BTreeMap<String, i64> {
        let keys = self
            .resources
            .keys()
            .chain(later.resources.keys())
            .collect::<BTreeSet<_>>();
        keys.into_iter()
            .filter_map(|key| {
                let change = later.resources.get(key).copied().unwrap_or(0)
                    - self.resources.get(key).copied().unwrap_or(0);
                (change != 0).then(|| (key.clone(), change))
            })
            .collect()
    }

    /// Whether going from here to `later` achieves anything. A damage shield
    /// ("the next 1 damage ... is dealt to target creature instead") lasts
    /// this turn and waits for damage: more of them alone is no progress.
    fn progresses_to(&self, later: &Self) -> bool {
        self.delta_to(later).keys().any(|key| key != DAMAGE_SHIELDS)
    }

    /// The same, leaving out objects that only wait on the stack.
    fn has_effect_until(&self, later: &Self) -> bool {
        self.delta_to(later)
            .keys()
            .any(|key| key != DAMAGE_SHIELDS && key != STACK_SIZE)
    }
}

#[derive(Clone)]
struct Checkpoint {
    log_index: usize,
    stack: i64,
    snapshot: Rc<LoopDeltaSnapshot>,
}

/// Where the cycles of a loop start and end.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::engine) enum CycleKind {
    /// Between two priority decisions with an empty stack.
    EmptyStack,
    /// Above objects that stay on the stack, which each cycle leaves as high.
    OnStack,
    /// Each cycle leaves more objects on the stack: the player keeps
    /// priority while it acts, or acts again before the pile resolved.
    Piling,
    /// Each cycle resolves some of the objects already on the stack.
    Resolving,
}

impl CycleKind {
    pub(in crate::engine) fn name(self) -> &'static str {
        match self {
            Self::EmptyStack => "emptyStack",
            Self::OnStack => "onStack",
            Self::Piling => "piling",
            Self::Resolving => "resolving",
        }
    }
}

/// A detected loop the player may propose to shortcut.
pub(in crate::engine) struct LoopOffer {
    pub(in crate::engine) player_id: String,
    /// One cycle: `period` iterations of the looping player.
    pub(in crate::engine) body: Vec<RecordedStep>,
    /// How many of the player's iterations (checkpoint to checkpoint) one
    /// cycle spans; the shortcut counts whole cycles.
    pub(in crate::engine) period: usize,
    pub(in crate::engine) kind: CycleKind,
    /// The most cycles that may be asked for.
    pub(in crate::engine) maximum: i32,
    /// Whether a cycle achieves anything (`LoopDeltaSnapshot::progresses_to`).
    pub(in crate::engine) makes_progress: bool,
    /// Whether the replay stops once a cycle has no effect any more: the
    /// recorded one had, and it does not only resolve what is on the stack.
    needs_effect: bool,
    /// The stack size the body was recorded from.
    base: i64,
    /// The game at the checkpoint the replay starts from.
    snapshot: Rc<LoopDeltaSnapshot>,
}

impl LoopOffer {
    /// The ids of the actions of a loop that only keeps acting, without
    /// letting anything resolve; `None` when someone passes in it.
    pub(in crate::engine) fn held_action_ids(&self) -> Option<Vec<&str>> {
        (self.kind == CycleKind::Piling)
            .then(|| {
                self.body
                    .iter()
                    .filter(|step| step.kind == DecisionKind::Priority)
                    .map(|step| {
                        step.is_nonpass_priority_action_of(&self.player_id)
                            .then_some(step.action_id.as_str())
                    })
                    .collect::<Option<Vec<_>>>()
            })
            .flatten()
    }

    /// The player's actions of one cycle, or its passes when it only passes.
    pub(in crate::engine) fn action_labels(&self) -> Vec<String> {
        let labels = |passes: bool| {
            self.body
                .iter()
                .filter(|step| {
                    step.kind == DecisionKind::Priority
                        && step.player_id == self.player_id
                        && step.is_nonpass_priority_action_of(&self.player_id) != passes
                })
                .map(|step| step.label.clone())
                .collect::<Vec<_>>()
        };
        let actions = labels(false);
        if actions.is_empty() {
            labels(true)
        } else {
            actions
        }
    }

    pub(in crate::engine) fn only_passes(&self) -> bool {
        !self
            .body
            .iter()
            .any(|step| step.is_nonpass_priority_action_of(&self.player_id))
    }
}

struct DefenderWatch {
    player_id: String,
    breakpoints: BTreeSet<LoopBreakpoint>,
    baseline_actions: BTreeSet<String>,
    life: i32,
    graveyard: BTreeSet<String>,
    events_from: usize,
    fired: Option<LoopBreakpoint>,
}

type ReplayStop = (&'static str, Option<(String, LoopBreakpoint)>);

/// What the loop body expects at a priority decision of the replay.
pub(in crate::engine) enum ReplayPriorityExpectation {
    /// The body answers it: passing, or acting with the source object.
    Recorded {
        pass: bool,
        source: Option<String>,
        statement: Box<ActionSelection>,
        /// The id it was played with: its repeats are counted under it.
        action_id: String,
        key: String,
        /// The source objects of the recorded decision's non-mana options.
        option_sources: Vec<String>,
    },
    /// The body has no decision here: the player was not asked when the loop
    /// was recorded (it had nothing but mana abilities and a pass).
    Unrecorded,
    /// The replay ends at this decision (its iterations are done), so the
    /// player is asked.
    Ends,
}

struct LoopReplay {
    looper: String,
    body: Vec<RecordedStep>,
    period: usize,
    kind: CycleKind,
    body_base: i64,
    /// The stack size the current cycle started from.
    cycle_base: i64,
    needs_effect: bool,
    /// The game at the end of the last cycle.
    snapshot: Rc<LoopDeltaSnapshot>,
    /// The last cycle achieved nothing, unlike the recorded one.
    without_effect: bool,
    requested: usize,
    completed: usize,
    cursor: usize,
    watches: Vec<DefenderWatch>,
    first_event_sequence: usize,
    rng_peek: u64,
    negotiation: Value,
}

impl LoopReplay {
    /// Whether `player_id`'s priority decision now ends the current cycle.
    fn ends_cycle(&self, state: &GameState, player_id: &str) -> bool {
        self.cursor == self.body.len()
            && player_id == self.looper
            && (self.kind != CycleKind::EmptyStack || state.stack.is_empty())
    }

    /// Whether `step` was recorded in this position of the stack, for a
    /// cycle that started with `base` objects on it.
    fn at_recorded_stack(&self, step: &RecordedStep, state: &GameState, base: i64) -> bool {
        step.stack - self.body_base == stack_size(state) - base
            && (!step.compares_top(self.kind) || step.top == stack_top_identity(state))
    }
}

pub(super) fn stack_size(state: &GameState) -> i64 {
    i64::try_from(state.stack.len()).unwrap_or(i64::MAX)
}

/// What the top object of the stack is, whichever copy of it: its
/// controller, its source and the ability.
pub(in crate::engine) fn stack_top_identity(state: &GameState) -> String {
    state.stack.last().map_or_else(String::new, |object| {
        format!(
            "{}|{}|{}|{}",
            object.controller,
            object.card.definition.id,
            object.ability_kind.as_deref().unwrap_or_default(),
            object
                .ability_rule
                .as_ref()
                .map(Value::to_string)
                .unwrap_or_default(),
        )
    })
}

/// The `loopShortcutCompleted` event a finished shortcut leaves.
pub(in crate::engine) struct LoopShortcutSummary {
    pub(in crate::engine) looper: String,
    pub(in crate::engine) detail: Value,
}

/// Decision provider of a priority window that records and replays loops.
pub(in crate::engine) struct LoopProtocol<'a> {
    inner: LoopShortcutDecisionProvider<'a>,
    log: Vec<RecordedStep>,
    /// Each player's priority decisions with an empty stack.
    checkpoints: BTreeMap<String, Vec<Checkpoint>>,
    /// Each player's priority decisions, whatever the stack.
    stack_checkpoints: BTreeMap<String, Vec<Checkpoint>>,
    offer: Option<LoopOffer>,
    replay: Option<LoopReplay>,
    summary: Option<LoopShortcutSummary>,
    /// Whether the players' provider failed to answer: such an error is not
    /// the fault of the action being carried out.
    failed: bool,
}

fn normalized_key(key: &str) -> String {
    // Decision keys may embed stack-object or event sequence numbers.
    let mut normalized = String::with_capacity(key.len());
    let mut in_digits = false;
    for character in key.chars() {
        if character.is_ascii_digit() {
            if !in_digits {
                normalized.push('#');
            }
            in_digits = true;
        } else {
            normalized.push(character);
            in_digits = false;
        }
    }
    normalized
}

/// What makes two options the same answer: everything except the id, which
/// can carry sequence numbers (`pass:<player>:<event count>`).
pub(in crate::engine) fn loop_action_key(action: &LegalAction) -> String {
    let decisions = action
        .decisions
        .iter()
        .map(|(key, value)| (normalized_key(key), value))
        .collect::<BTreeMap<_, _>>();
    serde_json::to_string(&json!({
        "kind": action.kind,
        "card": action.card_instance_id,
        "label": action.label,
        "paymentSources": action.payment_sources,
        "decisions": decisions,
        "targets": action.targets,
        "targetOrder": action.target_order,
        "attacker": action.attacker_id,
        "blocker": action.blocker_id,
    }))
    .unwrap_or_default()
}

/// The identity of a non-mana priority option, independent of its targets
/// and payment: kind, source object and the way it is cast or activated.
pub(in crate::engine) fn loop_option_identity(action: &LegalAction) -> Option<String> {
    if action.kind == ActionKind::PassPriority
        || action.kind == ActionKind::ProposeLoopShortcut
        || action
            .decisions
            .get("manaAbility")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    {
        return None;
    }
    let card = action.card_instance_id.as_deref().unwrap_or_default();
    let route = match (!card.is_empty()).then(|| action.id.find(card)).flatten() {
        Some(position) => {
            let end = position + card.len();
            let mut route = action.id[..end].to_string();
            if action.kind == ActionKind::ActivateAbility
                && let Some(rule_index) = action.id[end..].split(':').nth(1)
            {
                route.push(':');
                route.push_str(rule_index);
            }
            route
        }
        None => action.label.clone(),
    };
    Some(format!("{:?}|{card}|{route}", action.kind))
}

/// The body of a cycle of `period` iterations of `player_id` that just
/// repeated: the last `period` iterations (between the newest checkpoints)
/// made the same decisions as the `period` before them, with an action of the
/// player other than passing, in the same turn and step, and changed the game
/// by the same amounts over the cycle. A cycle that changes nothing (for
/// example moving an equipment back and forth) still repeats.
///
/// With a stack that is not empty (`on_stack`), stack sizes are compared from
/// the start of each cycle, and a player that only passes repeats too as long
/// as each cycle resolves the same objects.
fn repeated_cycle(
    log: &[RecordedStep],
    checkpoints: &[Checkpoint],
    player_id: &str,
    period: usize,
    on_stack: bool,
) -> Option<LoopOffer> {
    let window = checkpoints.get(checkpoints.len().checked_sub(2 * period + 1)?..)?;
    let (first, middle, last) = (&window[0], &window[period], &window[2 * period]);
    let earlier = &log[first.log_index..middle.log_index];
    let later = &log[middle.log_index..last.log_index];
    let growth = last.stack - middle.stack;
    let kind = match growth {
        _ if !on_stack => CycleKind::EmptyStack,
        // The loop reaches an empty stack: it is offered there.
        0 if window.iter().any(|checkpoint| checkpoint.stack == 0) => return None,
        0 => CycleKind::OnStack,
        1.. => CycleKind::Piling,
        _ => CycleKind::Resolving,
    };
    let acts = later
        .iter()
        .any(|step| step.is_nonpass_priority_action_of(player_id));
    let repeated = !later.is_empty()
        && earlier.len() == later.len()
        && earlier
            .iter()
            .zip(later)
            .all(|(earlier, later)| earlier.equivalent(first.stack, later, middle.stack, kind))
        && (acts || kind == CycleKind::Resolving)
        && window
            .iter()
            .all(|checkpoint| checkpoint.snapshot.context == first.snapshot.context)
        && first.snapshot.delta_to(&middle.snapshot) == middle.snapshot.delta_to(&last.snapshot);
    if !repeated {
        return None;
    }
    let makes_progress = middle.snapshot.progresses_to(&last.snapshot);
    let needs_effect =
        kind != CycleKind::Resolving && middle.snapshot.has_effect_until(&last.snapshot);
    let maximum = match kind {
        CycleKind::Resolving => {
            let cycles = last.stack / -growth;
            if !acts && cycles < MIN_RESOLVING_CYCLES {
                return None;
            }
            i32::try_from(cycles)
                .unwrap_or(MAX_LOOP_SHORTCUT_ITERATIONS)
                .min(MAX_LOOP_SHORTCUT_ITERATIONS)
        }
        CycleKind::Piling => MAX_IDLE_SHORTCUT_ITERATIONS,
        CycleKind::EmptyStack | CycleKind::OnStack if !makes_progress => {
            MAX_IDLE_SHORTCUT_ITERATIONS
        }
        CycleKind::EmptyStack | CycleKind::OnStack => MAX_LOOP_SHORTCUT_ITERATIONS,
    };
    (maximum > 0).then(|| LoopOffer {
        player_id: player_id.to_string(),
        body: later.to_vec(),
        period,
        kind,
        maximum,
        makes_progress,
        needs_effect,
        base: middle.stack,
        snapshot: Rc::clone(&last.snapshot),
    })
}

pub(super) fn request_signature(request: &EngineDecisionRequest) -> String {
    let choice = match &request.choice {
        None => "none".to_string(),
        Some(DecisionChoice::CardSelection {
            decision_id,
            candidate_card_instance_ids,
            minimum,
            maximum,
            prompt,
            ..
        }) => {
            let candidates = candidate_card_instance_ids.iter().collect::<BTreeSet<_>>();
            format!(
                "cardSelection|{}|{minimum}|{maximum}|{prompt}|{candidates:?}",
                normalized_key(decision_id)
            )
        }
        Some(DecisionChoice::CardOrder {
            decision_id,
            card_instance_ids,
            prompt,
        }) => format!(
            "cardOrder|{}|{prompt}|{card_instance_ids:?}",
            normalized_key(decision_id)
        ),
        Some(DecisionChoice::OptionSelection {
            decision_id,
            options,
            prompt,
        }) => format!(
            "optionSelection|{}|{prompt}|{options:?}",
            normalized_key(decision_id)
        ),
        Some(DecisionChoice::CardNameSelection {
            decision_id,
            suggestions,
            prompt,
        }) => format!(
            "cardNameSelection|{}|{prompt}|{suggestions:?}",
            normalized_key(decision_id)
        ),
        Some(DecisionChoice::NumberSelection {
            decision_id,
            minimum,
            maximum,
            prompt,
        }) => format!(
            "numberSelection|{}|{minimum}|{maximum}|{prompt}",
            normalized_key(decision_id)
        ),
    };
    format!(
        "{:?}|{}|{}",
        request.kind,
        request
            .source_card_instance_id
            .as_deref()
            .unwrap_or_default(),
        choice
    )
}

/// A priority decision of `player_id` without its options, which the
/// replay never builds: what the body's checks read of a priority request.
pub(super) fn bare_priority_request(player_id: &str) -> EngineDecisionRequest {
    EngineDecisionRequest {
        decided_by_player_id: None,
        id: String::new(),
        kind: DecisionKind::Priority,
        player_id: player_id.to_string(),
        source_card: None,
        source_card_instance_id: None,
        choice: None,
        options: Vec::new(),
    }
}

fn option_sources(request: &EngineDecisionRequest) -> Vec<String> {
    let mut sources = Vec::new();
    for option in &request.options {
        if let (Some(_), Some(source)) = (loop_option_identity(option), &option.card_instance_id)
            && !sources.contains(source)
        {
            sources.push(source.clone());
        }
    }
    sources
}

pub(super) fn option_identities(request: &EngineDecisionRequest) -> BTreeSet<String> {
    if request.kind != DecisionKind::Priority {
        return BTreeSet::new();
    }
    request
        .options
        .iter()
        .filter_map(loop_option_identity)
        .collect()
}

impl<'a> LoopProtocol<'a> {
    pub(in crate::engine) fn new(inner: LoopShortcutDecisionProvider<'a>) -> Self {
        Self {
            inner,
            log: Vec::new(),
            checkpoints: BTreeMap::new(),
            stack_checkpoints: BTreeMap::new(),
            offer: None,
            replay: None,
            summary: None,
            failed: false,
        }
    }

    pub(in crate::engine) fn clear_failure(&mut self) {
        self.failed = false;
    }

    pub(in crate::engine) fn has_failed(&self) -> bool {
        self.failed
    }

    /// An answer of the players' provider. The mark also outlives a panic.
    fn ask<T>(
        &mut self,
        ask: impl FnOnce(&mut LoopShortcutDecisionProvider<'a>) -> Result<T, EngineError>,
    ) -> Result<T, EngineError> {
        self.failed = true;
        let answer = ask(&mut self.inner)?;
        self.failed = false;
        Ok(answer)
    }

    /// The players' own provider, for decisions outside the recorded loop:
    /// the shortcut negotiation itself and the legacy repetition count.
    pub(in crate::engine) fn players_provider(&mut self) -> &mut dyn DecisionProvider {
        self.inner.players_provider()
    }

    /// Whether a priority decision may be answered from a loop: a replayed
    /// shortcut, or the reused answers of a repeated action.
    pub(in crate::engine) fn answers_from_a_loop(&self) -> bool {
        self.replay.is_some() || self.inner.reuses_choices()
    }

    pub(in crate::engine) fn replay_active(&self) -> bool {
        self.replay.is_some()
    }

    pub(in crate::engine) fn replay_rng_peek(&self) -> Option<u64> {
        self.replay.as_ref().map(|replay| replay.rng_peek)
    }

    pub(in crate::engine) fn end_reused_choices(&mut self) {
        self.inner.end_reused_choices();
    }

    /// The option identities of the recorded iteration, when `player_id` is
    /// a defender stopping on new legal actions.
    pub(in crate::engine) fn new_legal_action_baseline(
        &self,
        player_id: &str,
    ) -> Option<BTreeSet<String>> {
        self.replay.as_ref()?.watches.iter().find_map(|watch| {
            (watch.player_id == player_id
                && watch.breakpoints.contains(&LoopBreakpoint::NewLegalAction))
            .then(|| watch.baseline_actions.clone())
        })
    }

    /// What the body expects at `player_id`'s priority decision now, without
    /// consuming it.
    pub(in crate::engine) fn priority_expectation(
        &self,
        state: &GameState,
        player_id: &str,
    ) -> ReplayPriorityExpectation {
        let Some(replay) = self.replay.as_ref() else {
            return ReplayPriorityExpectation::Ends;
        };
        let (cursor, base) = if replay.ends_cycle(state, player_id) {
            if replay.completed + 1 >= replay.requested || replay.without_effect {
                return ReplayPriorityExpectation::Ends;
            }
            (0, stack_size(state))
        } else {
            (replay.cursor, replay.cycle_base)
        };
        let signature = request_signature(&bare_priority_request(player_id));
        match replay.body.get(cursor) {
            Some(step)
                if step.player_id == player_id
                    && step.kind == DecisionKind::Priority
                    && step.signature == signature
                    && replay.at_recorded_stack(step, state, base) =>
            {
                let RecordedAnswer::Option(key) = &step.answer else {
                    return ReplayPriorityExpectation::Unrecorded;
                };
                ReplayPriorityExpectation::Recorded {
                    pass: !step.is_nonpass_priority_action_of(player_id),
                    source: step.source.clone(),
                    statement: Box::new(step.statement.clone()),
                    action_id: step.action_id.clone(),
                    key: key.clone(),
                    option_sources: step.option_sources.clone(),
                }
            }
            _ => ReplayPriorityExpectation::Unrecorded,
        }
    }

    /// Consumes the body's answer to `player_id`'s priority decision without
    /// building its options: the same breakpoint, completion and divergence
    /// checks as an asked decision, with the defender's option identities
    /// given by the caller (only needed by a `newLegalAction` watch). Returns
    /// the recorded option key, or `None` once the replay stopped here.
    pub(in crate::engine) fn replay_priority_answer(
        &mut self,
        state: &GameState,
        player_id: &str,
        identities: Option<&BTreeSet<String>>,
    ) -> Option<String> {
        let request = bare_priority_request(player_id);
        let outcome = Self::replay_outcome(self.replay.as_mut()?, state, &request, identities);
        match outcome {
            Ok(RecordedAnswer::Option(key)) => Some(key),
            Ok(_) => {
                self.stop_replay(state, "divergence", None);
                None
            }
            Err((reason, breakpoint)) => {
                let breakpoint = breakpoint
                    .as_ref()
                    .map(|(player_id, breakpoint)| (player_id.as_str(), *breakpoint));
                self.stop_replay(state, reason, breakpoint);
                None
            }
        }
    }

    pub(in crate::engine) fn offer(&self) -> Option<&LoopOffer> {
        self.offer.as_ref()
    }

    /// Bounds the offer by the repeats its action has left; without any, the
    /// loop is not offered.
    pub(in crate::engine) fn limit_offer(&mut self, maximum: i32) {
        if let Some(offer) = self.offer.as_mut() {
            offer.maximum = offer.maximum.min(maximum);
        }
        self.offer.take_if(|offer| offer.maximum <= 0);
    }

    /// Whether the replayed loop only fills the stack.
    pub(in crate::engine) fn replay_piles(&self) -> bool {
        self.replay
            .as_ref()
            .is_some_and(|replay| replay.kind == CycleKind::Piling)
    }

    /// Whether `player_id`'s priority decision now ends a replayed cycle
    /// that must be compared with the recorded one (`end_replayed_cycle`).
    pub(in crate::engine) fn replay_ends_cycle(&self, state: &GameState, player_id: &str) -> bool {
        self.replay
            .as_ref()
            .is_some_and(|replay| replay.needs_effect && replay.ends_cycle(state, player_id))
    }

    /// The game at the end of a replayed cycle. Once a cycle of a loop that
    /// made progress achieves nothing more (an empty library is milled), the
    /// player gets the decision back; it may still repeat the loop.
    pub(in crate::engine) fn end_replayed_cycle(&mut self, snapshot: LoopDeltaSnapshot) {
        if let Some(replay) = self.replay.as_mut() {
            replay.without_effect = !replay.snapshot.has_effect_until(&snapshot);
            replay.snapshot = Rc::new(snapshot);
        }
    }

    /// The window played `answer` instead of the player's last choice, whose
    /// repeats are used up: the loop is what was played.
    pub(in crate::engine) fn replace_last_answer(&mut self, answer: &LegalAction) {
        if let Some(step) = self.log.last_mut() {
            step.answer = RecordedAnswer::Option(loop_action_key(answer));
            step.label.clone_from(&answer.label);
            step.action_id.clone_from(&answer.id);
            step.source.clone_from(&answer.card_instance_id);
            step.statement = ActionSelection::restating(answer);
        }
    }

    /// The player's last choice was refused and is asked again: neither the
    /// answer nor its checkpoint happened.
    pub(in crate::engine) fn forget_last_answer(&mut self, player_id: &str) {
        self.log.pop();
        let recorded = self.log.len();
        for checkpoints in [&mut self.checkpoints, &mut self.stack_checkpoints] {
            if let Some(checkpoints) = checkpoints.get_mut(player_id) {
                checkpoints.pop_if(|checkpoint| checkpoint.log_index >= recorded);
            }
        }
    }

    pub(in crate::engine) fn take_offer(&mut self) -> Option<LoopOffer> {
        self.offer.take()
    }

    pub(in crate::engine) fn take_summary(&mut self) -> Option<LoopShortcutSummary> {
        self.summary.take()
    }

    /// Forgets the recorded history: a loop must repeat twice again before
    /// it is offered.
    pub(in crate::engine) fn restart_recording(&mut self) {
        self.log.clear();
        self.checkpoints.clear();
        self.stack_checkpoints.clear();
        self.offer = None;
    }

    /// Marks a priority decision of `player_id` before it is asked. With an
    /// empty stack only the loops between such decisions are offered. Returns whether a shortcut can be proposed in it.
    pub(in crate::engine) fn mark_checkpoint(
        &mut self,
        state: &GameState,
        player_id: &str,
        snapshot: LoopDeltaSnapshot,
    ) -> bool {
        self.offer = None;
        if self.log.len() > MAX_RECORDED_STEPS {
            self.restart_recording();
        }
        let checkpoint = Checkpoint {
            log_index: self.log.len(),
            stack: stack_size(state),
            snapshot: Rc::new(snapshot),
        };
        let on_stack = checkpoint.stack > 0;
        let mark = |tracks: &mut BTreeMap<String, Vec<Checkpoint>>| {
            let track = tracks.entry(player_id.to_string()).or_default();
            track.push(checkpoint.clone());
            if track.len() > 2 * MAX_LOOP_PERIOD + 1 {
                track.remove(0);
            }
        };
        mark(&mut self.stack_checkpoints);
        if !on_stack {
            mark(&mut self.checkpoints);
        }
        let tracks = if on_stack {
            &self.stack_checkpoints
        } else {
            &self.checkpoints
        };
        // The shortest period wins, so a period-1 loop keeps its body.
        self.offer = tracks.get(player_id).and_then(|track| {
            (1..=MAX_LOOP_PERIOD)
                .find_map(|period| repeated_cycle(&self.log, track, player_id, period, on_stack))
        });
        self.offer.is_some()
    }

    /// See `LoopShortcutDecisionProvider::tell_unlisted_actions`.
    pub(in crate::engine) fn tell_unlisted_actions(&mut self, actions: Option<BTreeSet<String>>) {
        self.inner.tell_unlisted_actions(actions);
    }

    /// The answer a repeated action's iteration reuses for `player_id`'s
    /// priority decision now.
    pub(in crate::engine) fn reused_priority_action(
        &self,
        state: &GameState,
        player_id: &str,
    ) -> Option<&LegalAction> {
        self.inner.reused_priority_action(state, player_id)
    }

    /// Starts replaying the offer's body for `iterations` cycles from the
    /// current checkpoint of its looping player. `unlisted` holds the option
    /// identities of the players whose recorded decisions were not listed.
    pub(in crate::engine) fn start_replay(
        &mut self,
        state: &GameState,
        offer: LoopOffer,
        iterations: usize,
        breakpoints: &BTreeMap<String, BTreeSet<LoopBreakpoint>>,
        unlisted: &BTreeMap<String, BTreeSet<String>>,
        rng_peek: u64,
        negotiation: Value,
    ) {
        // A player that only passes gets its priority back as soon as it can
        // do something it could not when it chose to pass.
        let mut breakpoints = breakpoints.clone();
        if offer.only_passes() {
            breakpoints.insert(
                offer.player_id.clone(),
                BTreeSet::from([LoopBreakpoint::NewLegalAction]),
            );
        }
        let LoopOffer {
            player_id: looper,
            body,
            period,
            kind,
            needs_effect,
            base,
            snapshot,
            maximum: _,
            makes_progress: _,
        } = offer;
        let watches = breakpoints
            .iter()
            .filter_map(|(player_id, breakpoints)| {
                let player = state
                    .players
                    .iter()
                    .find(|player| &player.id == player_id)?;
                Some(DefenderWatch {
                    player_id: player_id.clone(),
                    breakpoints: breakpoints.clone(),
                    baseline_actions: body
                        .iter()
                        .filter(|step| &step.player_id == player_id)
                        .flat_map(|step| &step.option_identities)
                        .chain(unlisted.get(player_id).into_iter().flatten())
                        .cloned()
                        .collect(),
                    life: player.life,
                    graveyard: player
                        .graveyard
                        .iter()
                        .map(|card| card.instance_id.clone())
                        .collect(),
                    events_from: state.events.len(),
                    fired: None,
                })
            })
            .collect();
        self.restart_recording();
        self.inner.end_reused_choices();
        self.replay = Some(LoopReplay {
            looper,
            body,
            period,
            kind,
            body_base: base,
            cycle_base: stack_size(state),
            needs_effect,
            snapshot,
            without_effect: false,
            requested: iterations,
            completed: 0,
            cursor: 0,
            watches,
            first_event_sequence: state.events.len() + 1,
            rng_peek,
            negotiation,
        });
    }

    /// Ends the replay; the current decision goes back to its player.
    pub(in crate::engine) fn stop_replay(
        &mut self,
        state: &GameState,
        reason: &str,
        breakpoint: Option<(&str, LoopBreakpoint)>,
    ) {
        let Some(replay) = self.replay.take() else {
            return;
        };
        self.restart_recording();
        let mut detail = json!({
            "loopingPlayerId": replay.looper,
            "requestedIterations": replay.requested,
            "performedIterations": replay.completed,
            "stopReason": reason,
            "bodyLength": replay.body.len(),
            "loopPeriod": replay.period,
            "firstEventSequence": replay.first_event_sequence,
            "lastEventSequence": state.events.len(),
            "negotiation": replay.negotiation,
        });
        if let Some((player_id, breakpoint)) = breakpoint {
            detail["breakpoint"] = json!({
                "playerId": player_id,
                "kind": breakpoint.name(),
            });
        }
        self.summary = Some(LoopShortcutSummary {
            looper: replay.looper,
            detail,
        });
    }

    fn update_watches(replay: &mut LoopReplay, state: &GameState) {
        for watch in &mut replay.watches {
            if watch.fired.is_some() {
                continue;
            }
            let Some(player) = state
                .players
                .iter()
                .find(|player| player.id == watch.player_id)
            else {
                continue;
            };
            let events = state.events.get(watch.events_from..).unwrap_or_default();
            watch.events_from = state.events.len();
            watch.fired = if watch.breakpoints.contains(&LoopBreakpoint::Draw)
                && events.iter().any(|event| {
                    event.kind == "cardDrawn"
                        && event.player_id.as_deref() == Some(watch.player_id.as_str())
                }) {
                Some(LoopBreakpoint::Draw)
            } else if watch.breakpoints.contains(&LoopBreakpoint::CardToGraveyard)
                && player
                    .graveyard
                    .iter()
                    .any(|card| !watch.graveyard.contains(&card.instance_id))
            {
                Some(LoopBreakpoint::CardToGraveyard)
            } else if watch.breakpoints.contains(&LoopBreakpoint::LifeChange)
                && player.life != watch.life
            {
                Some(LoopBreakpoint::LifeChange)
            } else {
                None
            };
        }
    }

    /// The recorded answer to `request`, or `None` once the replay stopped
    /// (or none is active) and the decision must be asked.
    fn replay_answer(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Option<RecordedAnswer> {
        let outcome = Self::replay_outcome(self.replay.as_mut()?, state, request, None);
        match outcome {
            Ok(answer) => Some(answer),
            Err((reason, breakpoint)) => {
                let breakpoint = breakpoint
                    .as_ref()
                    .map(|(player_id, breakpoint)| (player_id.as_str(), *breakpoint));
                self.stop_replay(state, reason, breakpoint);
                None
            }
        }
    }

    /// The recorded answer to `request`, or why the replay must stop there.
    fn replay_outcome(
        replay: &mut LoopReplay,
        state: &GameState,
        request: &EngineDecisionRequest,
        identities: Option<&BTreeSet<String>>,
    ) -> Result<RecordedAnswer, ReplayStop> {
        Self::update_watches(replay, state);
        let priority = request.kind == DecisionKind::Priority;
        let ends_cycle = priority && replay.ends_cycle(state, &request.player_id);
        let checkpoint =
            ends_cycle || priority && state.stack.is_empty() && request.player_id == replay.looper;
        if ends_cycle {
            replay.completed += 1;
            replay.cursor = 0;
            replay.cycle_base = stack_size(state);
            if replay.completed >= replay.requested {
                return Err(("completed", None));
            }
            if replay.without_effect {
                return Err(("noFurtherEffect", None));
            }
        }
        // A fired breakpoint stops at the defender's next priority decision,
        // or at the end of the iteration if that defender is not asked.
        let fired = replay.watches.iter().find_map(|watch| {
            let reaches_player =
                request.kind == DecisionKind::Priority && request.player_id == watch.player_id;
            watch
                .fired
                .filter(|_| reaches_player || checkpoint)
                .map(|breakpoint| (watch.player_id.clone(), breakpoint))
        });
        let new_action = (request.kind == DecisionKind::Priority)
            .then(|| {
                replay.watches.iter().find(|watch| {
                    watch.player_id == request.player_id
                        && watch.breakpoints.contains(&LoopBreakpoint::NewLegalAction)
                        && !match identities {
                            Some(identities) => identities.is_subset(&watch.baseline_actions),
                            None => option_identities(request).is_subset(&watch.baseline_actions),
                        }
                })
            })
            .flatten()
            .map(|watch| (watch.player_id.clone(), LoopBreakpoint::NewLegalAction));
        if let Some(breakpoint) = fired.or(new_action) {
            return Err(("breakpoint", Some(breakpoint)));
        }
        let step = replay.body.get(replay.cursor).filter(|step| {
            step.player_id == request.player_id
                && step.kind == request.kind
                && step.signature == request_signature(request)
                && replay.at_recorded_stack(step, state, replay.cycle_base)
        });
        let Some(step) = step else {
            return Err(("divergence", None));
        };
        let answer = step.answer.clone();
        replay.cursor += 1;
        Ok(answer)
    }

    fn record(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
        answer: RecordedAnswer,
        label: String,
        chosen: Option<&LegalAction>,
    ) {
        if self.replay.is_some() {
            return;
        }
        self.log.push(RecordedStep {
            player_id: request.player_id.clone(),
            kind: request.kind.clone(),
            signature: request_signature(request),
            stack: stack_size(state),
            top: stack_top_identity(state),
            answer,
            label,
            action_id: chosen.map(|action| action.id.clone()).unwrap_or_default(),
            option_identities: option_identities(request),
            source: chosen.and_then(|action| action.card_instance_id.clone()),
            statement: chosen.map(ActionSelection::restating).unwrap_or_default(),
            option_sources: option_sources(request),
        });
    }
}

impl DecisionProvider for LoopProtocol<'_> {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        // A chance outcome is the client's, never part of a loop protocol.
        if request.kind == DecisionKind::Chance {
            return self.ask(|inner| inner.choose(state, request));
        }
        if let Some(answer) = self.replay_answer(state, request) {
            let index = match &answer {
                RecordedAnswer::Option(key) => {
                    let matches = request
                        .options
                        .iter()
                        .enumerate()
                        .filter(|(_, option)| &loop_action_key(option) == key)
                        .map(|(index, _)| index)
                        .collect::<Vec<_>>();
                    (matches.len() == 1).then(|| matches[0])
                }
                _ => None,
            };
            if let Some(index) = index {
                return Ok(index);
            }
            self.stop_replay(state, "divergence", None);
        }
        let index = self.ask(|inner| inner.choose(state, request))?;
        if let Some(selected) = request.options.get(index) {
            self.record(
                state,
                request,
                RecordedAnswer::Option(loop_action_key(selected)),
                selected.label.clone(),
                Some(selected),
            );
        }
        Ok(index)
    }

    fn choose_number(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        if let Some(answer) = self.replay_answer(state, request) {
            if let RecordedAnswer::Number(value) = answer
                && decision_number_bounds(request)
                    .is_some_and(|(minimum, maximum)| (minimum..=maximum).contains(&value))
            {
                return Ok(value);
            }
            self.stop_replay(state, "divergence", None);
        }
        let value = self.ask(|inner| inner.choose_number(state, request))?;
        self.record(
            state,
            request,
            RecordedAnswer::Number(value),
            value.to_string(),
            None,
        );
        Ok(value)
    }

    fn choose_card_instance_ids(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<Vec<String>, EngineError> {
        if let Some(answer) = self.replay_answer(state, request) {
            if let RecordedAnswer::Cards(cards) = answer {
                return Ok(cards);
            }
            self.stop_replay(state, "divergence", None);
        }
        let cards = self.ask(|inner| inner.choose_card_instance_ids(state, request))?;
        self.record(
            state,
            request,
            RecordedAnswer::Cards(cards.clone()),
            cards.join(", "),
            None,
        );
        Ok(cards)
    }

    fn choose_card_name(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<String, EngineError> {
        if let Some(answer) = self.replay_answer(state, request) {
            if let RecordedAnswer::Name(name) = answer {
                return Ok(name);
            }
            self.stop_replay(state, "divergence", None);
        }
        let name = self.ask(|inner| inner.choose_card_name(state, request))?;
        self.record(
            state,
            request,
            RecordedAnswer::Name(name.clone()),
            name.clone(),
            None,
        );
        Ok(name)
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
        self.inner
            .begin_loop_shortcut(player_id, action_id, additional_iterations);
    }

    fn begin_loop_iteration(&mut self, player_id: &str, action_id: &str) {
        self.inner.begin_loop_iteration(player_id, action_id);
    }

    fn choose_loop_shortcut_policy(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.inner.choose_loop_shortcut_policy(state, request)
    }
}
