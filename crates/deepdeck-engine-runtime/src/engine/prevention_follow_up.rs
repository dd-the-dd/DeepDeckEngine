//! The instructions a prevention effect adds to the damage it prevents (CR
//! 615.5): `prevent that damage and remove that many +1/+1 counters from it`.
//!
//! The `then` of a `replaceDamage` prevention is performed immediately after
//! the replaced event, never put on the stack. Damage dealt simultaneously
//! (one instruction, one combat damage step, CR 510.2) is one event: every
//! part of it is prevented in the state before the event, and the
//! instructions are performed once, over the sum of that damage. Damage that
//! can't be prevented is dealt, and the instructions still happen (CR
//! 615.12): `damageAmount` is the damage the effect applied to and
//! `damagePreventedAmount` the part it prevented.
use super::*;

/// Decision id of the damage the prevention applied to (`that many`).
const REPLACED_DAMAGE: &str = "damageAmount";
/// Decision id of the part it prevented (`damage prevented this way`).
const PREVENTED_DAMAGE: &str = "damagePreventedAmount";
/// Preventions whose instructions prevent each other's damage never end;
/// the engine stops them with an error instead.
const MAX_NESTED_FOLLOW_UPS: usize = 32;

/// One application of a prevention that adds instructions.
#[derive(Clone, Debug)]
pub(super) struct PreventionFollowUp {
    pub program_id: String,
    /// The object with the prevention, as it was when it applied.
    pub source: CardInstance,
    pub effects: Vec<Value>,
    pub recipient: TargetRef,
    pub replaced: i32,
    pub prevented: i32,
}

#[derive(Clone, Debug, Default)]
pub(super) struct PreventionFollowUpQueue {
    pending: Vec<PreventionFollowUp>,
    depth: usize,
}

/// Engine coverage of a prevention's `then`: absent, or a nonempty program of
/// executable instructions.
pub(super) fn prevention_follow_up_supported(effects: &[Value]) -> bool {
    effects.iter().all(effect_supported)
}

/// The provider of a damage path that has none: an instruction without a
/// choice is performed, any choice is refused explicitly.
struct NoChoices;

impl DecisionProvider for NoChoices {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Err(EngineError::new(format!(
            "the instructions of a prevention require the choice {} on a path without decisions",
            request.id
        )))
    }
}

impl PreventionFollowUpQueue {
    /// Adds one application; the parts of one simultaneous event prevented
    /// by the same effect for the same recipient are one application.
    pub(super) fn push(&mut self, follow_up: PreventionFollowUp) {
        if let Some(same) = self.pending.iter_mut().find(|pending| {
            pending.program_id == follow_up.program_id && pending.recipient == follow_up.recipient
        }) {
            same.replaced = same.replaced.saturating_add(follow_up.replaced);
            same.prevented = same.prevented.saturating_add(follow_up.prevented);
        } else {
            self.pending.push(follow_up);
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
}

impl GameEngine {
    /// Performs the instructions of the preventions applied to the damage
    /// event that just ended, in the order the preventions applied.
    pub(super) fn perform_prevention_follow_ups(
        &mut self,
        provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        if self.prevention_follow_ups.is_empty() {
            return Ok(());
        }
        if self.prevention_follow_ups.depth >= MAX_NESTED_FOLLOW_UPS {
            self.prevention_follow_ups.pending.clear();
            return Err(EngineError::new(
                "the instructions of damage preventions replace each other without end",
            ));
        }
        let mut no_choices = NoChoices;
        let provider: &mut dyn DecisionProvider = match provider {
            Some(provider) => provider,
            None => &mut no_choices,
        };
        self.prevention_follow_ups.depth += 1;
        let pending = std::mem::take(&mut self.prevention_follow_ups.pending);
        let mut result = Ok(());
        for follow_up in &pending {
            result = self.perform_prevention_follow_up(follow_up, &mut *provider);
            if result.is_err() {
                break;
            }
        }
        self.prevention_follow_ups.depth -= 1;
        result
    }

    fn perform_prevention_follow_up(
        &mut self,
        follow_up: &PreventionFollowUp,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let stack_object = StackObject {
            id: format!("prevention:{}", follow_up.program_id),
            controller: follow_up.source.controller.clone(),
            card: follow_up.source.clone(),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: Some("replacementEffect".to_string()),
            ability_rule: None,
            decisions: BTreeMap::from([
                (REPLACED_DAMAGE.to_string(), Value::from(follow_up.replaced)),
                (
                    PREVENTED_DAMAGE.to_string(),
                    Value::from(follow_up.prevented),
                ),
            ]),
            targets: BTreeMap::new(),
        };
        let mut bindings = BTreeMap::new();
        let mut decisions = stack_object.decisions.clone();
        self.execute_effects(
            &Value::Array(follow_up.effects.clone()),
            &stack_object,
            &mut bindings,
            &mut decisions,
            provider,
        )
    }
}
