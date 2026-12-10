//! Mechanical domain adapter. Existing mutation/validation bodies are preserved.
//! `None`/`Ok(false)` means not handled; `Some(false)` means recognized but invalid.
//! A handled early no-op still returns `Ok(true)`. The root owns transactions.
use super::super::*;

pub(super) fn supports_effect(effect: &Value) -> Option<bool> {
    Some(supports_known_effect(effect))
}

fn supports_known_effect(effect: &Value) -> bool {
    // CR 707.10: a variable number of copies (`for each ...`, `X times`)
    // is one copy instruction repeated by the count read as it resolves.
    if effect.get("times").is_some_and(|times| {
        !numeric_expression_supported(times)
            || !matches!(
                value_kind(effect),
                Some("copyStackItem" | "copyResolvingStackObject")
            )
    }) {
        return false;
    }
    match value_kind(effect) {
        Some("copyResolvingSpellIfCastFromZone") => {
            effect["zone"].is_string()
                && effect["optional"].is_boolean()
                && effect["chooseNewTargets"].is_boolean()
        }
        Some("copyStackItem") => {
            target_reference_supported(&effect["object"])
                // CR 707.10c: one copy for each other object the original's
                // one target could be, each targeting a different one; its
                // targets are fixed, so no new-targets choice follows.
                && effect.get("forEachOtherTarget").is_none_or(|objects| {
                    effect.get("times").is_none()
                        && effect["mayChooseNewTargets"].as_bool() != Some(true)
                        && objects["anyOf"].as_array().is_some_and(|alternatives| {
                            !alternatives.is_empty()
                                && alternatives
                                    .iter()
                                    .all(super::super::cast_events::cast_target_alternative_supported)
                        })
                })
                && player_reference_supported(&effect["controller"])
                && effect
                    .get("mayChooseNewTargets")
                    .is_none_or(Value::is_boolean)
                && effect.get("removeLegendary").is_none_or(Value::is_boolean)
                // CR 707.10: the copy's copiable-value exceptions, the same
                // modification list a token copy applies (CR 707.9b).
                && effect.get("except").is_none_or(|exceptions| {
                    exceptions.as_array().is_some_and(|exceptions| {
                        exceptions
                            .iter()
                            .all(super::super::validation::copy_exception_supported)
                    })
                })
                && effect.get("grantKeywords").is_none_or(|keywords| {
                    keywords.as_array().is_some_and(|keywords| {
                        keywords.iter().all(|keyword| {
                            keyword.as_str().is_some_and(|keyword| {
                                keyword_kind_supported(&json!({ "kind": keyword }))
                            })
                        })
                    })
                })
        }
        Some("copyResolvingStackObject") => {
            player_reference_supported(&effect["controller"])
                && effect
                    .get("mayChooseNewTargets")
                    .is_none_or(Value::is_boolean)
        }
        _ => false,
    }
}

impl GameEngine {
    /// CR 707.10: a copy of a spell or ability copies the copiable values
    /// of the original, then applies the effect's exceptions to them.
    fn apply_stack_copy_exceptions(
        &mut self,
        copy_id: &str,
        exceptions: &[Value],
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let Some(mut definition) = self
            .state
            .stack
            .iter()
            .find(|object| object.id == copy_id)
            .map(|copy| copy.card.definition.clone())
        else {
            return Ok(());
        };
        for exception in exceptions {
            self.apply_copy_exception(
                &mut definition,
                exception,
                stack_object,
                bindings,
                decisions,
            )?;
        }
        if let Some(copy) = self
            .state
            .stack
            .iter_mut()
            .find(|object| object.id == copy_id)
        {
            copy.card.definition = definition;
        }
        Ok(())
    }

