//! Copying, suspending and retargeting stack objects.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn copy_stack_object(
        &mut self,
        original_stack_id: &str,
    ) -> Option<String> {
        if self.check_quantity_failure().is_err() {
            return None;
        }
        let original = self
            .state
            .stack
            .iter()
            .find(|object| object.id == original_stack_id)
            .cloned()?;
        if super::stack_object_cant_be_copied(&original) {
            return None;
        }
        Some(self.copy_stack_object_value(&original, original_stack_id))
    }

    pub(in crate::engine) fn copy_stack_object_value(
        &mut self,
        original: &StackObject,
        original_stack_id: &str,
    ) -> String {
        let copy_cant_be_countered =
            counter_protection::copiable_stack_counter_protection(original);
        let original = original.clone();
        self.copy_sequence += 1;
        self.stack_sequence += 1;
        let stack_id = format!("stack:{}", self.stack_sequence);
        let mut card = original.card;
        card.instance_id = format!("copy:spell:{}:{}", card.instance_id, self.copy_sequence);
        cast_events::mark_spell_copy(&mut card.flags);
        let card_id = card.instance_id.clone();
        let copied_definition = card.definition.clone();
        // CR 707.10: the copy has the original's mana cost and choices.
        let copied_mana_value = mana_value_with_decisions(&copied_definition, &original.decisions);
        self.state.stack.push(StackObject {
            id: stack_id.clone(),
            controller: original.controller.clone(),
            card,
            cant_be_countered: copy_cant_be_countered,
            exile_on_leave_stack: false,
            ability_kind: original.ability_kind,
            ability_rule: original.ability_rule,
            decisions: original.decisions,
            targets: original.targets,
        });
        self.record_event(
            "stackObjectCopied",
            Some(original.controller.clone()),
            Some(card_id),
            json!({
                "cardName": copied_definition.name.clone(),
                "objectKind": "stackCopy",
                "originalStackId": original_stack_id,
                "stackId": stack_id,
            }),
        );
        let triggers = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.battlefield.iter())
            .flat_map(|source| {
                source
                    .definition
                    .printed_rules()
                    .iter()
                    .filter(|rule| {
                        triggered_rule_supported(rule)
                            && triggered_event_variants(&rule["event"])
                                .iter()
                                .any(|event| {
                                    value_kind(event) == Some("spellCopied")
                                        && self.event_player_reference_matches(
                                            &event["player"],
                                            source,
                                            &original.controller,
                                        )
                                        && matches_card_filter(&copied_definition, &event["where"])
                                })
                    })
                    .cloned()
                    .map(|rule| (source.clone(), rule))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        for (source, rule) in triggers {
            self.put_triggered_ability_on_stack_with_decisions(
                &source,
                rule,
                BTreeMap::from([
                    (
                        "triggeringStackId".to_string(),
                        Value::String(stack_id.clone()),
                    ),
                    (
                        "triggeringSpellManaValue".to_string(),
                        Value::from(copied_mana_value),
                    ),
                ]),
            );
            if self.check_quantity_failure().is_err() {
                return stack_id;
            }
        }
        stack_id
    }

    pub(in crate::engine) fn suspend_stack_object(
        &mut self,
        stack_id: &str,
        time_counters: i32,
    ) -> Result<(), EngineError> {
        let Some(index) = self
            .state
            .stack
            .iter()
            .position(|object| object.id == stack_id)
        else {
            return Ok(());
        };
        let movement_source = if is_spell_copy(&self.state.stack[index].card) {
            None
        } else {
            Some(self.prepare_stack_card_movement_source(index)?)
        };
        let stack_object = self.take_stack_object_with_lki(index);
        let controller = stack_object.controller;
        let mut card = stack_object.card;
        let card_id = card.instance_id.clone();
        if is_spell_copy(&card) {
            self.record_event(
                "spellCopyCeasedToExist",
                Some(controller),
                Some(card_id),
                json!({ "reason": "suspend", "stackId": stack_id, "zone": "stack" }),
            );
            return Ok(());
        }
        let owner_index = self.player_index(&card.owner)?;
        let movement_source = movement_source.as_ref().ok_or_else(|| {
            EngineError::new("suspended physical spell source identity is missing")
        })?;
        card_zone_transition::reset_movement_card(&mut card, movement_source)?;
        card.flags.insert("suspended".to_string(), true);
        card.counters
            .insert("time".to_string(), time_counters.max(1));
        self.commit_card_zone_transition(
            &mut card,
            movement_source,
            &card_zone_transition::ObjectZone::Exile,
            card_zone_transition::ObjectTransitionReason::Move,
        )?;
        self.state.players[owner_index].exile.push(card);
        self.record_event(
            "cardSuspended",
            Some(controller),
            Some(card_id),
            json!({ "stackId": stack_id, "timeCounters": time_counters.max(1) }),
        );
        Ok(())
    }

    pub(in crate::engine) fn stack_target_candidates(
        &self,
        stack_object: &StackObject,
        target_id: &str,
    ) -> Vec<TargetRef> {
        self.retarget_candidates_for_stack_target(stack_object, target_id)
    }

    pub(in crate::engine) fn choose_stack_target(
        &mut self,
        target_stack_id: &str,
        target_id: &str,
        chooser_id: &str,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let Some(stack_object) = self
            .state
            .stack
            .iter()
            .find(|object| object.id == target_stack_id)
            .cloned()
        else {
            return Ok(());
        };
        let candidates = self.stack_target_candidates(&stack_object, target_id);
        if candidates.is_empty() {
            return Ok(());
        }
        let labels = candidates
            .iter()
            .map(|target| match target {
                TargetRef::Player { player_id } => format!("player:{player_id}"),
                TargetRef::Permanent { instance_id } => format!("permanent:{instance_id}"),
                TargetRef::Card { instance_id } => format!("card:{instance_id}"),
                TargetRef::StackObject { stack_id } => format!("stack:{stack_id}"),
            })
            .collect::<Vec<_>>();
        let Some(selected) = self.choose_resolution_option(
            &stack_object,
            provider,
            chooser_id,
            labels.clone(),
            "Choose a legal target.",
        )?
        else {
            return Ok(());
        };
        let Some(selected_index) = labels.iter().position(|label| label == &selected) else {
            return Ok(());
        };
        let selected_target = candidates[selected_index].clone();
        let mut recaptured_decisions = stack_object.decisions.clone();
        self.capture_target_incarnation(&mut recaptured_decisions, target_id, &selected_target)?;
        let previous_targets = stack_object.targets.clone();
        let mut current_targets = previous_targets.clone();
        current_targets.insert(target_id.to_string(), selected_target.clone());
        self.validate_target_cost_programs(&stack_object.controller, &current_targets)?;
        if let Some(target_object) = self
            .state
            .stack
            .iter_mut()
            .find(|object| object.id == target_stack_id)
        {
            target_object.decisions = recaptured_decisions;
            target_object
                .targets
                .insert(target_id.to_string(), selected_target.clone());
        }
        let newly_targeted =
            targeting_triggers::newly_targeted_identities(&previous_targets, &current_targets);
        if !newly_targeted.is_empty() {
            self.enqueue_targeting_triggers(target_stack_id, &newly_targeted)?;
        }
        Ok(())
    }

    pub(in crate::engine) fn choose_new_targets_for_copy(
        &mut self,
        stack_id: &str,
        chooser_id: &str,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let target_ids = self
            .state
            .stack
            .iter()
            .find(|object| object.id == stack_id)
            .map(|object| object.targets.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        for target_id in target_ids {
            self.choose_stack_target(stack_id, &target_id, chooser_id, provider)?;
        }
        Ok(())
    }
}
