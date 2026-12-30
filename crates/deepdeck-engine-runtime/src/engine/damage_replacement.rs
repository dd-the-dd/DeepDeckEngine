//! Static damage-event replacement and prevention programs (CR 614.1a,
//! 615.1a, 616.1).
//!
//! A `replaceDamage` modifier pairs one damage-event pattern (source,
//! recipients, combat kind and an amount guard) with one modification: a new
//! amount or a prevented amount, both arithmetic over the event's quantity.
//! Each program applies at most once to one damage event (CR 614.5). When
//! several apply, the affected player or the affected permanent's controller
//! chooses the order (CR 616.1); applicability is checked again after each
//! application (CR 616.1e). When every order yields the same amount no choice
//! is asked, unless a prevention does something besides (CR 615.5): then the
//! order is asked, for it decides whether that prevention applies. Prevention
//! programs do not apply to damage that can't be prevented, except that such
//! an additional effect still happens (CR 615.12). The prevention shields of
//! resolved effects (CR 615.7) apply to the same event and are ordered with
//! the rest. No Oracle text is interpreted here.
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

use super::prevention_rider::{PreventionRider, prevention_rider_supported};
use super::quantity_replacement::{OptionalQuantityProvider, QuantityExpression};
use super::replacement_pipeline::ReplacementChoiceOption;
use super::{
    CardInstance, EngineError, GameEngine, TargetRef, card_filter_supported, matches_card_filter,
    permanent_filter_supported, value_kind,
};

