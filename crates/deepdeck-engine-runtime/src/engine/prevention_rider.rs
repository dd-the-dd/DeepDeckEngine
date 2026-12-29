//! The additional effect of a static damage prevention (CR 615.5).
//!
//! `prevent that damage and EFFECT`: the effect happens immediately after
//! the event the prevention modified, never as a stack object. The
//! prevention happens while a damage event is prepared, so its rider is
//! queued with the published prevention and performed once the simultaneous
//! event it belongs to is over: one instruction, one combat damage step, or
//! one damage event outside any of them. Until then the state the other
//! simultaneous damage reads is unchanged (one counter protects from every
//! attacker of the step).
//!
//! `If damage would be dealt ...` applies once to the simultaneous damage of
//! all sources and reads its total; `If a source would deal damage ...`
//! (`perSource`) applies to each source's damage. A rider still happens for
//! damage that can't be prevented, with nothing prevented (CR 615.12),
//! unless its text asks for damage prevented this way
//! (`requiresPrevention`). The effect reads two amounts: `damageAmount`, the
//! damage the prevention applied to (`that many`), and
//! `damagePreventedAmount`, the part it prevented.
use serde::Deserialize;

use super::replacement_pipeline::RequiredReplacementChoiceProvider;
use super::*;

/// Decision id of the damage the prevention applied to (`that many`).
const REPLACED_DAMAGE: &str = "damageAmount";
/// Decision id of the part it prevented (`damage prevented this way`).
const PREVENTED_DAMAGE: &str = "damagePreventedAmount";
/// Preventions whose effects prevent each other's damage never end; the
/// engine stops them with an error instead.
const MAX_NESTED_RIDERS: usize = 32;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct PreventionRider {
    /// The effect program, a nonempty array.
    pub effects: Value,
    #[serde(default)]
    pub per_source: bool,
    #[serde(default)]
    pub requires_prevention: bool,
}

pub(super) fn prevention_rider_supported(rider: &PreventionRider) -> bool {
    rider
        .effects
        .as_array()
        .is_some_and(|effects| !effects.is_empty() && effects.iter().all(effect_supported))
}

pub(super) fn prevention_rider_value_supported(rider: &Value) -> bool {
    serde_json::from_value::<PreventionRider>(rider.clone())
        .is_ok_and(|rider| prevention_rider_supported(&rider))
}

/// One applied rider waiting for the end of its simultaneous event.
#[derive(Clone, Debug)]
pub(super) struct QueuedPreventionRider {
    /// The simultaneous event; assigned when the prevention is published.
    batch: Option<u64>,
    program_id: String,
    rider: PreventionRider,
    /// The object whose static ability prevented the damage.
    card: CardInstance,
    target: TargetRef,
    damage_source: String,
    damage_source_controller: Option<String>,
    replaced: i32,
    prevented: i32,
}

impl QueuedPreventionRider {
    /// The rider of one prevention applied to `replaced` damage, of which it
    /// prevented `prevented`; `None` when its text asks for prevented damage
    /// and nothing was prevented.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        program_id: &str,
        rider: &PreventionRider,
        card: &CardInstance,
        target: &TargetRef,
        damage_source: &str,
        damage_source_controller: Option<&str>,
        replaced: i32,
        prevented: i32,
    ) -> Option<Self> {
        (prevented > 0 || !rider.requires_prevention).then(|| Self {
            batch: None,
            program_id: program_id.to_string(),
            rider: rider.clone(),
            card: card.clone(),
            target: target.clone(),
            damage_source: damage_source.to_string(),
            damage_source_controller: damage_source_controller.map(str::to_string),
            replaced,
            prevented,
        })
    }

    /// Whether both are one application of one prevention effect.
    fn same_application(&self, other: &Self) -> bool {
        self.batch == other.batch
            && self.program_id == other.program_id
            && self.target == other.target
            && (!self.rider.per_source || self.damage_source == other.damage_source)
    }
}

