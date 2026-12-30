//! Putting triggered abilities on the stack and publishing ability-activation,
//! targeting, paradigm and enter-the-battlefield triggers.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn put_triggered_ability_on_stack(
        &mut self,
        source: &CardInstance,
        rule: Value,
    ) -> trigger_multiplicity::TriggerPublicationOutcome {
        self.put_triggered_ability_on_stack_with_decisions(source, rule, BTreeMap::new())
    }

    pub(in crate::engine) fn put_triggered_ability_on_stack_with_decisions(
        &mut self,
        source: &CardInstance,
        rule: Value,
        decisions: BTreeMap<String, Value>,
    ) -> trigger_multiplicity::TriggerPublicationOutcome {
        self.put_triggered_ability_on_stack_with_multiplicity(
            source,
            rule,
            decisions,
            None,
            trigger_multiplicity::CapturedOccurrence::Live,
        )
    }

    pub(in crate::engine) fn put_triggered_ability_on_stack_with_multiplicity(
        &mut self,
        source: &CardInstance,
        rule: Value,
        decisions: BTreeMap<String, Value>,
        captured: Option<&trigger_multiplicity::TriggerMultiplicitySnapshot>,
        occurrence: trigger_multiplicity::CapturedOccurrence,
    ) -> trigger_multiplicity::TriggerPublicationOutcome {
        self.publish_triggered_ability(
            source,
            rule,
            decisions,
            captured,
            occurrence,
            trigger_multiplicity::TriggerOrigin::ObjectAbility,
        )
    }

    pub(in crate::engine) fn put_triggered_ability_on_stack_with_origin(
        &mut self,
        source: &CardInstance,
        rule: Value,
        decisions: BTreeMap<String, Value>,
        origin: trigger_multiplicity::TriggerOrigin,
    ) -> trigger_multiplicity::TriggerPublicationOutcome {
        self.publish_triggered_ability(
            source,
            rule,
            decisions,
            None,
            trigger_multiplicity::CapturedOccurrence::Live,
            origin,
        )
    }

    /// A condition an event states about its occurrence, read with the
    /// evaluator of the trigger's resolution: the pending ability's source
    /// (its departure capture once it left the battlefield, CR 603.10a) and
    /// the event's decisions.
    pub(in crate::engine) fn trigger_publication_condition_holds(
        &self,
        condition: &Value,
        source: &CardInstance,
        decisions: &BTreeMap<String, Value>,
    ) -> bool {
        let pending = self.pending_trigger(source, decisions, None);
        self.pending_trigger_condition_holds(condition, &pending)
    }

    /// The triggered ability `rule` as it would be put on the stack. It
    /// carries its own rule, so a record of that ability (`if you haven't
    /// added mana with this ability this turn`) reads the same rule its
    /// resolution will.
    pub(in crate::engine) fn pending_trigger(
        &self,
        source: &CardInstance,
        decisions: &BTreeMap<String, Value>,
        rule: Option<&Value>,
    ) -> StackObject {
        let mut pending = StackObject {
            id: "pending-trigger-condition".to_string(),
            controller: source.controller.clone(),
            card: source.clone(),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: Some("triggeredAbility".to_string()),
            ability_rule: rule.cloned(),
            decisions: decisions.clone(),
            targets: BTreeMap::new(),
        };
        if let Some(departed) = self.departed_trigger_source(source) {
            pending.card = departed.card;
            for (key, value) in departed.decisions {
                pending.decisions.entry(key).or_insert(value);
            }
        }
        pending
    }

    /// A delayed trigger's condition reads the objects and players it
    /// captured (CR 603.7c), bound as its resolution binds them.
    pub(in crate::engine) fn pending_trigger_condition_holds(
        &self,
        condition: &Value,
        pending: &StackObject,
    ) -> bool {
        let bindings = self.captured_reference_bindings(pending);
        self.runtime_condition_value(condition, pending, &bindings, &pending.decisions)
    }

    /// Whether publishing `rule` can pass its intervening `if` (CR 603.4),
    /// for a path that must know it before it publishes. An `if` without a
    /// value passes: the publication refuses it and reports it.
    pub(in crate::engine) fn intervening_if_admits(
        &self,
        rule: &Value,
        source: &CardInstance,
        decisions: &BTreeMap<String, Value>,
    ) -> bool {
        rule.get("condition").is_none_or(|condition| {
            let mut decisions = decisions.clone();
            Self::merge_created_trigger_decisions(rule, &mut decisions);
            self.capture_event_object(&mut decisions);
            let pending = self.pending_trigger(source, &decisions, Some(rule));
            self.pending_trigger_condition_holds(condition, &pending)
                || self
                    .unresolved_condition_amount(
                        condition,
                        &pending,
                        &self.captured_reference_bindings(&pending),
                        &pending.decisions,
                    )
                    .is_some()
        })
    }

    /// The object `instance_id` names now (CR 400.7), or its bare id when it
    /// left the battlefield or is untracked.
    fn object_incarnation(&self, instance_id: &str) -> String {
        self.permanent_position(instance_id)
            .map(|(player, card)| &self.state.players[player].battlefield[card])
            .and_then(Self::tracked_zone_identity)
            .filter(|identity| !identity.is_empty())
            .unwrap_or(instance_id)
            .to_string()
    }

    pub(in crate::engine) fn publish_triggered_ability(
        &mut self,
        source: &CardInstance,
        rule: Value,
        decisions: BTreeMap<String, Value>,
        captured: Option<&trigger_multiplicity::TriggerMultiplicitySnapshot>,
        occurrence: trigger_multiplicity::CapturedOccurrence,
        origin: trigger_multiplicity::TriggerOrigin,
    ) -> trigger_multiplicity::TriggerPublicationOutcome {
        if self.check_quantity_failure().is_err() {
            return trigger_multiplicity::TriggerPublicationOutcome::Failed;
        }
        // The event object's incarnation and relations as the event saw them.
        let mut decisions = decisions;
        Self::merge_created_trigger_decisions(&rule, &mut decisions);
        self.capture_event_object(&mut decisions);
        if rule["minimumClassLevel"].as_i64().is_some_and(|minimum| {
            i64::from(source.counters.get("classLevel").copied().unwrap_or(1)) < minimum
        }) {
            return trigger_multiplicity::TriggerPublicationOutcome::Suppressed;
        }
        // The first occurrence is an attribute of the event: it is consumed
        // even when the event's own `while` condition or the intervening `if`
        // below then suppresses the publication (CR 603.2, 603.4), so a later
        // occurrence of the turn is never the first one.
        let not_first = self.first_occurrence_suppresses(&rule, source, &decisions);
        if self.event_condition_suppresses(&rule, source, &decisions) || not_first {
            return trigger_multiplicity::TriggerPublicationOutcome::Suppressed;
        }
        // CR 603.4: the intervening `if`, for every path that publishes.
        if let Some(condition) = rule.get("condition") {
            let pending = self.pending_trigger(source, &decisions, Some(&rule));
            let holds = self.pending_trigger_condition_holds(condition, &pending);
            let bindings = self.captured_reference_bindings(&pending);
            self.report_unresolved_condition(condition, &pending, &bindings, &pending.decisions);
            if !holds {
                return trigger_multiplicity::TriggerPublicationOutcome::Suppressed;
            }
        }
        let trigger_limit_id = rule["triggerLimit"]["id"].as_str();
        let trigger_limit_kind = value_kind(&rule["triggerLimit"]);
        // CR 400.7: a trigger limit counts the triggers of one object. A card
        // that changed zones is a new object with a new incarnation, so its
        // earlier triggers no longer count; an untracked card is one object.
        let source_incarnation = Self::tracked_zone_identity(source)
            .filter(|identity| !identity.is_empty())
            .map(str::to_owned);
        // CR 113.2c: each effect granting the ability gives an instance of its
        // own, with its own limit.
        let trigger_limit_grantor = trigger_limit_id
            .and(rule["grantedByInstanceId"].as_str())
            .map(|grantor| self.object_incarnation(grantor));
        let trigger_limit_count = match trigger_limit_kind {
            Some("timesEachTurn") => rule["triggerLimit"]["count"]
                .as_u64()
                .and_then(|count| usize::try_from(count).ok())
                .unwrap_or(1),
            _ => 1,
        };
        if trigger_limit_id.is_some_and(|limit_id| {
            let earlier = self.state.events.iter().filter(|event| {
                (trigger_limit_kind == Some("oncePerGameObject")
                    || event.turn_number == self.state.turn_number)
                    && event.kind == "triggeredAbilityPutOnStack"
                    && event.card_instance_id.as_deref() == Some(source.instance_id.as_str())
                    && event.detail["triggerLimitId"].as_str() == Some(limit_id)
                    && event.detail["sourceIncarnation"].as_str() == source_incarnation.as_deref()
                    && event.detail["triggerLimitGrantor"].as_str()
                        == trigger_limit_grantor.as_deref()
                    // One event that triggers an additional time (CR 603.2d)
                    // is one use of the limit.
                    && event.detail["additionalTrigger"].as_bool() != Some(true)
            });
            earlier.take(trigger_limit_count).count() == trigger_limit_count
        }) {
            return trigger_multiplicity::TriggerPublicationOutcome::Suppressed;
        }
        let additional = if !matches!(
            origin,
            trigger_multiplicity::TriggerOrigin::ObjectAbility
                | trigger_multiplicity::TriggerOrigin::Unproven
        ) {
            Ok(0)
        } else if let Some(snapshot) = captured {
            self.additional_trigger_count_from_snapshot(
                source, &rule, &decisions, snapshot, occurrence,
            )
        } else {
            self.additional_trigger_count(source, &rule, &decisions)
        };
        let trigger_count = additional.and_then(|additional| {
            if origin == trigger_multiplicity::TriggerOrigin::Unproven && additional > 0 {
                return Err(EngineError::new("UnsupportedTriggerProvenance: applicable multiplicity needs authenticated ability ownership"));
            }
            trigger_multiplicity::checked_occurrence_count(additional)
        });
        let trigger_count = match trigger_count {
            Ok(count) => count,
            Err(error) => {
                self.defer_quantity_failure(error);
                return trigger_multiplicity::TriggerPublicationOutcome::Failed;
            }
        };
        if self.stack_sequence.checked_add(trigger_count).is_none() {
            self.defer_quantity_failure(EngineError::new(
                "trigger stack identity sequence exhausted",
            ));
            return trigger_multiplicity::TriggerPublicationOutcome::Failed;
        }
        if self
            .state
            .stack
            .len()
            .checked_add(trigger_count)
            .is_none_or(|count| {
                count > trigger_multiplicity::MAX_TRIGGER_OCCURRENCES_PER_PUBLICATION
            })
        {
            self.defer_quantity_failure(EngineError::new(
                "trigger pending stack resource budget exceeded",
            ));
            return trigger_multiplicity::TriggerPublicationOutcome::Failed;
        }
        let mut last_stack_id = String::new();
        let mut published_stack_ids = Vec::with_capacity(trigger_count);
        // CR 603.10a: a trigger of a source that already left the battlefield
        // reads that incarnation's authenticated last-known information.
        let departed = self.departed_trigger_source(source);
        for copy_index in 0..trigger_count {
            self.stack_sequence += 1;
            let stack_id = format!("stack:{}", self.stack_sequence);
            let mut trigger_decisions = decisions.clone();
            let mut card = source.clone();
            if let Some(departed) = &departed {
                card = departed.card.clone();
                for (key, value) in &departed.decisions {
                    trigger_decisions
                        .entry(key.clone())
                        .or_insert_with(|| value.clone());
                }
            }
            self.state.stack.push(StackObject {
                id: stack_id.clone(),
                controller: source.controller.clone(),
                card,
                cant_be_countered: false,
                exile_on_leave_stack: false,
                ability_kind: Some("triggeredAbility".to_string()),
                ability_rule: Some(rule.clone()),
                decisions: trigger_decisions,
                targets: BTreeMap::new(),
            });
            let mut detail = json!({
                "additionalTrigger": copy_index > 0,
                "cardName": source.definition.name,
                "objectKind": "triggeredAbility",
                "stackId": stack_id,
                "triggerLimitId": trigger_limit_id,
            });
            if let Some(incarnation) = &source_incarnation {
                detail["sourceIncarnation"] = json!(incarnation);
            }
            if let Some(grantor) = &trigger_limit_grantor {
                detail["triggerLimitGrantor"] = json!(grantor);
            }
            self.record_event(
                "triggeredAbilityPutOnStack",
                Some(source.controller.clone()),
                Some(source.instance_id.clone()),
                detail,
            );
            published_stack_ids.push(stack_id.clone());
            last_stack_id = stack_id;
        }
        if origin == trigger_multiplicity::TriggerOrigin::ObjectAbility
            && !last_stack_id.is_empty()
            && captured.map_or_else(
                || {
                    source.flags.get("attacking").copied().unwrap_or(false)
                        && self.permanent_is_creature(source)
                },
                |snapshot| snapshot.source_was_attacking && snapshot.source_was_creature,
            )
        {
            for stack_id in published_stack_ids {
                self.enqueue_attacking_creature_ability_triggers(source, &stack_id);
                if self.check_quantity_failure().is_err() {
                    return trigger_multiplicity::TriggerPublicationOutcome::Failed;
                }
            }
        }
        if self.check_quantity_failure().is_err() {
            trigger_multiplicity::TriggerPublicationOutcome::Failed
        } else {
            trigger_multiplicity::TriggerPublicationOutcome::Published(last_stack_id)
        }
    }

    fn enqueue_attacking_creature_ability_triggers(
        &mut self,
        triggering_source: &CardInstance,
        triggering_stack_id: &str,
    ) {
        let triggers = self
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|source| source.controller == triggering_source.controller)
            .flat_map(|source| {
                self.effective_rules(&source)
                    .iter()
                    .filter(|rule| {
                        triggered_rule_supported(rule)
                            && triggered_event_variants(&rule["event"])
                                .iter()
                                .any(|event| {
                                    value_kind(event) == Some("attackingCreatureAbilityTriggered")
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
                BTreeMap::from([(
                    "triggeringStackId".to_string(),
                    Value::String(triggering_stack_id.to_string()),
                )]),
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    pub(in crate::engine) fn enqueue_ring_bearer_blocked_trigger(
        &mut self,
        attacker_id: &str,
        blocker_id: &str,
    ) {
        let Some(ring_bearer) = self
            .permanent_position(attacker_id)
            .map(|(player_index, card_index)| {
                self.state.players[player_index].battlefield[card_index].clone()
            })
            .filter(|attacker| self.ring_bearer_level(attacker) >= 3)
        else {
            return;
        };
        self.put_triggered_ability_on_stack_with_origin(
            &ring_bearer,
            json!({
                "kind": "triggeredAbility",
                "source": { "kind": "self" },
                "event": { "kind": "becameBlocked", "object": { "kind": "self" } },
                "effects": [{
                    "kind": "scheduleSacrificeAtEndCombat",
                    "object": { "kind": "blockingPermanent" },
                }],
            }),
            BTreeMap::from([(
                "blockingPermanentId".to_string(),
                Value::String(blocker_id.to_string()),
            )]),
            trigger_multiplicity::TriggerOrigin::Emblem,
        );
        if self.check_quantity_failure().is_err() {
            return;
        }
    }

    pub(in crate::engine) fn enqueue_nonmana_ability_activated_triggers(
        &mut self,
        activating_player_id: &str,
        triggering_stack_id: &str,
    ) {
        let triggering_definition = self
            .state
            .stack
            .iter()
            .find(|object| object.id == triggering_stack_id)
            .map(|object| object.card.definition.clone());
        let triggering_is_loyalty = self
            .state
            .stack
            .iter()
            .find(|object| object.id == triggering_stack_id)
            .and_then(|object| object.ability_rule.as_ref())
            .is_some_and(|rule| {
                rule["costs"].as_array().is_some_and(|costs| {
                    costs
                        .iter()
                        .any(|cost| value_kind(cost) == Some("payLoyalty"))
                })
            });
        let triggering_has_x = self
            .state
            .stack
            .iter()
            .find(|object| object.id == triggering_stack_id)
            .and_then(|object| object.ability_rule.as_ref())
            .is_some_and(|rule| {
                rule["costs"].as_array().is_some_and(|costs| {
                    costs.iter().any(|cost| {
                        value_kind(cost) == Some("payMana")
                            && cost["manaCost"]
                                .as_str()
                                .is_some_and(|mana_cost| mana_cost.contains("{X}"))
                    })
                })
            });
        let triggering_class = self
            .state
            .stack
            .iter()
            .find(|object| object.id == triggering_stack_id)
            .and_then(|object| object.ability_rule.as_ref())
            .and_then(|rule| rule["abilityClass"].as_str())
            .map(str::to_string);
        let triggering_loyalty_change = self
            .state
            .stack
            .iter()
            .find(|object| object.id == triggering_stack_id)
            .and_then(|object| object.decisions.get("loyaltyChange"))
            .and_then(Value::as_i64)
            .and_then(|value| i32::try_from(value).ok())
            .unwrap_or(0);
        // The zone the activated ability's source was in (CR 602.2): a card
        // activation records it; a permanent's activation records none.
        let triggering_source_zone = self
            .state
            .events
            .iter()
            .rev()
            .find(|event| {
                event.kind == "activatedAbilityPutOnStack"
                    && event.detail["stackId"].as_str() == Some(triggering_stack_id)
            })
            .map(|event| {
                event.detail["sourceZone"]
                    .as_str()
                    .unwrap_or("battlefield")
                    .to_string()
            });
        let observes = |source: &CardInstance, rule: &Value| {
            triggered_event_variants(&rule["event"])
                .iter()
                .any(|event| {
                    event["sourceZone"]
                        .as_str()
                        .is_none_or(|zone| triggering_source_zone.as_deref() == Some(zone))
                        && player_event_matchers::activation_player_observed(
                            event,
                            source,
                            activating_player_id,
                        )
                        && event["loyaltyOnly"]
                            .as_bool()
                            .is_none_or(|required| !required || triggering_is_loyalty)
                        && event["abilityClass"]
                            .as_str()
                            .is_none_or(|class| triggering_class.as_deref() == Some(class))
                        && integer_value(&event["minimumLoyaltyRemoved"])
                            .is_none_or(|minimum| triggering_loyalty_change <= -minimum)
                        && match value_kind(event) {
                            Some("nonManaAbilityActivated") => true,
                            Some("nonManaAbilityActivatedWithX") => triggering_has_x,
                            Some("abilityActivated") => {
                                triggering_definition.as_ref().is_some_and(|definition| {
                                    matches_card_filter(definition, &event["where"])
                                })
                            }
                            _ => false,
                        }
                })
        };
        let mut triggers = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.battlefield.iter())
            .flat_map(|source| {
                self.effective_rules(&source)
                    .iter()
                    .filter(|rule| triggered_rule_supported(rule) && observes(source, *rule))
                    .cloned()
                    .map(|rule| (source.clone(), rule))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        // `Whenever you activate an exhaust ability, return this card from
        // your graveyard` (CR 113.6): the same activation record.
        triggers.extend(self.card_zone_triggered_rules(&observes));
        for (source, rule) in triggers {
            self.put_triggered_ability_on_stack_with_decisions(
                &source,
                rule,
                BTreeMap::from([
                    (
                        "triggeringStackId".to_string(),
                        Value::String(triggering_stack_id.to_string()),
                    ),
                    (
                        "triggeringPlayerId".to_string(),
                        Value::String(activating_player_id.to_string()),
                    ),
                ]),
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    pub(in crate::engine) fn enqueue_library_searched_triggers(
        &mut self,
        searching_player_id: &str,
    ) {
        let triggers = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.battlefield.iter())
            .flat_map(|source| {
                self.effective_rules(&source)
                    .iter()
                    .filter(|rule| {
                        triggered_rule_supported(rule)
                            && triggered_event_variants(&rule["event"])
                                .iter()
                                .any(|event| {
                                    value_kind(event) == Some("librarySearched")
                                        && event["anyPlayer"].as_bool() == Some(true)
                                        && source.controller != searching_player_id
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
                BTreeMap::from([(
                    "triggeringPlayerId".to_string(),
                    Value::String(searching_player_id.to_string()),
                )]),
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    pub(in crate::engine) fn enqueue_targeting_triggers(
        &mut self,
        stack_id: &str,
        targets: &BTreeMap<String, TargetRef>,
    ) -> Result<(), EngineError> {
        let Some(targeting_stack) = self
            .state
            .stack
            .iter()
            .find(|object| object.id == stack_id)
            .cloned()
        else {
            return Ok(());
        };
        let targeting_stack_is_spell = stack_object_is_spell(&targeting_stack);
        let targeting_stack_is_ability = targeting_stack.ability_kind.is_some();
        let targeting_player_id = targeting_stack.controller;
        self.validate_target_cost_programs(&targeting_player_id, targets)?;
        self.enqueue_generic_became_target_triggers(stack_id, targets);
        let targeted_permanents = targets
            .values()
            .filter_map(|target| match target {
                TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                _ => None,
            })
            .collect::<BTreeSet<_>>();
        let wards = targeted_permanents
            .iter()
            .cloned()
            .filter_map(|instance_id| {
                let (player_index, card_index) = self.permanent_position(&instance_id)?;
                let permanent = self.state.players[player_index].battlefield[card_index].clone();
                (permanent.controller != targeting_player_id).then_some(permanent)
            })
            .flat_map(|permanent| {
                self.ward_costs_for_permanent(&permanent, &targeting_player_id)
                    .into_iter()
                    .map(move |cost| (permanent.clone(), cost))
            })
            .collect::<Vec<_>>();
        for (source, cost) in wards {
            let object = json!({"kind":"triggeringStackObject"});
            let payer = json!({"kind":"triggeringPlayer"});
            let program = resolution_costs::optional_cost_program(
                "resolutionPayment0",
                payer.clone(),
                cost.clone(),
                vec![json!({
                    "kind":"emitAbilitySignal","abilityId":"wardPaid","player":payer,
                    "payload":{"cost":cost,"stackId":stack_id},
                })],
                vec![json!({"kind":"counterStackObject","object":object.clone()})],
            );
            self.put_triggered_ability_on_stack_with_decisions(
                &source,
                json!({
                    "kind":"triggeredAbility","source":{"kind":"self"},
                    "event":{"kind":"becameTarget","object":{"kind":"self"}},
                    "effects":[{
                        "kind":"conditional",
                        "condition":{"kind":"objectMatchesFilter","object":object,"where":null},
                        "then":program,"else":[],
                    }],
                }),
                BTreeMap::from([
                    (
                        "triggeringStackId".to_string(),
                        Value::String(stack_id.to_string()),
                    ),
                    (
                        "triggeringPlayerId".to_string(),
                        Value::String(targeting_player_id.clone()),
                    ),
                ]),
            );
            self.check_quantity_failure()?;
        }
        for instance_id in &targeted_permanents {
            let Some((player_index, card_index)) = self.permanent_position(instance_id) else {
                continue;
            };
            let source = self.state.players[player_index].battlefield[card_index].clone();
            if source.controller == targeting_player_id {
                continue;
            }
            for rule in self.effective_rules(&source).iter().filter(|rule| {
                triggered_rule_supported(rule)
                    && triggered_event_variants(&rule["event"])
                        .iter()
                        .any(|event| {
                            value_kind(event) == Some("becameTarget")
                                && !targeting_triggers::is_generic_became_target_event(event)
                                && value_kind(&event["object"]) == Some("self")
                                && (event["stackObjectKind"].as_str() != Some("spell")
                                    || targeting_stack_is_spell)
                        })
            }) {
                self.put_triggered_ability_on_stack_with_decisions(
                    &source,
                    rule.clone(),
                    BTreeMap::from([
                        (
                            "targetingStackId".to_string(),
                            Value::String(stack_id.to_string()),
                        ),
                        (
                            "triggeringStackId".to_string(),
                            Value::String(stack_id.to_string()),
                        ),
                        (
                            "targetingPlayerId".to_string(),
                            Value::String(targeting_player_id.clone()),
                        ),
                    ]),
                );
                self.check_quantity_failure()?;
            }
        }
        if targeting_stack_is_ability
            && targets.values().any(|target| {
                matches!(
                    target,
                    TargetRef::Player { .. } | TargetRef::Permanent { .. }
                )
            })
        {
            let controlled_ability_target_triggers = self
                .state
                .players
                .iter()
                .flat_map(|player| player.battlefield.iter())
                .filter(|source| source.controller == targeting_player_id)
                .flat_map(|source| {
                    self.effective_rules(&source)
                        .iter()
                        .filter(|rule| {
                            triggered_rule_supported(rule)
                                && triggered_event_variants(&rule["event"])
                                    .iter()
                                    .any(|event| {
                                        value_kind(event)
                                            == Some("objectBecameTargetOfControlledAbility")
                                    })
                        })
                        .cloned()
                        .map(|rule| (source.clone(), rule))
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>();
            for (source, rule) in controlled_ability_target_triggers {
                self.put_triggered_ability_on_stack_with_decisions(
                    &source,
                    rule,
                    BTreeMap::from([(
                        "triggeringStackId".to_string(),
                        Value::String(stack_id.to_string()),
                    )]),
                );
                self.check_quantity_failure()?;
            }
        }
        Ok(())
    }

    pub(in crate::engine) fn establish_paradigm(
        &mut self,
        stack_object: &StackObject,
        spell_name: &str,
    ) {
        let already_established = self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("paradigmDelayedTrigger")
                && modifier["playerId"].as_str() == Some(stack_object.controller.as_str())
                && modifier["spellName"].as_str() == Some(spell_name)
        });
        if already_established {
            return;
        }
        let modifier = json!({
            "kind": "paradigmDelayedTrigger",
            "playerId": stack_object.controller,
            "sourceCardInstanceId": stack_object.card.instance_id,
            "spellDefinition": stack_object.card.definition,
            "spellName": spell_name,
        });
        self.state.rule_modifiers.push(modifier.clone());
        self.record_event(
            "paradigmEstablished",
            Some(stack_object.controller.clone()),
            Some(stack_object.card.instance_id.clone()),
            modifier,
        );
    }

    pub(in crate::engine) fn enqueue_paradigm_triggers(&mut self) {
        let active_player = &self.state.players[self.state.active_player];
        if active_player.has_lost {
            return;
        }
        let player_id = active_player.id.clone();
        let modifiers = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("paradigmDelayedTrigger")
                    && modifier["playerId"].as_str() == Some(player_id.as_str())
            })
            .cloned()
            .collect::<Vec<_>>();
        for modifier in modifiers {
            let Ok(definition) =
                serde_json::from_value::<CardDefinition>(modifier["spellDefinition"].clone())
            else {
                continue;
            };
            let source_id = modifier["sourceCardInstanceId"]
                .as_str()
                .unwrap_or("paradigm")
                .to_string();
            let source = CardInstance {
                instance_id: source_id.clone(),
                definition: definition.into(),
                printed_definition: None,
                owner: player_id.clone(),
                controller: player_id.clone(),
                tapped: false,
                summoning_sick: false,
                damage_marked: 0,
                power_modifier: 0,
                toughness_modifier: 0,
                counters: BTreeMap::new(),
                flags: BTreeMap::new(),
                battle_protector: None,
                attached_to: None,
            };
            let outcome = self.put_triggered_ability_on_stack_with_origin(
                &source,
                json!({
                    "kind": "triggeredAbility",
                    "source": { "kind": "self" },
                    "effects": [{ "kind": "castParadigmCopy" }]
                }),
                BTreeMap::new(),
                trigger_multiplicity::TriggerOrigin::Delayed,
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
            let Some(stack_id) = outcome.published_id() else {
                continue;
            };
            self.record_event(
                "paradigmTriggered",
                Some(player_id.clone()),
                Some(source_id),
                json!({
                    "spellName": modifier["spellName"],
                    "stackId": stack_id,
                }),
            );
        }
    }

    pub(in crate::engine) fn enqueue_enter_battlefield_triggers(&mut self, source: &CardInstance) {
        // The entry owner prepared this source before publishing any event.
        // Publishing ETB must preserve already captured landPlayed/token sources.
        self.publish_prepared_enter_battlefield_triggers(source);
    }

    pub(in crate::engine) fn publish_prepared_enter_battlefield_triggers(
        &mut self,
        source: &CardInstance,
    ) {
        // Read the prepared event snapshot once before Saga/queue side effects.
        let entry_observation = entry_observation::EntryObservation::capture(source);
        // A Saga's initial lore is a replacement tied to entering, not an
        // enter-the-battlefield trigger, so trigger-suppression effects cannot
        // suppress its chapter ability.
        self.initialize_saga_lore_on_entry(source);
        if let Some((player_index, card_index)) = self.permanent_position(&source.instance_id) {
            self.state.players[player_index].battlefield[card_index]
                .flags
                .insert("enteredThisTurn".to_string(), true);
        }
        self.record_event(
            "permanentEnteredBattlefield",
            Some(source.controller.clone()),
            Some(source.instance_id.clone()),
            json!({
                "typeLine": source.definition.type_line,
                "wasCreature": is_creature(&source.definition),
            }),
        );
        // One collection serves every observer below: reading each
        // permanent's effective rules on its own would collect the static
        // modifiers once per permanent, per entering permanent.
        let modifiers = self.battlefield_static_modifiers();
        let enter_triggers_suppressed = modifiers.iter().any(|(_, modifier)| {
            value_kind(modifier) == Some("suppressTriggerCreation")
                && matches_card_filter(&source.definition, &modifier["causedBy"]["object"]["where"])
        });
        if enter_triggers_suppressed {
            self.record_event(
                "enterBattlefieldTriggersSuppressed",
                Some(source.controller.clone()),
                Some(source.instance_id.clone()),
                json!({}),
            );
            return;
        }
        // Entry observers with their observing rules: permanents, and the
        // cards in a graveyard or the command zone whose rules function
        // there (CR 113.6). A card-zone source reads only its rules of that
        // zone, never a battlefield rule it would have as a permanent.
        let observes_entry = |rule: &Value| {
            zone_change_events::rule_observes_zone_change(
                rule,
                zone_change_events::ZoneChangeGroup::Entry,
            )
        };
        let mut trigger_sources = {
            // The board does not change while its observers are read: the
            // printed board facts each permanent's rules read (ability loss,
            // grants) are collected once for the scan, not per permanent.
            let _static_modifier_frame = statics::StaticModifierFrame::enter(self);
            self.state
                .players
                .iter()
                .filter(|player| !player.has_lost)
                .flat_map(|player| player.battlefield.iter())
                .filter_map(|trigger_source| {
                    let rules = self
                        .effective_rules_with_modifiers(trigger_source, &modifiers)
                        .iter()
                        .filter(|rule| {
                            triggered_rule_supported(rule)
                                && self.rule_active_for_source(trigger_source, rule)
                                && observes_entry(*rule)
                        })
                        .cloned()
                        .collect::<Vec<_>>();
                    (!rules.is_empty()).then(|| (trigger_source.clone(), rules))
                })
                .collect::<Vec<_>>()
        };
        trigger_sources.extend(
            self.card_zone_observer_rules()
                .into_iter()
                .map(|(trigger_source, rules)| {
                    let rules = rules
                        .into_iter()
                        .filter(|rule| observes_entry(rule))
                        .collect::<Vec<_>>();
                    (trigger_source, rules)
                })
                .filter(|(_, rules)| !rules.is_empty()),
        );
        let mut triggers = Vec::new();
        for (rule_index, rule) in self.effective_rules(&source).printed().filter(|(_, rule)| {
            value_kind(rule) == Some("keywordAbility")
                && offspring_ability_supported(&rule["ability"])
        }) {
            if !source
                .flags
                .get(&offspring_decision_id(rule_index))
                .copied()
                .unwrap_or(false)
            {
                continue;
            }
            triggers.push((
                source.clone(),
                json!({
                    "kind": "triggeredAbility",
                    "source": { "kind": "self" },
                    "event": rule["ability"]["trigger"]["event"].clone(),
                    "effects": rule["ability"]["trigger"]["effects"].clone(),
                }),
            ));
        }
        if source
            .flags
            .get("castWithAlternativeCost:evoke")
            .copied()
            .unwrap_or(false)
        {
            triggers.push((
                source.clone(),
                json!({
                    "kind": "triggeredAbility",
                    "source": { "kind": "self" },
                    "event": { "kind": "enterBattlefield", "object": { "kind": "self" } },
                    "effects": [{
                        "kind": "sacrificePermanent",
                        "permanent": { "kind": "self" },
                    }],
                }),
            ));
        }
        for (trigger_source, rules) in trigger_sources {
            for rule in &rules {
                // One move record, read on the entering object (CR 603.6a).
                let matches_event = self.rule_matches_zone_change(
                    rule,
                    zone_change_events::ZoneChangeGroup::Entry,
                    &zone_change_events::ZoneChangeRecord {
                        object: source,
                        from: None,
                        to: "battlefield",
                        reason: None,
                    },
                    &trigger_source,
                );
                // The intervening `if` is checked once, on publication, with
                // the event's observed object (CR 603.4).
                if matches_event {
                    triggers.push((trigger_source.clone(), rule.clone()));
                }
            }
        }
        let decisions = BTreeMap::from([
            (
                "triggeringPermanentId".to_string(),
                Value::String(source.instance_id.clone()),
            ),
            (
                "triggeringPermanentController".to_string(),
                Value::String(source.controller.clone()),
            ),
            (
                "triggeringPlayerId".to_string(),
                Value::String(source.controller.clone()),
            ),
            (
                "triggeringPermanentPower".to_string(),
                Value::from(self.current_power(source)),
            ),
            (
                "triggeringPermanentToughness".to_string(),
                Value::from(self.current_toughness(source)),
            ),
            (
                "triggeringPermanentWasToken".to_string(),
                Value::Bool(source.definition.is_token),
            ),
            (
                "kicked".to_string(),
                Value::Bool(source.flags.get("kicked").copied().unwrap_or(false)),
            ),
        ]);
        for (trigger_source, rule) in triggers {
            if self.aggregated_trigger_already_claimed(&trigger_source.instance_id, &rule) {
                continue;
            }
            let mut trigger_decisions = decisions.clone();
            entry_observation.add_object_decision(&mut trigger_decisions);
            // CR 107.3m: the permanent's own enters trigger reads the X of the
            // spell it was; an object that was not cast has X of 0.
            if trigger_source.instance_id == source.instance_id {
                let x_value = self.source_cast_x_value(&source.instance_id, &BTreeMap::new());
                trigger_decisions.insert("xValue".to_string(), Value::from(x_value.unwrap_or(0)));
            }
            self.put_triggered_ability_on_stack_with_decisions(
                &trigger_source,
                rule,
                trigger_decisions,
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
        self.publish_created_entry_triggers(source, entry_observation, &decisions);
    }
}
