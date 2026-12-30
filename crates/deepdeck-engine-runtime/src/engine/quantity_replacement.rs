//! Scoped, ordered replacement programs for event quantities.
//!
//! A quantity leaf is meaningful only during this event. Source predicates,
//! recipient predicates and arithmetic stay separate from the primitive that
//! eventually creates tokens or places counters. No Oracle text is interpreted.

use serde::Deserialize;
use serde_json::Value;

use super::numeric_evaluation::{IntegerRounding, checked_integer_arithmetic};
use super::replacement_pipeline::{ReplacementOrder, ReplacementProposal};
use super::{
    CardDefinition, CardInstance, DecisionProvider, EngineDecisionRequest, EngineError, GameEngine,
    card_filter_supported, matches_card_filter, permanent_filter_supported, value_kind,
};

/// Private engine checkpoint scope. It is neither game state nor Oracle IR.
/// The counter is test-only and records only global checkpoints owned here.
#[derive(Clone, Default)]
pub(super) struct QuantityTransactionState {
    in_progress: bool,
    failure: Option<String>,
    preflight_open: bool,
    #[cfg(test)]
    preflights: usize,
    #[cfg(test)]
    snapshots: usize,
}

/// Compatibility adapter for engine entry points whose caller did not supply
/// a chooser. It can execute deterministic replacements but refuses ambiguity.
pub(super) struct OptionalQuantityProvider<'a>(pub Option<&'a mut dyn DecisionProvider>);
impl DecisionProvider for OptionalQuantityProvider<'_> {
    fn choose(
        &mut self,
        state: &super::GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        self.0
            .as_mut()
            .ok_or_else(|| {
                EngineError::new("quantity replacement requires an explicit decision provider")
            })?
            .choose(state, request)
    }

    fn imposes_chance(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|provider| provider.imposes_chance())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum QuantityOrigin {
    Effect,
    Cost,
    RuleAction,
}

#[derive(Clone, Copy)]
pub(super) enum QuantityRecipient<'a> {
    Permanent {
        permanent: &'a CardInstance,
        counter: &'a str,
    },
    Token {
        controller: &'a str,
        definition: &'a CardDefinition,
    },
    /// A player performing a quantity action on their own cards: the
    /// player who mills (CR 701.17a).
    Mill { player: &'a str },
    /// Counters put on a player (CR 122.1): poison, energy, experience...
    Player { player: &'a str, counter: &'a str },
}

impl<'a> QuantityRecipient<'a> {
    fn controller(self) -> &'a str {
        match self {
            Self::Permanent { permanent, .. } => &permanent.controller,
            Self::Token { controller, .. } => controller,
            Self::Mill { player } | Self::Player { player, .. } => player,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct QuantityEvent<'a> {
    pub amount: i32,
    pub origin: QuantityOrigin,
    /// The player who performs the event: who puts the counters, creates
    /// the tokens or mills (CR 122.6, 111.2). `None` when the producer does
    /// not know it; a performer pattern then does not match.
    pub performer: Option<&'a str>,
    pub recipient: QuantityRecipient<'a>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct QuantityResolution {
    pub amount: i32,
    pub original_origin: QuantityOrigin,
    pub effective_origin: QuantityOrigin,
    /// Stable identities, including separate identical modifiers on one source.
    pub applied: Vec<String>,
}

/// Arithmetic over one event's quantity, shared by every event-quantity
/// replacement (counters, tokens, damage).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum QuantityExpression {
    EventQuantity,
    Integer {
        value: i32,
    },
    Add {
        left: Box<Self>,
        right: Box<Self>,
    },
    Subtract {
        left: Box<Self>,
        right: Box<Self>,
    },
    Multiply {
        left: Box<Self>,
        right: Box<Self>,
    },
    Divide {
        left: Box<Self>,
        right: Box<Self>,
        round: IntegerRounding,
    },
}