/// Bounded order analysis: beyond this many positions the order is asked
/// without knowing whether it changes the result, and what each answer leads
/// to is not told with the question.
const MOST_POSITIONS_READ: usize = 4096;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum DamageKind {
    Any,
    Combat,
    Noncombat,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DamagePattern {
    damage: DamageKind,
    #[serde(default)]
    source: Option<Value>,
    #[serde(default)]
    recipients: Option<Vec<Value>>,
    #[serde(default)]
    minimum: Option<i32>,
    #[serde(default)]
    maximum: Option<i32>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum DamageModification {
    ModifyAmount {
        quantity: QuantityExpression,
    },
    Prevent {
        amount: QuantityExpression,
        #[serde(default)]
        rider: Option<PreventionRider>,
    },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DamageProgram {
    kind: String,
    event: DamagePattern,
    replacement: DamageModification,
}

fn player_relation_supported(reference: &Value) -> bool {
    match value_kind(reference) {
        Some("eachPlayer") => true,
        Some("controllerOf") => value_kind(&reference["object"]) == Some("self"),
        Some("opponentsOf" | "playersExcept") => player_relation_supported(&reference["player"]),
        _ => false,
    }
}

fn attached_to_source(selector: &Value) -> bool {
    value_kind(selector) == Some("attachedPermanent")
        && value_kind(&selector["attachment"]) == Some("self")
}

/// A source filter that reads counters (`a creature you control with a
/// +1/+1 counter on it`, CR 122.1): a permanent source is read on its
/// effective state; a spell has no counters (CR 122.1a), so the counter
/// leaf is false for it, which the definition matcher reads. Any other
/// permanent-state leaf (a designation a spell may also have) refuses.
fn counter_source_filter_supported(filter: &Value) -> bool {
    match value_kind(filter) {
        Some("hasCounter") => permanent_filter_supported(filter),
        Some("hasDesignation") => false,
        Some("and" | "or") => filter["operands"].as_array().is_some_and(|operands| {
            !operands.is_empty() && operands.iter().all(counter_source_filter_supported)
        }),
        Some("not") => counter_source_filter_supported(&filter["operand"]),
        _ => card_filter_supported(filter),
    }
}

fn source_selector_supported(selector: &Value) -> bool {
    match value_kind(selector) {
        Some("self") => true,
        Some("attachedPermanent") => attached_to_source(selector),
        Some("objects") => {
            selector.as_object().is_some_and(|fields| {
                fields.keys().all(|key| {
                    matches!(
                        key.as_str(),
                        "kind" | "where" | "domain" | "controller" | "excludeSource"
                    )
                })
            }) && selector.get("where").is_none_or(|filter| {
                card_filter_supported(filter)
                    || (selector.get("domain").is_none() && counter_source_filter_supported(filter))
            }) && selector
                .get("domain")
                .is_none_or(|domain| domain.as_str() == Some("spell"))
                && selector
                    .get("controller")
                    .is_none_or(player_relation_supported)
                && selector.get("excludeSource").is_none_or(Value::is_boolean)
        }
        _ => false,
    }
}

fn recipient_selector_supported(selector: &Value) -> bool {
    match value_kind(selector) {
        Some("self") => true,
        Some("attachedPermanent") => attached_to_source(selector),
        Some("player") => player_relation_supported(&selector["player"]),
        Some("permanents") => {
            selector.as_object().is_some_and(|fields| {
                fields.keys().all(|key| {
                    matches!(
                        key.as_str(),
                        "kind" | "where" | "controller" | "excludeSource"
                    )
                })
            }) && selector.get("where").is_none_or(permanent_filter_supported)
                && selector
                    .get("controller")
                    .is_none_or(player_relation_supported)
                && selector.get("excludeSource").is_none_or(Value::is_boolean)
        }
        _ => false,
    }
}

fn parse_program(modifier: &Value) -> Option<DamageProgram> {
    let program: DamageProgram = serde_json::from_value(modifier.clone()).ok()?;
    let event = &program.event;
    (program.kind == "replaceDamage"
        && event.source.as_ref().is_none_or(source_selector_supported)
        && event.recipients.as_ref().is_none_or(|recipients| {
            !recipients.is_empty() && recipients.iter().all(recipient_selector_supported)
        })
        && event.minimum.is_none_or(|minimum| minimum >= 0)
        && event.maximum.is_none_or(|maximum| maximum >= 0)
        && match &program.replacement {
            DamageModification::Prevent {
                rider: Some(rider), ..
            } => prevention_rider_supported(rider),
            DamageModification::Prevent { rider: None, .. }
            | DamageModification::ModifyAmount { .. } => true,
        })
    .then_some(program)
}

/// A static program whose amount counts the counters on its own source
/// (`that much damage plus an amount of damage equal to the number of fire
/// counters on this enchantment`, CR 614.1a): each count becomes the number
/// the source has as the damage would be dealt.
fn bind_source_counter_counts(amount: &mut Value, source: Option<&CardInstance>) {
    if value_kind(amount) == Some("countCounters")
        && value_kind(&amount["object"]) == Some("self")
        && let Some(counter) = amount["counter"].as_str()
    {
        let count = source
            .and_then(|source| source.counters.get(counter).copied())
            .unwrap_or(0);
        *amount = json!({ "kind": "integer", "value": count });
        return;
    }
    if matches!(
        value_kind(amount),
        Some("add" | "subtract" | "multiply" | "divide")
    ) {
        bind_source_counter_counts(&mut amount["left"], source);
        bind_source_counter_counts(&mut amount["right"], source);
    }
}

fn parse_static_program(modifier: &Value, source: Option<&CardInstance>) -> Option<DamageProgram> {
    let mut modifier = modifier.clone();
    if modifier["replacement"].get("quantity").is_some() {
        bind_source_counter_counts(&mut modifier["replacement"]["quantity"], source);
    }
    parse_program(&modifier)
}

/// Engine coverage of one `replaceDamage` modifier.
/// `If a source you control would deal damage to an opponent this turn,
/// it deals double that damage instead.`: an effect-created damage
/// replacement (CR 611.2a) whose program is the static one's, through this
/// turn.
pub(super) fn created_damage_replacement_supported(effect: &Value) -> bool {
    parse_program(&effect["program"]).is_some()
        && value_kind(&effect["duration"]) == Some("untilEndOfCurrentTurn")
}

pub(super) fn damage_replacement_modifier_supported(modifier: &Value) -> bool {
    parse_static_program(modifier, None).is_some()
}

/// The damage event as the replacement programs observe it.
pub(super) struct DamageEventView<'a> {
    pub target: &'a TargetRef,
    pub source_id: &'a str,
    /// The source object with its characteristics, when the engine knows it.
    pub source_card: Option<&'a CardInstance>,
    pub source_controller: Option<&'a str>,
    /// The source is a resolving spell rather than a permanent (CR 120.3).
    pub source_is_spell: bool,
    pub combat: bool,
}

/// One applied prevention, recorded as a prevention event by the caller.
pub(super) struct AppliedDamagePrevention {
    pub program_id: String,
    /// The damage the prevention applied to.
    pub replaced: i32,
    /// The part it prevented; zero of damage that can't be prevented.
    pub amount: i32,
    /// The prevention's additional effect and the object it comes from.
    pub rider: Option<(PreventionRider, CardInstance)>,
    /// The shield that applied, as it stands in the rule modifiers.
    pub shield: Option<Value>,
}

pub(super) struct DamageReplacementOutcome {
    pub amount: i32,
    pub preventions: Vec<AppliedDamagePrevention>,
    /// Some applied program changed the amount by a modification (not a
    /// prevention); fixed-order legacy amount effects then can't be combined.
    pub modified: bool,
    /// Some applied effect is a program, not a shield.
    pub programs_applied: bool,
    pub applied: Vec<String>,
}

struct ActiveProgram {
    id: String,
    source: CardInstance,
    program: DamageProgram,
}

/// One effect that can apply to a damage event.
enum ActiveEffect {
    Program(Box<ActiveProgram>),
    /// A prevention shield that applies to the event (CR 615.7).
    Shield {
        id: String,
        /// What it can still prevent; `None` is all of the damage.
        remaining: Option<i32>,
        shield: Value,
    },
}

impl ActiveEffect {
    fn shield(shield: Value) -> Self {
        Self::Shield {
            id: format!("damagePreventionShield:{}", shield["shieldId"]),
            remaining: shield["remaining"]
                .as_i64()
                .map(|remaining| i32::try_from(remaining).unwrap_or(i32::MAX)),
            shield,
        }
    }

    fn id(&self) -> &str {
        match self {
            Self::Program(program) => &program.id,
            Self::Shield { id, .. } => id,
        }
    }

    /// The object it comes from and its name; a shield may know neither.
    fn source(&self) -> (String, String) {
        match self {
            Self::Program(program) => (
                program.source.instance_id.clone(),
                program.source.definition.name.to_string(),
            ),
            Self::Shield {
                remaining, shield, ..
            } => (
                shield["riderSourceId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                match remaining {
                    Some(remaining) => format!("the prevention of the next {remaining} damage"),
                    None => "the prevention of all of the damage".to_string(),
                },
            ),
        }
    }

    fn is_shield(&self) -> bool {
        matches!(self, Self::Shield { .. })
    }

    /// Whether it does something besides changing the amount (CR 615.5).
    fn has_rider(&self) -> bool {
        match self {
            Self::Program(program) => program.rider().is_some(),
            Self::Shield { shield, .. } => !shield["rider"].is_null(),
        }
    }

    /// The amount after it, and the part it prevented.
    fn apply(&self, amount: i32, can_prevent: bool) -> Result<(i32, i32), EngineError> {
        match self {
            Self::Program(program) => program.apply(amount, can_prevent),
            Self::Shield { .. } if !can_prevent => Ok((amount, 0)),
            Self::Shield { remaining, .. } => {
                let prevented = remaining.unwrap_or(amount).clamp(0, amount.max(0));
                Ok((amount - prevented, prevented))
            }
        }
    }

    /// What preventing `prevented` uses up: that much of a finite shield, or
    /// a `next time` shield as a whole.
    fn uses_up(&self, prevented: i32) -> i32 {
        match self {
            Self::Shield {
                remaining: Some(_), ..
            } => prevented,
            Self::Shield { shield, .. } if shield["nextTimeOnly"].as_bool() == Some(true) => {
                prevented.min(1)
            }
            _ => 0,
        }
    }
}

/// One way a damage event can end: the amount dealt, and what it uses up of
/// each shield.
type DamageResult = (i32, Vec<i32>);

/// The results the effects left can come to, in every order.
struct DamageReach {
    seen: BTreeSet<(Vec<bool>, DamageResult)>,
    results: BTreeSet<DamageResult>,
}

impl ActiveProgram {
    fn is_prevention(&self) -> bool {
        matches!(self.program.replacement, DamageModification::Prevent { .. })
    }

    fn rider(&self) -> Option<&PreventionRider> {
        match &self.program.replacement {
            DamageModification::Prevent { rider, .. } => rider.as_ref(),
            DamageModification::ModifyAmount { .. } => None,
        }
    }

    /// Whether the program applies to damage that can't be prevented: only
    /// for an additional effect that does not ask for prevented damage
    /// (CR 615.12).
    fn applies_unprevented(&self) -> bool {
        !self.is_prevention() || self.rider().is_some_and(|rider| !rider.requires_prevention)
    }

    /// The amount after this program, and the prevented part for a prevention.
    fn apply(&self, amount: i32, can_prevent: bool) -> Result<(i32, i32), EngineError> {
        Ok(match &self.program.replacement {
            DamageModification::ModifyAmount { quantity } => (quantity.evaluate(amount)?.max(0), 0),
            DamageModification::Prevent { .. } if !can_prevent => (amount, 0),
            DamageModification::Prevent {
                amount: prevented, ..
            } => {
                let prevented = prevented.evaluate(amount)?.clamp(0, amount.max(0));
                (amount - prevented, prevented)
            }
        })
    }
}

impl GameEngine {
    fn damage_player_relation_matches(
        &self,
        reference: &Value,
        source: &CardInstance,
        player_id: &str,
    ) -> bool {
        match value_kind(reference) {
            Some("eachPlayer") => true,
            Some("controllerOf") => source.controller == player_id,
            Some("opponentsOf" | "playersExcept") => {
                !self.damage_player_relation_matches(&reference["player"], source, player_id)
            }
            _ => false,
        }
    }

    fn replacement_damage_source_matches(
        &self,
        selector: &Value,
        modifier_source: &CardInstance,
        event: &DamageEventView<'_>,
    ) -> bool {
        match value_kind(selector) {
            Some("self") => event.source_id == modifier_source.instance_id,
            Some("attachedPermanent") => {
                modifier_source.attached_to.as_deref() == Some(event.source_id)
            }
            Some("objects") => {
                if selector["excludeSource"].as_bool().unwrap_or(false)
                    && event.source_id == modifier_source.instance_id
                {
                    return false;
                }
                if selector["domain"].as_str() == Some("spell") && !event.source_is_spell {
                    return false;
                }
                if let Some(relation) = selector.get("controller")
                    && !event.source_controller.is_some_and(|controller| {
                        self.damage_player_relation_matches(relation, modifier_source, controller)
                    })
                {
                    return false;
                }
                selector.get("where").is_none_or(|filter| {
                    event.source_card.is_some_and(|card| {
                        if !event.source_is_spell
                            && self.permanent_position(&card.instance_id).is_some()
                        {
                            self.permanent_matches_effective_filter(card, filter)
                        } else {
                            matches_card_filter(&card.definition, filter)
                        }
                    })
                })
            }
            _ => false,
        }
    }

    fn damage_recipient_matches(
        &self,
        selector: &Value,
        modifier_source: &CardInstance,
        target: &TargetRef,
    ) -> bool {
        match (value_kind(selector), target) {
            (Some("player"), TargetRef::Player { player_id }) => {
                self.damage_player_relation_matches(&selector["player"], modifier_source, player_id)
            }
            (Some("self"), TargetRef::Permanent { instance_id }) => {
                *instance_id == modifier_source.instance_id
            }
            (Some("attachedPermanent"), TargetRef::Permanent { instance_id }) => {
                modifier_source.attached_to.as_deref() == Some(instance_id.as_str())
            }
            (Some("permanents"), TargetRef::Permanent { instance_id }) => {
                let Some((player_index, card_index)) = self.permanent_position(instance_id) else {
                    return false;
                };
                let permanent = &self.state.players[player_index].battlefield[card_index];
                !(selector["excludeSource"].as_bool().unwrap_or(false)
                    && permanent.instance_id == modifier_source.instance_id)
                    && selector.get("controller").is_none_or(|relation| {
                        self.damage_player_relation_matches(
                            relation,
                            modifier_source,
                            &permanent.controller,
                        )
                    })
                    && selector.get("where").is_none_or(|filter| {
                        self.permanent_matches_effective_filter(permanent, filter)
                    })
            }
            _ => false,
        }
    }

    fn damage_program_applies(
        &self,
        active: &ActiveProgram,
        event: &DamageEventView<'_>,
        amount: i32,
        can_prevent: bool,
    ) -> bool {
        let pattern = &active.program.event;
        amount > 0
            && (can_prevent || active.applies_unprevented())
            && match pattern.damage {
                DamageKind::Any => true,
                DamageKind::Combat => event.combat,
                DamageKind::Noncombat => !event.combat,
            }
            && pattern.minimum.is_none_or(|minimum| amount >= minimum)
            && pattern.maximum.is_none_or(|maximum| amount <= maximum)
            && pattern.source.as_ref().is_none_or(|selector| {
                self.replacement_damage_source_matches(selector, &active.source, event)
            })
            && match &pattern.recipients {
                None => matches!(
                    event.target,
                    TargetRef::Player { .. } | TargetRef::Permanent { .. }
                ),
                Some(recipients) => recipients.iter().any(|selector| {
                    self.damage_recipient_matches(selector, &active.source, event.target)
                }),
            }
    }

    fn damage_effect_applies(
        &self,
        active: &ActiveEffect,
        event: &DamageEventView<'_>,
        amount: i32,
        can_prevent: bool,
    ) -> bool {
        match active {
            ActiveEffect::Program(program) => {
                self.damage_program_applies(program, event, amount, can_prevent)
            }
            // Its restrictions were read when it was collected: none of them
            // depends on the amount.
            ActiveEffect::Shield { remaining, .. } => {
                can_prevent && amount > 0 && remaining.is_none_or(|remaining| remaining > 0)
            }
        }
    }

    fn active_damage_programs(&self) -> Vec<ActiveProgram> {
        self.battlefield_static_modifiers()
            .into_iter()
            .enumerate()
            .filter_map(|(ordinal, (source, modifier))| {
                if value_kind(&modifier) != Some("replaceDamage") {
                    return None;
                }
                let program = parse_static_program(&modifier, Some(&source))?;
                Some(ActiveProgram {
                    id: format!("{}:damage:{ordinal}", source.instance_id),
                    source,
                    program,
                })
            })
            .chain(self.created_damage_programs())
            .collect()
    }

    /// Installs an effect-created damage replacement for the controller of
    /// the resolving object, through this turn (CR 611.2a).
    pub(super) fn install_created_damage_replacement(
        &mut self,
        effect: &Value,
        stack_object: &super::StackObject,
    ) {
        self.state.rule_modifiers.push(serde_json::json!({
            "kind": "createdDamageReplacement",
            "program": effect["program"].clone(),
            "sourceCardInstanceId": stack_object.card.instance_id.clone(),
            "controllerId": stack_object.controller.clone(),
            "expiresAfterTurn": self.state.turn_number,
        }));
    }

    /// The effect-created damage replacements in force. Their relations
    /// (`a source you control`, `an opponent`) read the creating effect's
    /// controller, whatever became of its source since (CR 611.2c): the
    /// source's current or last card carries that perspective.
    fn created_damage_programs(&self) -> Vec<ActiveProgram> {
        self.state
            .rule_modifiers
            .iter()
            .enumerate()
            .filter(|(_, modifier)| {
                value_kind(modifier) == Some("createdDamageReplacement")
                    && modifier["expiresAfterTurn"].as_u64()
                        == Some(u64::from(self.state.turn_number))
            })
            .filter_map(|(ordinal, modifier)| {
                let program = parse_program(&modifier["program"])?;
                let source_id = modifier["sourceCardInstanceId"].as_str()?;
                let mut source = self
                    .permanent_position(source_id)
                    .map(|(player, index)| &self.state.players[player].battlefield[index])
                    .or_else(|| self.card_outside_battlefield(source_id))?
                    .clone();
                source.controller = modifier["controllerId"].as_str()?.to_string();
                Some(ActiveProgram {
                    id: format!("{source_id}:createdDamage:{ordinal}"),
                    source,
                    program,
                })
            })
            .collect()
    }

    /// Every result reachable by applying the applicable effects in some
    /// order, re-checking applicability after each step. Returns whether all
    /// of them were read.
    #[allow(clippy::too_many_arguments)]
    fn visit_damage_results(
        &self,
        effects: &[ActiveEffect],
        used: &mut Vec<bool>,
        event: &DamageEventView<'_>,
        reached: DamageResult,
        can_prevent: bool,
        reach: &mut DamageReach,
    ) -> Result<bool, EngineError> {
        if !reach.seen.insert((used.clone(), reached.clone())) {
            return Ok(true);
        }
        if reach.seen.len() > MOST_POSITIONS_READ {
            return Ok(false);
        }
        let (amount, prevented_by) = &reached;
        let mut any = false;
        for index in 0..effects.len() {
            if used[index]
                || !self.damage_effect_applies(&effects[index], event, *amount, can_prevent)
            {
                continue;
            }
            any = true;
            let (next, prevented) = effects[index].apply(*amount, can_prevent)?;
            let mut prevented_by = prevented_by.clone();
            prevented_by[index] = effects[index].uses_up(prevented);
            used[index] = true;
            let read = self.visit_damage_results(
                effects,
                used,
                event,
                (next, prevented_by),
                can_prevent,
                reach,
            )?;
            used[index] = false;
            if !read {
                return Ok(false);
            }
        }
        if !any {
            reach.results.insert(reached);
        }
        Ok(true)
    }

    /// The results from `amount` once the `used` effects have applied;
    /// `None` when they are too many to read.
    fn reachable_damage_results(
        &self,
        effects: &[ActiveEffect],
        used: &mut Vec<bool>,
        event: &DamageEventView<'_>,
        reached: DamageResult,
        can_prevent: bool,
    ) -> Result<Option<BTreeSet<DamageResult>>, EngineError> {
        let mut reach = DamageReach {
            seen: BTreeSet::new(),
            results: BTreeSet::new(),
        };
        let read =
            self.visit_damage_results(effects, used, event, reached, can_prevent, &mut reach)?;
        Ok(read.then_some(reach.results))
    }

    /// Apply the static damage replacements and preventions, and the
    /// prevention `shields` that apply to it, to one event.
    pub(super) fn apply_damage_replacements(
        &self,
        event: &DamageEventView<'_>,
        amount: i32,
        can_prevent: bool,
        shields: Vec<Value>,
        provider: &mut OptionalQuantityProvider<'_>,
    ) -> Result<DamageReplacementOutcome, EngineError> {
        let mut outcome = DamageReplacementOutcome {
            amount,
            preventions: Vec::new(),
            modified: false,
            programs_applied: false,
            applied: Vec::new(),
        };
        let effects = self
            .active_damage_programs()
            .into_iter()
            .map(|program| ActiveEffect::Program(Box::new(program)))
            .chain(shields.into_iter().map(ActiveEffect::shield))
            .collect::<Vec<_>>();
        if effects.is_empty() || amount <= 0 {
            return Ok(outcome);
        }
        let mut used = vec![false; effects.len()];
        loop {
            let applicable = (0..effects.len())
                .filter(|index| {
                    !used[*index]
                        && self.damage_effect_applies(
                            &effects[*index],
                            event,
                            outcome.amount,
                            can_prevent,
                        )
                })
                .collect::<Vec<_>>();
            let Some(&first) = applicable.first() else {
                break;
            };
            // Shields alone are used up in the order they were created: the
            // damage is the same.
            let in_order = applicable.len() == 1
                || applicable.iter().all(|index| effects[*index].is_shield())
                || (applicable.iter().all(|index| !effects[*index].has_rider())
                    && self
                        .reachable_damage_results(
                            &effects,
                            &mut used.clone(),
                            event,
                            (outcome.amount, vec![0; effects.len()]),
                            can_prevent,
                        )?
                        .is_some_and(|results| results.len() == 1));
            let index = if in_order {
                first
            } else {
                self.choose_damage_replacement(
                    &effects,
                    &used,
                    &applicable,
                    event,
                    &outcome,
                    can_prevent,
                    provider,
                )?
            };
            let effect = &effects[index];
            let (next, prevented) = effect.apply(outcome.amount, can_prevent)?;
            let prevention = |rider, shield| AppliedDamagePrevention {
                program_id: effect.id().to_string(),
                replaced: outcome.amount,
                amount: prevented,
                rider,
                shield,
            };
            match effect {
                ActiveEffect::Program(program) if !program.is_prevention() => {
                    outcome.modified |= next != outcome.amount;
                    outcome.programs_applied = true;
                }
                ActiveEffect::Program(program) => {
                    let rider = program
                        .rider()
                        .map(|rider| (rider.clone(), program.source.clone()));
                    let prevention = prevention(rider, None);
                    outcome.preventions.push(prevention);
                    outcome.programs_applied = true;
                }
                ActiveEffect::Shield { shield, .. } => {
                    let prevention = prevention(None, Some(shield.clone()));
                    outcome.preventions.push(prevention);
                }
            }
            outcome.amount = next;
            used[index] = true;
            outcome.applied.push(effect.id().to_string());
        }
        Ok(outcome)
    }

    /// CR 616.1: the affected player, or the affected permanent's controller,
    /// chooses which applicable replacement or prevention to apply next.
    #[allow(clippy::too_many_arguments)]
    fn choose_damage_replacement(
        &self,
        effects: &[ActiveEffect],
        used: &[bool],
        applicable: &[usize],
        event: &DamageEventView<'_>,
        outcome: &DamageReplacementOutcome,
        can_prevent: bool,
        provider: &mut OptionalQuantityProvider<'_>,
    ) -> Result<usize, EngineError> {
        if provider.0.is_none() {
            return Err(EngineError::new(
                "damage replacements whose order changes the result require the affected player's choice",
            ));
        }
        let (player, recipient, recipient_id) = match event.target {
            TargetRef::Player { player_id } => (player_id.clone(), "playerId", player_id),
            TargetRef::Permanent { instance_id } => self
                .permanent_position(instance_id)
                .map(|(player_index, card_index)| {
                    let permanent = &self.state.players[player_index].battlefield[card_index];
                    (permanent.controller.clone(), "permanentId", instance_id)
                })
                .ok_or_else(|| EngineError::new("damaged permanent has no controller"))?,
            _ => {
                return Err(EngineError::new(
                    "damage replacement recipient is not damageable",
                ));
            }
        };
        let sources = applicable
            .iter()
            .map(|index| effects[*index].source())
            .collect::<Vec<_>>();
        let mut options = Vec::with_capacity(applicable.len());
        for (index, (source_id, source_name)) in applicable.iter().zip(&sources) {
            let (next, prevented) = effects[*index].apply(outcome.amount, can_prevent)?;
            let mut then = used.to_vec();
            then[*index] = true;
            let mut prevented_by = vec![0; effects.len()];
            prevented_by[*index] = effects[*index].uses_up(prevented);
            let results = self.reachable_damage_results(
                effects,
                &mut then,
                event,
                (next, prevented_by),
                can_prevent,
            )?;
            options.push(ReplacementChoiceOption {
                id: effects[*index].id(),
                source_id,
                source_name,
                outcomes: results.map(|results| {
                    let results = results
                        .iter()
                        .map(|(amount, prevented_by)| {
                            let used = prevented_by.iter().map(|by| i64::from(*by));
                            json!({ "amount": amount, "shieldUsed": used.sum::<i64>() })
                        })
                        .collect::<Vec<_>>();
                    json!({ "event": "damage", recipient: recipient_id, "results": results })
                }),
            });
        }
        let chosen = self.choose_replacement(
            &player,
            "damage-replacement",
            "damageReplacementId",
            outcome.applied.len(),
            &options,
            provider,
        )?;
        applicable
            .iter()
            .copied()
            .find(|index| effects[*index].id() == chosen)
            .ok_or_else(|| EngineError::new("damage replacement choice has no matching program"))
    }
}

impl GameEngine {
    /// A prevention shield whose source the controller chooses on
    /// resolution (`a white source of your choice`, CR 609.7a): the choice
    /// is among the permanents and spells with those characteristics. The
    /// result is the shield with the chosen object's id, or `None` when the
    /// effect names no such choice. With no candidate, the shield protects
    /// from nothing and is not created (`noSource`).
    pub(super) fn choose_prevention_source(
        &mut self,
        effect: &Value,
        stack_object: &super::StackObject,
        decisions: &mut std::collections::BTreeMap<String, Value>,
        provider: &mut dyn super::DecisionProvider,
    ) -> Result<Option<Value>, EngineError> {
        let Some(choice) = effect.get("sourceChoice") else {
            return Ok(None);
        };
        let filter = &choice["where"];
        let mut candidates = self
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|permanent| {
                filter.is_null() || self.permanent_matches_effective_filter(permanent, filter)
            })
            .map(|permanent| permanent.instance_id.clone())
            .collect::<Vec<_>>();
        candidates.extend(
            self.state
                .stack
                .iter()
                .filter(|object| object.ability_kind.is_none())
                .filter(|object| {
                    filter.is_null() || matches_card_filter(&object.card.definition, filter)
                })
                .map(|object| object.card.instance_id.clone()),
        );
        let mut chosen = effect.clone();
        if let Some(object) = chosen.as_object_mut() {
            object.remove("sourceChoice");
        }
        if candidates.is_empty() {
            chosen["noSource"] = Value::Bool(true);
            return Ok(Some(chosen));
        }
        let decision_id = "preventionSourceChoice";
        self.make_resolution_decision(
            decision_id,
            &stack_object.controller.clone(),
            stack_object,
            super::DecisionChoice::CardSelection {
                decision_id: decision_id.to_string(),
                candidate_card_instance_ids: candidates.clone(),
                minimum: 1,
                maximum: 1,
                prompt: "Choose a source".to_string(),
                set_constraints: Vec::new(),
            },
            candidates.iter().map(|id| vec![id.clone()]).collect(),
            decisions,
            provider,
        )?;
        let source = decisions
            .get(decision_id)
            .and_then(Value::as_array)
            .and_then(|chosen| chosen.first())
            .and_then(Value::as_str)
            .filter(|id| candidates.iter().any(|candidate| candidate == id))
            .ok_or_else(|| EngineError::new("the prevention source choice names no candidate"))?
            .to_string();
        chosen["chosenSourceId"] = Value::String(source);
        Ok(Some(chosen))
    }
}
