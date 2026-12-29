//! `As SOURCE transforms into FACE, PROGRAM` (CR 701.27, 614.1c): a
//! `replacementEffect` whose event is `wouldTransform(self)` performs its
//! `replacement` program as the permanent turns to the face with the rule.
//!
//! The program is performed immediately after the face change and before the
//! `transforms into` triggers are published; nothing is put on the stack.
use super::*;

const WOULD_TRANSFORM: &str = "wouldTransform";

pub(super) fn as_transforms_rule_supported(rule: &Value) -> bool {
    value_kind(rule) == Some("replacementEffect")
        && value_kind(&rule["event"]) == Some(WOULD_TRANSFORM)
        && value_kind(&rule["event"]["object"]) == Some("self")
        && rule.get("condition").is_none()
        && rule.get("decisions").is_none()
        && rule["replacement"]
            .as_array()
            .is_some_and(|effects| !effects.is_empty() && effects.iter().all(effect_supported))
}

impl GameEngine {
    /// The programs `permanent`, just turned to its other face, performs as
    /// it transforms.
    fn as_transforms_programs(&self, permanent: &CardInstance) -> Vec<Value> {
        self.effective_rules(permanent)
            .iter()
            .filter(|rule| as_transforms_rule_supported(rule))
            .map(|rule| rule["replacement"].clone())
            .collect()
    }

    pub(super) fn perform_as_transforms(
        &mut self,
        permanent: &CardInstance,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        for (index, effects) in self
            .as_transforms_programs(permanent)
            .into_iter()
            .enumerate()
        {
            let stack_object = StackObject {
                id: format!("transform:{}:{index}", permanent.instance_id),
                controller: permanent.controller.clone(),
                card: permanent.clone(),
                cant_be_countered: false,
                exile_on_leave_stack: false,
                ability_kind: Some("replacementEffect".to_string()),
                ability_rule: None,
                decisions: BTreeMap::new(),
                targets: BTreeMap::new(),
            };
            let mut bindings = BTreeMap::new();
            let mut decisions = BTreeMap::new();
            self.execute_effects(
                &effects,
                &stack_object,
                &mut bindings,
                &mut decisions,
                provider,
            )?;
        }
        Ok(())
    }

    /// The same for a transformation with no decision provider (the day and
    /// night change): a program there would be skipped, so it is refused.
    pub(super) fn refuse_as_transforms_without_decisions(&mut self, permanent: &CardInstance) {
        if !self.as_transforms_programs(permanent).is_empty() {
            self.defer_quantity_failure(EngineError::new(
                "a program performed as a permanent transforms has no decisions during a day or night change",
            ));
        }
    }
}