    /// The modifications a copy instruction applies to the copy it created
    /// (CR 707.10): granted keywords, its controller, a lost supertype, the
    /// copiable-value exceptions and the new-targets permission.
    fn finish_stack_item_copy(
        &mut self,
        copy_id: &str,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let granted_keywords = effect["grantKeywords"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect::<Vec<_>>();
        let grant_keywords = !granted_keywords.is_empty()
            && (effect["grantKeywordsIfPermanentSpell"].as_bool() != Some(true)
                || self
                    .state
                    .stack
                    .iter()
                    .find(|object| object.id == copy_id)
                    .is_some_and(|copy| is_permanent(&copy.card.definition)));
        if grant_keywords
            && let Some(copy) = self
                .state
                .stack
                .iter_mut()
                .find(|object| object.id == copy_id)
        {
            for keyword in &granted_keywords {
                copy.card.definition.printed_rules_mut().push(json!({
                    "kind": "keywordAbility",
                    "source": { "kind": "self" },
                    "ability": { "kind": keyword },
                }));
            }
        }
        if let Some(controller_id) =
            self.resolve_player(&effect["controller"], stack_object, bindings)
            && let Some(copy) = self
                .state
                .stack
                .iter_mut()
                .find(|object| object.id == copy_id)
        {
            copy.controller = controller_id.clone();
            copy.card.controller = controller_id;
        }
        if effect["removeLegendary"].as_bool() == Some(true)
            && let Some(copy) = self
                .state
                .stack
                .iter_mut()
                .find(|object| object.id == copy_id)
        {
            copy.card.definition.type_line = copy
                .card
                .definition
                .type_line
                .strip_prefix("Legendary ")
                .unwrap_or(&copy.card.definition.type_line)
                .to_string();
        }
        if let Some(exceptions) = effect["except"].as_array() {
            self.apply_stack_copy_exceptions(
                copy_id,
                exceptions,
                stack_object,
                bindings,
                decisions,
            )?;
        }
        if effect["mayChooseNewTargets"].as_bool() == Some(true) {
            let chooser = self
                .resolve_player(&effect["controller"], stack_object, bindings)
                .unwrap_or_else(|| stack_object.controller.clone());
            self.choose_new_targets_for_copy(copy_id, &chooser, provider)?;
        }
        Ok(())
    }

    /// CR 707.10c (`copy that spell for each other creature it could
    /// target. Each copy targets a different one of those creatures.`): one
    /// copy for each other object the original's one target object could be
    /// changed to (a legal target of every target word naming it, leaving
    /// the original's other targets legal) that is one of the effect's
    /// `forEachOtherTarget` alternatives. Each copy's targets naming that
    /// object name a different one of those objects instead. An original
    /// without a target is not copied; one with several target objects has
    /// no single target to change, so no copy is created. The candidates are
    /// read for the copy's controller.
    fn copy_stack_item_for_each_other_target(
        &mut self,
        original_stack_id: &str,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let Some(original) = self
            .state
            .stack
            .iter()
            .find(|object| object.id == original_stack_id)
            .cloned()
        else {
            return Ok(());
        };
        let mut distinct = Vec::<TargetRef>::new();
        for target in original.targets.values() {
            if !distinct.contains(target) {
                distinct.push(target.clone());
            }
        }
        // CR 707.10c names the original's one target object. An original
        // without one, or with several distinct target objects, has no single
        // target to change: the instruction creates no copy rather than
        // approximating one copy per object or failing the resolution.
        let [current] = distinct.as_slice() else {
            return Ok(());
        };
        let current = current.clone();
        let slot_ids = original
            .targets
            .iter()
            .filter(|(_, target)| **target == current)
            .map(|(slot_id, _)| slot_id.clone())
            .collect::<Vec<_>>();
        // The objects the copy could target are read from the copy's point
        // of view (CR 707.10c): its controller is the player the instruction
        // names, whose relations (`target creature you control`) differ from
        // the original's when another player copies it.
        let mut perspective = original.clone();
        if let Some(copy_controller) =
            self.resolve_player(&effect["controller"], stack_object, bindings)
        {
            perspective.controller = copy_controller.clone();
            perspective.card.controller = copy_controller;
        }
        let mut legal: Option<Vec<TargetRef>> = None;
        for slot_id in &slot_ids {
            let candidates = self.stack_target_candidates(&perspective, slot_id);
            legal = Some(match legal {
                None => candidates,
                Some(previous) => previous
                    .into_iter()
                    .filter(|candidate| candidates.contains(candidate))
                    .collect(),
            });
        }
        let alternatives = effect["forEachOtherTarget"]["anyOf"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        // The alternatives' player relations read the instruction's
        // controller: the performer of `that player copies that spell for
        // each other creature they control` (CR 608.2c, 707.10c), not the
        // source's controller.
        let mut observer = stack_object.card.clone();
        observer.controller = stack_object.controller.clone();
        let others = legal
            .unwrap_or_default()
            .into_iter()
            .filter(|candidate| {
                *candidate != current
                    && self.cast_target_matches(&alternatives, candidate, &observer)
            })
            .collect::<Vec<_>>();
        for other in others {
            let Some(copy_id) =
                self.copy_stack_item_from_effect(original_stack_id, effect, stack_object)
            else {
                return Ok(());
            };
            self.check_quantity_failure()?;
            self.retarget_stack_copy(&copy_id, &slot_ids, &other)?;
            self.finish_stack_item_copy(
                &copy_id,
                effect,
                stack_object,
                bindings,
                decisions,
                provider,
            )?;
            if self.state.outcome.is_some() {
                break;
            }
        }
        Ok(())
    }

    /// Changes every target word `slot_ids` of the copy `copy_id` to
    /// `target` (CR 707.10c), recording the new target's incarnation, and
    /// publishes the targeting of the newly targeted object (CR 115.1).
    fn retarget_stack_copy(
        &mut self,
        copy_id: &str,
        slot_ids: &[String],
        target: &TargetRef,
    ) -> Result<(), EngineError> {
        let Some(copy) = self
            .state
            .stack
            .iter()
            .find(|object| object.id == copy_id)
            .cloned()
        else {
            return Ok(());
        };
        let mut copy_decisions = copy.decisions.clone();
        let mut targets = copy.targets.clone();
        for slot_id in slot_ids {
            self.capture_target_incarnation(&mut copy_decisions, slot_id, target)?;
            targets.insert(slot_id.clone(), target.clone());
        }
        let newly_targeted =
            super::super::targeting_triggers::newly_targeted_identities(&copy.targets, &targets);
        if let Some(object) = self
            .state
            .stack
            .iter_mut()
            .find(|object| object.id == copy_id)
        {
            object.decisions = copy_decisions;
            object.targets = targets;
        }
        if !newly_targeted.is_empty() {
            self.enqueue_targeting_triggers(copy_id, &newly_targeted)?;
        }
        Ok(())
    }

    pub(super) fn execute_stack_copying_domain(
        &mut self,
        effect: &Value,
        _next_effect: Option<&Value>,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<bool, EngineError> {
        self.execute_stack_copying_domain_known(effect, stack_object, bindings, decisions, provider)
            .map(|()| true)
    }

    fn execute_stack_copying_domain_known(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        self.check_quantity_failure()?;
        if let Some(times) = effect.get("times") {
            let count = self
                .runtime_numeric_expression(times, stack_object, bindings, decisions)
                .unwrap_or(0)
                .max(0);
            let mut once = effect.clone();
            if let Some(fields) = once.as_object_mut() {
                fields.remove("times");
            }
            for _ in 0..count {
                self.execute_stack_copying_domain_known(
                    &once,
                    stack_object,
                    bindings,
                    decisions,
                    provider,
                )?;
                if self.state.outcome.is_some() {
                    break;
                }
            }
            return Ok(());
        }
        match value_kind(effect) {
            Some("copyResolvingSpellIfCastFromZone") => {
                if is_spell_copy(&stack_object.card)
                    || stack_object.decisions["castSourceZone"].as_str() != effect["zone"].as_str()
                    // CR 707.10: `This spell can't be copied.`
                    || super::super::stack::stack_object_cant_be_copied(stack_object)
                {
                    return Ok(());
                }
                if effect["optional"].as_bool().unwrap_or(false)
                    && !self.confirm_resolution_action(
                        stack_object,
                        provider,
                        &stack_object.controller,
                        "Copy this spell",
                    )?
                {
                    return Ok(());
                }
                self.copy_sequence += 1;
                self.stack_sequence += 1;
                let copy_stack_id = format!("stack:{}", self.stack_sequence);
                let mut card = stack_object.card.clone();
                card.instance_id =
                    format!("copy:spell:{}:{}", card.instance_id, self.copy_sequence);
                super::super::cast_events::mark_spell_copy(&mut card.flags);
                self.state.stack.push(StackObject {
                    id: copy_stack_id.clone(),
                    controller: stack_object.controller.clone(),
                    card,
                    cant_be_countered: counter_protection::copiable_stack_counter_protection(
                        stack_object,
                    ),
                    exile_on_leave_stack: false,
                    ability_kind: None,
                    ability_rule: None,
                    decisions: stack_object.decisions.clone(),
                    targets: stack_object.targets.clone(),
                });
                self.record_event(
                    "stackObjectCopied",
                    Some(stack_object.controller.clone()),
                    Some(stack_object.card.instance_id.clone()),
                    json!({
                        "cardName": stack_object.card.definition.name,
                        "objectKind": "stackCopy",
                        "resolvingSpell": true,
                        "stackId": copy_stack_id,
                    }),
                );
                if effect["chooseNewTargets"].as_bool().unwrap_or(false) {
                    self.choose_new_targets_for_copy(
                        &copy_stack_id,
                        &stack_object.controller,
                        provider,
                    )?;
                }
            }
            Some("copyStackItem") => {
                if let Some(TargetRef::StackObject { stack_id }) =
                    self.resolve_target(&effect["object"], stack_object, bindings)
                {
                    if effect.get("forEachOtherTarget").is_some() {
                        self.copy_stack_item_for_each_other_target(
                            &stack_id,
                            effect,
                            stack_object,
                            bindings,
                            decisions,
                            provider,
                        )?;
                    } else if let Some(copy_id) =
                        self.copy_stack_item_from_effect(&stack_id, effect, stack_object)
                    {
                        self.check_quantity_failure()?;
                        self.finish_stack_item_copy(
                            &copy_id,
                            effect,
                            stack_object,
                            bindings,
                            decisions,
                            provider,
                        )?;
                    }
                }
            }
            Some("copyResolvingStackObject") => {
                // CR 707.10: `This spell can't be copied.`
                if super::super::stack::stack_object_cant_be_copied(stack_object) {
                    return Ok(());
                }
                let copy_id = self.copy_stack_object_value(stack_object, &stack_object.id);
                self.check_quantity_failure()?;
                if let Some(controller_id) =
                    self.resolve_player(&effect["controller"], stack_object, bindings)
                {
                    if let Some(copy) = self
                        .state
                        .stack
                        .iter_mut()
                        .find(|object| object.id == copy_id)
                    {
                        copy.controller = controller_id.clone();
                        copy.card.controller = controller_id.clone();
                    }
                    if effect["mayChooseNewTargets"].as_bool() == Some(true) {
                        self.choose_new_targets_for_copy(&copy_id, &controller_id, provider)?;
                    }
                }
            }
            _ => {
                return Err(EngineError::new(format!(
                    "unsupported effect reached execution: {}",
                    value_kind(effect).unwrap_or("missingKind")
                )));
            }
        }
        Ok(())
    }
}