impl QuantityExpression {
    pub(super) fn evaluate(&self, quantity: i32) -> Result<i32, EngineError> {
        let (operation, left, right, round) = match self {
            Self::EventQuantity => return Ok(quantity),
            Self::Integer { value } => return Ok(*value),
            Self::Add { left, right } => ("add", left, right, None),
            Self::Subtract { left, right } => ("subtract", left, right, None),
            Self::Multiply { left, right } => ("multiply", left, right, None),
            Self::Divide { left, right, round } => ("divide", left, right, Some(*round)),
        };
        checked_integer_arithmetic(
            operation,
            left.evaluate(quantity)?,
            right.evaluate(quantity)?,
            round,
        )
        .ok_or_else(|| {
            EngineError::new(
                "quantity replacement arithmetic is undefined or exceeds its integer bound",
            )
        })
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum EventKind {
    CounterPlacement,
    TokenCreation,
    Mill,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum OriginFilter {
    Any,
    Effect,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EventPattern {
    kind: EventKind,
    origin: OriginFilter,
    minimum: i32,
    player: Value,
    #[serde(default)]
    recipient_kind: Option<String>,
    #[serde(default, rename = "where")]
    predicate: Option<Value>,
    #[serde(default)]
    counter: Option<String>,
    /// `another creature you control`: a recipient other than the source.
    #[serde(default)]
    exclude_source: bool,
    /// `on this creature`: the source itself as the recipient.
    #[serde(default)]
    object: Option<Value>,
    /// `PLAYER would put counters ...`: the player who puts them (CR
    /// 122.6), apart from the recipient's controller.
    #[serde(default)]
    performer: Option<Value>,
}

/// What a counter-placement pattern admits as its recipient (CR 122.1).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CounterRecipientKind {
    Permanent,
    Player,
    PermanentOrPlayer,
}

impl CounterRecipientKind {
    fn parse(kind: Option<&str>) -> Option<Self> {
        match kind? {
            "permanent" => Some(Self::Permanent),
            "player" => Some(Self::Player),
            "permanentOrPlayer" => Some(Self::PermanentOrPlayer),
            _ => None,
        }
    }

    fn admits_permanents(self) -> bool {
        self != Self::Player
    }

    fn admits_players(self) -> bool {
        self != Self::Permanent
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Program {
    kind: String,
    event: EventPattern,
    quantity: QuantityExpression,
}

fn source_player_pattern_supported(reference: &Value) -> bool {
    match value_kind(reference) {
        Some("abilityController" | "eachPlayer" | "controllerOfAttachedPermanent") => true,
        Some("controllerOf") => matches!(
            value_kind(&reference["object"]),
            Some("self" | "abilitySource")
        ),
        Some("opponentsOf") => source_player_pattern_supported(&reference["player"]),
        _ => false,
    }
}

fn no_external_numeric_bindings(value: &Value) -> bool {
    match value {
        Value::Object(object) => {
            !matches!(
                value_kind(value),
                Some("decisionResult" | "sourceCastXValue" | "eventQuantity")
            ) && object.values().all(no_external_numeric_bindings)
        }
        Value::Array(values) => values.iter().all(no_external_numeric_bindings),
        _ => true,
    }
}

fn parse_program(modifier: &Value) -> Option<Program> {
    let program: Program = serde_json::from_value(modifier.clone()).ok()?;
    if program.kind != "replaceEventQuantity"
        || program.event.minimum < 1
        || !source_player_pattern_supported(&program.event.player)
        || program.event.predicate.as_ref().is_some_and(|filter| {
            let supported = match program.event.kind {
                EventKind::CounterPlacement => permanent_filter_supported(filter),
                EventKind::TokenCreation => card_filter_supported(filter),
                // A mill event names no object.
                EventKind::Mill => false,
            };
            !supported || !no_external_numeric_bindings(filter)
        })
    {
        return None;
    }
    if program
        .event
        .object
        .as_ref()
        .is_some_and(|object| value_kind(object) != Some("self"))
        || ((program.event.object.is_some() || program.event.exclude_source)
            && !matches!(program.event.kind, EventKind::CounterPlacement))
    {
        return None;
    }
    if program
        .event
        .performer
        .as_ref()
        .is_some_and(|performer| !source_player_pattern_supported(performer))
        || (program.event.performer.is_some()
            && !matches!(program.event.kind, EventKind::CounterPlacement))
    {
        return None;
    }
    match program.event.kind {
        EventKind::CounterPlacement => {
            let Some(recipient) =
                CounterRecipientKind::parse(program.event.recipient_kind.as_deref())
            else {
                return None;
            };
            // A player recipient is no object: the source and the source
            // exclusion name permanents only (CR 122.1).
            if (recipient == CounterRecipientKind::Player
                && (program.event.object.is_some()
                    || program.event.exclude_source
                    || program.event.predicate.is_some()))
                || program
                    .event
                    .counter
                    .as_ref()
                    .is_some_and(|name| name.trim().is_empty())
            {
                return None;
            }
        }
        EventKind::TokenCreation => {
            if program.event.recipient_kind.is_some() || program.event.counter.is_some() {
                return None;
            }
        }
        // CR 701.17a: the milling player is the event's only party; the
        // mill a cost or an effect performs is the same event.
        EventKind::Mill => {
            if program.event.recipient_kind.is_some()
                || program.event.counter.is_some()
                || !matches!(program.event.origin, OriginFilter::Any)
            {
                return None;
            }
        }
    }
    Some(program)
}

pub(super) fn quantity_modifier_supported(modifier: &Value) -> Option<bool> {
    (value_kind(modifier) == Some("replaceEventQuantity"))
        .then(|| parse_program(modifier).is_some())
}

/// `Until end of turn, if one or more tokens would be created under your
/// control, ...`: an effect-created quantity replacement (CR 611.2a) whose
/// program is the static one's, through this turn.
pub(super) fn created_quantity_replacement_supported(effect: &Value) -> bool {
    parse_program(&effect["program"]).is_some()
        && value_kind(&effect["duration"]) == Some("untilEndOfCurrentTurn")
}

struct ApplicableProgram {
    source: CardInstance,
    program: Program,
}

impl GameEngine {
    /// Void observer adapters retain the FIRST error in the existing outer
    /// transaction. This is an abort, never a successful zero quantity.
    pub(super) fn defer_quantity_failure(&mut self, error: EngineError) {
        if self.quantity_transaction.failure.is_none() {
            self.quantity_transaction.failure = Some(error.to_string());
        }
    }

    pub(super) fn check_quantity_failure(&self) -> Result<(), EngineError> {
        match &self.quantity_transaction.failure {
            Some(message) => Err(EngineError::new(message.clone())),
            None => Ok(()),
        }
    }

    pub(super) fn quantity_transaction_in_progress(&self) -> bool {
        self.quantity_transaction.in_progress
    }

    /// The outermost active-quantity producer owns one checkpoint. Nested
    /// producers borrow that scope; their caller must propagate every error.
    pub(super) fn with_quantity_transaction<T>(
        &mut self,
        work: impl FnOnce(&mut Self) -> Result<T, EngineError>,
    ) -> Result<T, EngineError> {
        self.with_quantity_preflight(false, work)
    }

    pub(super) fn quantity_preflight_in_progress(&self) -> bool {
        self.quantity_transaction.preflight_open
    }

    /// One conservative analysis at the outer program boundary, including a
    /// passive scope when analysis proves that no checkpoint is required.
    pub(super) fn with_quantity_preflight<T>(
        &mut self,
        extra_risk: bool,
        work: impl FnOnce(&mut Self) -> Result<T, EngineError>,
    ) -> Result<T, EngineError> {
        self.check_quantity_failure()?;
        if self.quantity_transaction.in_progress {
            return self.with_replacement_checkpoint(false, work);
        }
        if self.quantity_transaction.preflight_open {
            return work(self);
        }
        #[cfg(test)]
        {
            self.quantity_transaction.preflights =
                self.quantity_transaction.preflights.saturating_add(1);
        }
        let required = extra_risk || self.quantity_known_sources_may_enable();
        self.quantity_transaction.preflight_open = true;
        let result = self.with_replacement_checkpoint(required, work);
        self.quantity_transaction.preflight_open = false;
        result
    }

    #[cfg(test)]
    pub(super) fn quantity_preflight_count(&self) -> usize {
        self.quantity_transaction.preflights
    }

    /// Reuse a checkpoint already required by linked movement or source-cost
    /// atomicity as well. This creates no new transaction for unrelated work.
    pub(super) fn with_replacement_checkpoint<T>(
        &mut self,
        required: bool,
        work: impl FnOnce(&mut Self) -> Result<T, EngineError>,
    ) -> Result<T, EngineError> {
        self.check_quantity_failure()?;
        if self.quantity_transaction.in_progress {
            let result = work(self).and_then(|value| {
                self.check_quantity_failure()?;
                Ok(value)
            });
            if let Err(error) = &result
                && self.quantity_transaction.failure.is_none()
            {
                self.quantity_transaction.failure = Some(error.to_string());
            }
            return result;
        }
        if !required {
            return work(self).and_then(|value| {
                self.check_quantity_failure()?;
                Ok(value)
            });
        }
        let checkpoint = super::resolution_checkpoint::ResolutionCheckpoint::capture(self);
        #[cfg(test)]
        let snapshots = self.quantity_transaction.snapshots.saturating_add(1);
        self.quantity_transaction.in_progress = true;
        self.quantity_transaction.failure = None;
        let mut result = work(self);
        if result.is_ok()
            && let Some(failure) = self.quantity_transaction.failure.take()
        {
            result = Err(EngineError::new(format!(
                "replacement transaction aborted after nested failure: {failure}"
            )));
        }
        if result.is_err() {
            checkpoint.rollback(self);
        }
        self.quantity_transaction.in_progress = false;
        self.quantity_transaction.failure = None;
        #[cfg(test)]
        {
            self.quantity_transaction.snapshots = snapshots;
        }
        result
    }

    #[cfg(test)]
    pub(super) fn quantity_snapshot_count(&self) -> usize {
        self.quantity_transaction.snapshots
    }

    pub(super) fn quantity_replacements_active(&self) -> bool {
        self.shared_battlefield_static_modifiers()
            .iter()
            .any(|(_, m)| value_kind(m) == Some("replaceEventQuantity"))
            || self
                .state
                .rule_modifiers
                .iter()
                .any(|modifier| self.created_quantity_replacement_active(modifier))
    }

    fn created_quantity_replacement_active(&self, modifier: &Value) -> bool {
        value_kind(modifier) == Some("createdQuantityReplacement")
            && modifier["expiresAfterTurn"].as_u64() == Some(u64::from(self.state.turn_number))
    }

    /// Installs an effect-created quantity replacement for the controller
    /// of the resolving object, through this turn (CR 611.2a).
    pub(super) fn install_created_quantity_replacement(
        &mut self,
        effect: &Value,
        stack_object: &super::StackObject,
    ) {
        self.state.rule_modifiers.push(serde_json::json!({
            "kind": "createdQuantityReplacement",
            "program": effect["program"].clone(),
            "sourceCardInstanceId": stack_object.card.instance_id.clone(),
            "controllerId": stack_object.controller.clone(),
            "expiresAfterTurn": self.state.turn_number,
        }));
    }

    /// The effect-created quantity replacements in force. Their player
    /// relations read the creating effect's controller, whatever became of
    /// its source since (CR 611.2c); the source's last known card carries
    /// that perspective.
    fn created_quantity_proposals(&self) -> Vec<ReplacementProposal<ApplicableProgram>> {
        self.state
            .rule_modifiers
            .iter()
            .enumerate()
            .filter(|(_, modifier)| self.created_quantity_replacement_active(modifier))
            .filter_map(|(ordinal, modifier)| {
                let program = parse_program(&modifier["program"])?;
                let source_id = modifier["sourceCardInstanceId"].as_str()?;
                let mut source = self
                    .permanent_position(source_id)
                    .map(|(player, index)| &self.state.players[player].battlefield[index])
                    .or_else(|| self.card_outside_battlefield(source_id))?
                    .clone();
                source.controller = modifier["controllerId"].as_str()?.to_string();
                Some(ReplacementProposal {
                    id: format!("{source_id}:createdQuantity:{ordinal}"),
                    source_id: source_id.to_string(),
                    source_name: source.definition.name.clone(),
                    program: ApplicableProgram { source, program },
                })
            })
            .collect()
    }

    /// Preserve the stack source and prepared objects if the provider refuses
    /// a replacement or permission. Ordinary deterministic programs retain
    /// the preflight path without an unconditional engine clone.
    pub(super) fn resolve_top_stack(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let resolution_risk =
            super::resolution_preflight::stack_requires_checkpoint(&self.state.stack);
        let result = self.with_quantity_preflight(resolution_risk, |engine| {
            engine.resolve_top_stack_quantity_inner(provider)
        });
        // What the resolution let a player look at is hidden again.
        self.end_resolution_visibility();
        result
    }

    pub(super) fn resolve_combat_damage_step_with_provider(
        &mut self,
        attacks: &super::BTreeMap<String, super::AttackAssignment>,
        blocks: &super::BTreeMap<String, Vec<String>>,
        assignments: &super::BTreeMap<String, super::BTreeMap<String, i32>>,
        step: super::CombatDamageStep,
        provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        // Combat damage of one step is dealt simultaneously: one event for
        // observers that aggregate a source's damage (CR 510.2, 603.2c).
        let scope = self.begin_event_batch();
        let result = self.with_quantity_transaction(|engine| {
            engine.resolve_combat_damage_step_quantity_inner(
                attacks,
                blocks,
                assignments,
                step,
                provider,
            )
        });
        self.end_event_batch(scope);
        result
    }

    fn quantity_program_matches(
        &self,
        candidate: &ApplicableProgram,
        event: QuantityEvent<'_>,
        amount: i32,
        effective_origin: QuantityOrigin,
    ) -> bool {
        let pattern = &candidate.program.event;
        if amount < pattern.minimum
            || (matches!(pattern.origin, OriginFilter::Effect)
                && effective_origin != QuantityOrigin::Effect)
            || !self.event_player_reference_matches(
                &pattern.player,
                &candidate.source,
                event.recipient.controller(),
            )
        {
            return false;
        }
        // CR 122.6: `you would put counters` names who puts them.
        if let Some(performer) = &pattern.performer
            && !event.performer.is_some_and(|player| {
                self.event_player_reference_matches(performer, &candidate.source, player)
            })
        {
            return false;
        }
        let recipient_kind = CounterRecipientKind::parse(pattern.recipient_kind.as_deref());
        match (pattern.kind, event.recipient) {
            (EventKind::CounterPlacement, QuantityRecipient::Player { counter, .. }) => {
                recipient_kind.is_some_and(CounterRecipientKind::admits_players)
                    && pattern
                        .counter
                        .as_ref()
                        .is_none_or(|wanted| wanted == counter)
            }
            (EventKind::CounterPlacement, QuantityRecipient::Permanent { permanent, counter }) => {
                let is_source = permanent.instance_id == candidate.source.instance_id;
                recipient_kind.is_some_and(CounterRecipientKind::admits_permanents)
                    && !(pattern.exclude_source && is_source)
                    && (pattern.object.is_none() || is_source)
                    && pattern
                        .counter
                        .as_ref()
                        .is_none_or(|wanted| wanted == counter)
                    && pattern.predicate.as_ref().is_none_or(|filter| {
                        self.permanent_matches_effective_filter(permanent, filter)
                    })
            }
            (EventKind::TokenCreation, QuantityRecipient::Token { definition, .. }) => pattern
                .predicate
                .as_ref()
                .is_none_or(|filter| matches_card_filter(definition, filter)),
            (EventKind::Mill, QuantityRecipient::Mill { .. }) => true,
            _ => false,
        }
    }

    /// The number of cards `player_id` mills once every applicable mill
    /// quantity replacement has modified the event (CR 614.1a, 616.1: the
    /// milling player orders them). A mill of no cards is not an event.
    pub(super) fn replaced_mill_count(
        &self,
        player_id: &str,
        count: usize,
        provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<usize, EngineError> {
        let amount = i32::try_from(count).map_err(|_| {
            EngineError::new("a mill quantity exceeds the replacement integer bound")
        })?;
        let resolution = self.resolve_quantity_event(
            QuantityEvent {
                amount,
                origin: QuantityOrigin::Effect,
                performer: Some(player_id),
                recipient: QuantityRecipient::Mill { player: player_id },
            },
            &mut OptionalQuantityProvider(provider),
        )?;
        Ok(usize::try_from(resolution.amount).unwrap_or(0))
    }

    /// The number of `counter` counters `player_id` gets once every
    /// applicable quantity replacement has modified the placement (CR
    /// 122.1, 614.1a); `performer` puts them. The player orders the
    /// replacements (CR 616.1).
    pub(super) fn player_counter_quantity(
        &self,
        player_id: &str,
        counter: &str,
        count: i32,
        performer: &str,
        provider: &mut dyn DecisionProvider,
    ) -> Result<i32, EngineError> {
        self.resolve_quantity_event(
            QuantityEvent {
                amount: count,
                origin: QuantityOrigin::Effect,
                performer: Some(performer),
                recipient: QuantityRecipient::Player {
                    player: player_id,
                    counter,
                },
            },
            provider,
        )
        .map(|resolution| resolution.amount)
    }

    /// Poison counters a damage event puts on `player_id` (infect, toxic) once
    /// every quantity replacement has modified them (CR 120.3b, 122.1,
    /// 614.1a), in the order the damaged player chooses with `provider` (CR
    /// 616.1). The damage source's controller puts the counters.
    pub(super) fn damage_poison_quantity(
        &self,
        player_id: &str,
        count: i32,
        performer: Option<&str>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<i32, EngineError> {
        self.resolve_quantity_event(
            QuantityEvent {
                amount: count,
                origin: QuantityOrigin::Effect,
                performer,
                recipient: QuantityRecipient::Player {
                    player: player_id,
                    counter: "poison",
                },
            },
            provider,
        )
        .map(|resolution| resolution.amount)
    }

    /// Resolve the affected controller's order before the actual producer mutates.
    /// A refused choice leaves the engine's branch accounting unchanged as well.
    pub(super) fn resolve_quantity_event(
        &self,
        event: QuantityEvent<'_>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<QuantityResolution, EngineError> {
        if event.amount <= 0 {
            return Ok(QuantityResolution {
                amount: 0,
                original_origin: event.origin,
                effective_origin: event.origin,
                applied: Vec::new(),
            });
        }
        let prior_sequence = self.branching_decision_sequence.get();
        let result = self.resolve_quantity_event_inner(event, provider);
        if result.is_err() {
            self.branching_decision_sequence.set(prior_sequence);
        }
        result
    }

    fn resolve_quantity_event_inner(
        &self,
        event: QuantityEvent<'_>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<QuantityResolution, EngineError> {
        // Propose -> match -> order -> apply (replacement_pipeline.rs).
        let proposals = self
            .battlefield_static_modifiers()
            .into_iter()
            .enumerate()
            .filter_map(|(ordinal, (source, modifier))| {
                if value_kind(&modifier) != Some("replaceEventQuantity") {
                    return None;
                }
                let program = parse_program(&modifier)?;
                Some(ReplacementProposal {
                    id: format!("{}:quantity:{ordinal}", source.instance_id),
                    source_id: source.instance_id.clone(),
                    source_name: source.definition.name.clone(),
                    program: ApplicableProgram { source, program },
                })
            })
            .chain(self.created_quantity_proposals())
            .collect::<Vec<_>>();
        let mut resolution = QuantityResolution {
            amount: event.amount,
            original_origin: event.origin,
            effective_origin: event.origin,
            applied: Vec::new(),
        };
        let chooser = event.recipient.controller().to_string();
        let order = if self.quantity_order_is_indifferent(&proposals, event) {
            ReplacementOrder::FirstProposed
        } else {
            ReplacementOrder::AffectedChooses {
                player_id: &chooser,
                request_prefix: "quantity-replacement",
                decision_key: "quantityReplacementId",
            }
        };
        let applied = self.run_replacement_pipeline(
            &proposals,
            &mut resolution,
            &order,
            provider,
            |proposal, resolution| {
                resolution.amount > 0
                    && self.quantity_program_matches(
                        &proposal.program,
                        event,
                        resolution.amount,
                        resolution.effective_origin,
                    )
            },
            |proposal, resolution| {
                resolution.amount = proposal
                    .program
                    .program
                    .quantity
                    .evaluate(resolution.amount)?
                    .max(0);
                // CR614.16/616.2: once a replacement creates the modified token or
                // counter event, an effect-only replacement may newly apply even
                // when the original event was a cost or a turn-based action.
                resolution.effective_origin = QuantityOrigin::Effect;
                Ok(())
            },
        )?;
        resolution.applied = applied;
        Ok(resolution)
    }

    /// Whether every order of the replacements that can apply to `event`
    /// gives the same quantity (two doublers, two `plus one`): choosing
    /// between them cannot change the event, so nothing is asked (CR 616.1).
    fn quantity_order_is_indifferent(
        &self,
        proposals: &[ReplacementProposal<ApplicableProgram>],
        event: QuantityEvent<'_>,
    ) -> bool {
        if proposals.len() < 2 {
            return true;
        }
        // What can apply at some amount and origin; the rest never does.
        let programs = proposals
            .iter()
            .filter(|proposal| {
                self.quantity_program_matches(
                    &proposal.program,
                    event,
                    i32::MAX,
                    QuantityOrigin::Effect,
                )
            })
            .map(|proposal| &proposal.program.program)
            .collect::<Vec<_>>();
        programs.len() < 2
            || programs.len() <= MAX_COMPARED_QUANTITY_PROGRAMS
                && single_quantity_outcome(
                    &programs,
                    &mut vec![false; programs.len()],
                    event.amount,
                    event.origin,
                    &mut None,
                )
    }
}

/// Beyond this many replacements of one event their orders are not compared:
/// the affected player is asked.
const MAX_COMPARED_QUANTITY_PROGRAMS: usize = 5;

/// Whether applying the unused `programs` in any order ends on one amount,
/// recorded in `outcome`. An undefined result counts as a difference.
fn single_quantity_outcome(
    programs: &[&Program],
    used: &mut [bool],
    amount: i32,
    origin: QuantityOrigin,
    outcome: &mut Option<i32>,
) -> bool {
    let mut applied = false;
    for index in 0..programs.len() {
        let pattern = &programs[index].event;
        if used[index]
            || amount < pattern.minimum
            || (matches!(pattern.origin, OriginFilter::Effect) && origin != QuantityOrigin::Effect)
        {
            continue;
        }
        applied = true;
        let Ok(next) = programs[index].quantity.evaluate(amount) else {
            return false;
        };
        used[index] = true;
        let single =
            single_quantity_outcome(programs, used, next.max(0), QuantityOrigin::Effect, outcome);
        used[index] = false;
        if !single {
            return false;
        }
    }
    applied || *outcome.get_or_insert(amount) == amount
}

#[cfg(test)]
#[path = "quantity_replacement_tests.rs"]
mod tests;
