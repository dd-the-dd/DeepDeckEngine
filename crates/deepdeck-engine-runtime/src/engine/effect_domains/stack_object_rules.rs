//! Rules an effect sets on one object on the stack (CR 611.2a).
//!
//! `preventStackObjectCountering` (`Target spell can't be countered [this
//! turn]`, CR 701.6): the declared spell can't be countered. Without a
//! window (`whileOnStack`) the rule is the stack object's own protection
//! flag, which ends when that object leaves the stack (CR 400.7) and which a
//! copy of it doesn't receive (CR 707.10). `untilEndOfCurrentTurn` records a
//! rule modifier naming the stack object that ends with the turn; the
//! counter-protection check reads both. A target that is no longer on the
//! stack is a rules no-op.
//! `None`/`Ok(false)` means not handled; `Some(false)` means recognized but invalid.
use super::super::*;

/// The rule modifier recording a turn-bounded counter prohibition of one
/// stack object.
pub(in crate::engine) const STACK_OBJECT_COUNTER_PROHIBITION: &str =
    "stackObjectCounterProhibition";

pub(super) fn supports_effect(effect: &Value) -> Option<bool> {
    Some(match value_kind(effect) {
        Some("preventStackObjectCountering") => {
            target_reference_supported(&effect["object"])
                && matches!(
                    value_kind(&effect["duration"]),
                    Some("whileOnStack" | "untilEndOfCurrentTurn")
                )
        }
        _ => false,
    })
}

impl GameEngine {
    pub(super) fn execute_stack_object_rules_domain(
        &mut self,
        effect: &Value,
        _next_effect: Option<&Value>,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        _decisions: &mut BTreeMap<String, Value>,
        _provider: &mut dyn DecisionProvider,
    ) -> Result<bool, EngineError> {
        if value_kind(effect) != Some("preventStackObjectCountering") {
            return Err(EngineError::new(format!(
                "unsupported effect reached execution: {}",
                value_kind(effect).unwrap_or("missingKind")
            )));
        }
        let Some(TargetRef::StackObject { stack_id }) =
            self.resolve_target(&effect["object"], stack_object, bindings)
        else {
            return Ok(true);
        };
        let Some(index) = self
            .state
            .stack
            .iter()
            .position(|object| object.id == stack_id)
        else {
            return Ok(true);
        };
        let instance_id = self.state.stack[index].card.instance_id.clone();
        match value_kind(&effect["duration"]) {
            Some("whileOnStack") => self.state.stack[index].cant_be_countered = true,
            _ => self.state.rule_modifiers.push(json!({
                "kind": STACK_OBJECT_COUNTER_PROHIBITION,
                "stackId": stack_id.clone(),
                "expiresAfterTurn": self.state.turn_number,
            })),
        }
        self.record_event(
            "stackObjectCounterProhibited",
            Some(stack_object.controller.clone()),
            Some(instance_id),
            json!({ "stackId": stack_id, "duration": effect["duration"] }),
        );
        Ok(true)
    }

    /// Whether a turn-bounded counter prohibition names this stack object.
    pub(in crate::engine) fn stack_object_counter_prohibited(&self, object: &StackObject) -> bool {
        self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some(STACK_OBJECT_COUNTER_PROHIBITION)
                && modifier["stackId"].as_str() == Some(object.id.as_str())
                && modifier["expiresAfterTurn"].as_u64() == Some(u64::from(self.state.turn_number))
        })
    }
}
