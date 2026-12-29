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
//!
//! `exileStackObjects` (`Exile target spell`, `Exile any number of target
//! spells`, CR 406.2, 608.2b): each declared spell still on the stack leaves
//! it for its owner's exile through the shared stack departure; a copy
//! ceases to exist (CR 707.10a). `bind` names the exiled cards for a later
//! reader. `counterStackObjects` (`Counter up to two target spells`, CR
//! 701.6a): each declared stack object still on the stack is countered. A
//! declared member that left the stack is unaffected; the others still are.
//!
//! `addTriggeringSpellEntryCounters` (`Whenever you cast a creature spell,
//! that creature enters with an additional +1/+1 counter on it`, CR 614.1c,
//! 400.7): the triggering spell, while it is still on the stack, records the
//! counters the permanent it becomes enters with; the entry replacement
//! reads that record (`replacements/entering`). A spell that left the stack
//! is a new object and receives nothing.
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
        Some("exileStackObjects") => {
            declared_stack_objects_supported(&effect["objects"])
                && effect.get("bind").is_none_or(Value::is_string)
        }
        Some("counterStackObjects") => declared_stack_objects_supported(&effect["objects"]),
        Some("addTriggeringSpellEntryCounters") => {
            effect["counter"]
                .as_str()
                .is_some_and(|counter| !counter.is_empty())
                && numeric_expression_supported(&effect["count"])
        }
        _ => false,
    })
}

/// One declared stack object (`chosenTarget`) or every member of one
/// declaration (`chosenTargets`).
fn declared_stack_objects_supported(objects: &Value) -> bool {
    matches!(value_kind(objects), Some("chosenTarget" | "chosenTargets"))
        && objects["id"].is_string()
}

/// The stack ids a declaration named, in declaration order: the decision's
/// own id and its indexed members (`id:N`), the convention every declared
/// collection reader shares.
fn declared_stack_ids(objects: &Value, source: &StackObject) -> Vec<String> {
    let Some(id) = objects["id"].as_str() else {
        return Vec::new();
    };
    let member_prefix = format!("{id}:");
    source
        .targets
        .iter()
        .filter(|(target_id, _)| {
            target_id.as_str() == id
                || (value_kind(objects) == Some("chosenTargets")
                    && target_id.starts_with(&member_prefix))
        })
        .filter_map(|(_, target)| match target {
            TargetRef::StackObject { stack_id } => Some(stack_id.clone()),
            _ => None,
        })
        .collect()
}

impl GameEngine {
    pub(super) fn execute_stack_object_rules_domain(
        &mut self,
        effect: &Value,
        _next_effect: Option<&Value>,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<bool, EngineError> {
        match value_kind(effect) {
            Some("addTriggeringSpellEntryCounters") => {
                return self.grant_triggering_spell_entry_counters(
                    effect,
                    stack_object,
                    bindings,
                    decisions,
                );
            }
            Some("exileStackObjects") => {
                return self.exile_declared_stack_objects(effect, stack_object, bindings);
            }
            Some("counterStackObjects") => {
                for stack_id in declared_stack_ids(&effect["objects"], stack_object) {
                    self.counter_stack_object_with(
                        &stack_id,
                        &stack_object.card.instance_id,
                        &stack_object.controller,
                        false,
                        Some(&mut *provider),
                    )?;
                }
                return Ok(true);
            }
            _ => {}
        }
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

    /// Exiles each declared spell still on the stack (CR 406.2): the shared
    /// stack departure moves the card to its owner's exile, or ends a copy.
    /// The exiled cards are bound when the effect names a binding.
    fn exile_declared_stack_objects(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
    ) -> Result<bool, EngineError> {
        let mut exiled = Vec::new();
        for stack_id in declared_stack_ids(&effect["objects"], stack_object) {
            let Some(index) = self
                .state
                .stack
                .iter()
                .position(|object| object.id == stack_id)
            else {
                continue;
            };
            let owner_index = self.player_index(&self.state.stack[index].card.owner)?;
            let exile_size = self.state.players[owner_index].exile.len();
            self.state.stack[index].exile_on_leave_stack = true;
            self.return_stack_object_to_hand(&stack_id)?;
            let exile = &self.state.players[owner_index].exile;
            if exile.len() > exile_size
                && let Some(card) = exile.last()
            {
                exiled.push(card.instance_id.clone());
            }
        }
        if let Some(binding) = effect["bind"].as_str() {
            bindings.insert(binding.to_string(), RuntimeBinding::Objects(exiled));
        }
        Ok(true)
    }

    /// Records on the triggering spell the counters the permanent it becomes
    /// enters with (CR 614.1c). The amount is read as the trigger resolves;
    /// the spell must still be the object the event recorded (CR 400.7).
    fn grant_triggering_spell_entry_counters(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<bool, EngineError> {
        let count = self
            .checked_runtime_numeric_expression(
                &effect["count"],
                stack_object,
                bindings,
                decisions,
                "addTriggeringSpellEntryCounters.count",
            )?
            .max(0);
        let counter = effect["counter"].as_str().unwrap_or_default();
        let Some(stack_id) = decisions
            .get("triggeringStackId")
            .or_else(|| stack_object.decisions.get("triggeringStackId"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
        else {
            return Ok(true);
        };
        if counter.is_empty() || count == 0 {
            return Ok(true);
        }
        let Some(spell) = self
            .state
            .stack
            .iter_mut()
            .find(|object| object.id == stack_id)
        else {
            return Ok(true);
        };
        // The record `replacements/entering` reads (`SPELL_ENTRY_COUNTERS`).
        let grants = spell
            .decisions
            .entry("spellEntryCounters".to_string())
            .or_insert_with(|| json!([]));
        if let Some(grants) = grants.as_array_mut() {
            grants.push(json!({ "counter": counter, "count": count }));
        }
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