impl GameEngine {
    /// The rider of a created prevention shield that prevents `amount`
    /// damage. The effect's controller performs it, whatever became of the
    /// object that created the shield (CR 611.2c).
    pub(super) fn shield_prevention_rider(
        &self,
        shield: &Value,
        target: &TargetRef,
        damage_source: &str,
        damage_source_controller: Option<&str>,
        amount: i32,
    ) -> Result<Option<QueuedPreventionRider>, EngineError> {
        let Some(rider) = shield.get("rider") else {
            return Ok(None);
        };
        let rider = serde_json::from_value::<PreventionRider>(rider.clone())
            .map_err(|error| EngineError::new(format!("invalid prevention rider: {error}")))?;
        let source_id = shield["riderSourceId"].as_str().unwrap_or_default();
        let mut card = self
            .permanent_position(source_id)
            .map(|(player, index)| &self.state.players[player].battlefield[index])
            .or_else(|| self.card_outside_battlefield(source_id))
            .or_else(|| {
                self.state
                    .stack
                    .iter()
                    .map(|object| &object.card)
                    .find(|card| card.instance_id == source_id)
            })
            .cloned()
            // A copy of a spell or a token ceased to exist (CR 111.7,
            // 707.10a): its last known information (CR 608.2h).
            .or_else(|| serde_json::from_value(shield["riderSourceCard"].clone()).ok())
            .ok_or_else(|| EngineError::new("a prevention shield has lost its source object"))?;
        if let Some(controller) = shield["riderControllerId"].as_str() {
            card.controller = controller.to_string();
        }
        Ok(QueuedPreventionRider::new(
            &format!("damagePreventionShield:{}", shield["shieldId"]),
            &rider,
            &card,
            target,
            damage_source,
            damage_source_controller,
            amount,
            amount,
        ))
    }

    /// Queues one published rider in the open simultaneous event, adding its
    /// amount to the application it belongs to.
    pub(super) fn queue_prevention_rider(&mut self, mut rider: QueuedPreventionRider) {
        rider.batch = self.event_batches.current_damage_batch();
        let queued = self.event_batches.prevention_riders_mut();
        if let Some(application) = queued
            .iter_mut()
            .find(|application| application.same_application(&rider))
        {
            application.replaced = application.replaced.saturating_add(rider.replaced);
            application.prevented = application.prevented.saturating_add(rider.prevented);
        } else {
            queued.push(rider);
        }
    }

    fn take_prevention_riders(&mut self, batch: Option<u64>) -> Vec<QueuedPreventionRider> {
        let queued = self.event_batches.prevention_riders_mut();
        let (taken, kept) = std::mem::take(queued)
            .into_iter()
            .partition::<Vec<_>, _>(|rider| rider.batch == batch);
        *queued = kept;
        taken
    }

    /// Performs the riders of the simultaneous event `batch`, which is over.
    /// An event that failed performs none.
    pub(super) fn finish_prevention_riders(
        &mut self,
        batch: Option<u64>,
        event_succeeded: bool,
        provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        let riders = self.take_prevention_riders(batch);
        if !event_succeeded || riders.is_empty() {
            return Ok(());
        }
        let mut provider = RequiredReplacementChoiceProvider(provider);
        if self.event_batches.prevention_rider_depth >= MAX_NESTED_RIDERS {
            return Err(EngineError::new(
                "the additional effects of damage preventions replace each other without end",
            ));
        }
        self.event_batches.prevention_rider_depth += 1;
        let result = riders
            .into_iter()
            .try_for_each(|rider| self.perform_prevention_rider(rider, &mut provider));
        self.event_batches.prevention_rider_depth -= 1;
        result
    }

    fn perform_prevention_rider(
        &mut self,
        rider: QueuedPreventionRider,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let mut decisions = BTreeMap::from([
            (REPLACED_DAMAGE.to_string(), json!(rider.replaced)),
            (PREVENTED_DAMAGE.to_string(), json!(rider.prevented)),
        ]);
        match &rider.target {
            TargetRef::Player { player_id } => {
                decisions.insert("triggeringPlayerId".to_string(), json!(player_id));
            }
            TargetRef::Permanent { instance_id } => {
                decisions.insert("triggeringPermanentId".to_string(), json!(instance_id));
                if let Some((player, index)) = self.permanent_position(instance_id) {
                    decisions.insert(
                        "triggeringPermanentController".to_string(),
                        json!(self.state.players[player].battlefield[index].controller),
                    );
                }
                self.capture_event_object(&mut decisions);
            }
            TargetRef::Card { .. } | TargetRef::StackObject { .. } => {}
        }
        if let Some(controller) = &rider.damage_source_controller {
            decisions.insert(
                damage_events::DAMAGE_SOURCE_CONTROLLER.to_string(),
                json!(controller),
            );
        }
        let controller = rider.card.controller.clone();
        let card = self
            .permanent_position(&rider.card.instance_id)
            .map(|(player, index)| self.state.players[player].battlefield[index].clone())
            .unwrap_or(rider.card);
        let stack_object = StackObject {
            id: format!("prevention-rider:{}", rider.program_id),
            controller,
            card,
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: Some("replacementEffect".to_string()),
            ability_rule: None,
            decisions: decisions.clone(),
            targets: BTreeMap::new(),
        };
        let mut bindings = BTreeMap::new();
        self.execute_effects(
            &rider.rider.effects,
            &stack_object,
            &mut bindings,
            &mut decisions,
            provider,
        )
    }
}
