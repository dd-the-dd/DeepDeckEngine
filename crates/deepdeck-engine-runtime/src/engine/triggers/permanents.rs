//! Triggers on permanent and player events: tapping, dying, life, tokens,
//! class levels, sagas, doors and mana abilities.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn enqueue_card_plotted_triggers(&mut self, source: &CardInstance) {
        let rules = self
            .effective_rules(&source)
            .iter()
            .filter(|rule| {
                triggered_rule_supported(rule)
                    && value_kind(&rule["event"]) == Some("cardPlotted")
                    && value_kind(&rule["event"]["object"]) == Some("self")
            })
            .cloned()
            .collect::<Vec<_>>();
        for rule in rules {
            self.put_triggered_ability_on_stack(source, rule);
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    pub(in crate::engine) fn enqueue_saga_final_chapter_resolved_triggers(
        &mut self,
        saga: &CardInstance,
    ) {
        let triggers = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.battlefield.iter())
            .filter(|source| source.controller == saga.controller)
            .flat_map(|source| {
                self.effective_rules(&source)
                    .iter()
                    .filter(|rule| {
                        triggered_rule_supported(rule)
                            && triggered_event_variants(&rule["event"])
                                .iter()
                                .any(|event| {
                                    value_kind(event) == Some("sagaFinalChapterAbilityResolved")
                                        && matches_card_filter(
                                            object_predicate::DefinitionView::for_permanent(saga),
                                            &event["where"],
                                        )
                                })
                    })
                    .cloned()
                    .map(|rule| (source.clone(), rule))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        for (source, rule) in triggers {
            self.put_triggered_ability_on_stack(&source, rule);
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    pub(in crate::engine) fn enqueue_door_unlocked_triggers(
        &mut self,
        source: &CardInstance,
        door_index: usize,
    ) {
        let rules = self
            .effective_rules(&source)
            .iter()
            .filter(|rule| {
                triggered_rule_supported(rule)
                    && value_kind(&rule["event"]) == Some("doorUnlocked")
                    && rule["roomDoorIndex"].as_u64() == u64::try_from(door_index).ok()
                    && self.rule_active_for_source(source, rule)
            })
            .cloned()
            .collect::<Vec<_>>();
        for rule in rules {
            self.put_triggered_ability_on_stack(source, rule);
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
        self.enqueue_room_fully_unlocked_triggers(source);
    }

    pub(in crate::engine) fn enqueue_permanent_tapped_triggers(&mut self, source: &CardInstance) {
        self.enqueue_individual_permanent_tapped_triggers(source);
        self.enqueue_controlled_permanents_tapped_triggers(std::slice::from_ref(source));
    }

    pub(in crate::engine) fn enqueue_permanents_tapped_triggers(
        &mut self,
        sources: &[CardInstance],
    ) {
        for source in sources {
            self.enqueue_individual_permanent_tapped_triggers(source);
        }
        self.enqueue_controlled_permanents_tapped_triggers(sources);
    }

    fn enqueue_individual_permanent_tapped_triggers(&mut self, source: &CardInstance) {
        self.publish_observed_permanent_tapped(source);
        let triggers = self
            .effective_rules(&source)
            .iter()
            .filter(|rule| {
                triggered_rule_supported(rule)
                    && self.battlefield_observer_rule_active(source, rule)
                    && value_kind(&rule["event"]) == Some("permanentTapped")
                    && value_kind(&rule["event"]["object"]) == Some("self")
            })
            .cloned()
            .collect::<Vec<_>>();
        for rule in triggers {
            self.put_triggered_ability_on_stack(source, rule);
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
        let attachment_triggers = self
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|attachment| {
                attachment.attached_to.as_deref() == Some(source.instance_id.as_str())
            })
            .flat_map(|attachment| {
                self.effective_rules(&attachment)
                    .iter()
                    .filter(|rule| {
                        triggered_rule_supported(rule)
                            && value_kind(&rule["event"]) == Some("attachedPermanentTapped")
                            && value_kind(&rule["event"]["attachment"]) == Some("self")
                            && self.rule_active_for_source(attachment, rule)
                    })
                    .cloned()
                    .map(|rule| (attachment.clone(), rule))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        for (attachment, rule) in attachment_triggers {
            self.put_triggered_ability_on_stack_with_decisions(
                &attachment,
                rule,
                BTreeMap::from([
                    (
                        "triggeringPermanentId".to_string(),
                        Value::String(source.instance_id.clone()),
                    ),
                    (
                        "triggeringPermanentController".to_string(),
                        Value::String(source.controller.clone()),
                    ),
                ]),
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
        let active_player_id = self.state.players[self.state.active_player].id.clone();
        let first_tap_this_turn = self
            .state
            .events
            .iter()
            .filter(|event| {
                event.turn_number == self.state.turn_number
                    && event.kind == "permanentTapped"
                    && event.card_instance_id.as_deref() == Some(source.instance_id.as_str())
            })
            .count()
            <= 1;
        if source.controller == active_player_id
            && first_tap_this_turn
            && self
                .shared_battlefield_static_modifiers()
                .iter()
                .any(|(grant_source, modifier)| {
                    grant_source.controller == source.controller
                        && value_kind(modifier) == Some("grantFirstTapCounterTrigger")
                })
        {
            self.put_triggered_ability_on_stack_with_origin(
                source,
                json!({
                    "kind": "triggeredAbility",
                    "source": { "kind": "self" },
                    "event": { "kind": "permanentTapped", "object": { "kind": "self" } },
                    "effects": [{
                        "kind": "putCounters",
                        "permanent": { "kind": "abilitySource" },
                        "counter": "+1/+1",
                        "count": { "kind": "integer", "value": 1 },
                    }],
                }),
                BTreeMap::new(),
                trigger_multiplicity::TriggerOrigin::Unproven,
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    fn enqueue_controlled_permanents_tapped_triggers(&mut self, tapped: &[CardInstance]) {
        let controllers = tapped
            .iter()
            .map(|permanent| permanent.controller.clone())
            .collect::<BTreeSet<_>>();
        for controller in controllers {
            let matching_tapped = tapped
                .iter()
                .filter(|permanent| permanent.controller == controller)
                .collect::<Vec<_>>();
            let triggers = self.sharing_static_modifiers(|engine| {
                engine
                    .state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|source| source.controller == controller)
                    .flat_map(|source| {
                        engine
                            .effective_rules(&source)
                            .iter()
                            .filter_map(|rule| {
                                if !triggered_rule_supported(rule)
                                    || value_kind(&rule["event"])
                                        != Some("controlledPermanentsTapped")
                                    || !engine.rule_active_for_source(source, rule)
                                {
                                    return None;
                                }
                                let permanent_ids = matching_tapped
                                    .iter()
                                    .filter(|permanent| {
                                        engine.permanent_state_matches(
                                            permanent,
                                            &rule["event"]["where"],
                                        )
                                    })
                                    .map(|permanent| Value::String(permanent.instance_id.clone()))
                                    .collect::<Vec<_>>();
                                (!permanent_ids.is_empty())
                                    .then(|| (source.clone(), rule.clone(), permanent_ids))
                            })
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>()
            });
            for (source, rule, permanent_ids) in triggers {
                self.put_triggered_ability_on_stack_with_decisions(
                    &source,
                    rule,
                    BTreeMap::from([
                        (
                            "triggeringPermanentIds".to_string(),
                            Value::Array(permanent_ids.clone()),
                        ),
                        (
                            "triggeringPermanentCount".to_string(),
                            Value::from(i64::try_from(permanent_ids.len()).unwrap_or(i64::MAX)),
                        ),
                    ]),
                );
                if self.check_quantity_failure().is_err() {
                    return;
                }
            }
        }
    }

    pub(in crate::engine) fn enqueue_permanent_died_triggers(
        &mut self,
        died: &CardInstance,
        reason: &str,
        trigger_sources: &death_trigger_batch::DeathTriggerSourceSnapshot,
    ) {
        let mut triggers = Vec::new();
        if died.flags.get("blitzed").copied().unwrap_or(false) {
            triggers.push((
                died.clone(),
                json!({
                    "kind": "triggeredAbility",
                    "source": { "kind": "self" },
                    "event": {
                        "kind": "permanentDied",
                        "object": { "kind": "self" },
                    },
                    "effects": [{
                        "kind": "drawCards",
                        "player": {
                            "kind": "controllerOf",
                            "object": { "kind": "self" },
                        },
                        "count": { "kind": "integer", "value": 1 },
                    }],
                }),
            ));
        }
        if died.counters.get("+1/+1").copied().unwrap_or(0) == 0
            && self.permanent_has_keyword(died, "undying")
        {
            triggers.push((
                died.clone(),
                json!({
                    "kind": "triggeredAbility",
                    "source": { "kind": "self" },
                    "event": {
                        "kind": "permanentDied",
                        "object": { "kind": "self" },
                    },
                    "effects": [{
                        "kind": "returnAbilitySourceFromGraveyard",
                        "tapped": false,
                        "counter": "+1/+1",
                    }],
                }),
            ));
        }
        if died.counters.get("-1/-1").copied().unwrap_or(0) == 0
            && self.permanent_has_keyword(died, "persist")
        {
            triggers.push((
                died.clone(),
                json!({
                    "kind": "triggeredAbility",
                    "source": { "kind": "self" },
                    "event": {
                        "kind": "permanentDied",
                        "object": { "kind": "self" },
                    },
                    "effects": [{
                        "kind": "returnAbilitySourceFromGraveyard",
                        "tapped": false,
                        "counter": "-1/-1",
                    }],
                }),
            ));
        }
        // One typed record of the zone-change family (zone_change_events):
        // the dead permanent as it last existed on the battlefield.
        let death_record = zone_change_events::ZoneChangeRecord {
            object: died,
            from: Some("battlefield"),
            to: "graveyard",
            reason: Some(reason),
        };
        for trigger_source in trigger_sources.sources() {
            let source = &trigger_source.source;
            for rule in trigger_source
                .rules
                .iter()
                .filter(|rule| death_trigger_batch::rule_observes_permanent_death(rule))
            {
                let matches_event = self.rule_matches_zone_change(
                    rule,
                    zone_change_events::ZoneChangeGroup::Death,
                    &death_record,
                    source,
                );
                if matches_event {
                    triggers.push((source.clone(), rule.clone()));
                }
            }
        }
        triggers.extend(self.graveyard_death_triggers(&death_record, trigger_sources));
        let mut decisions = BTreeMap::from([
            (
                "triggeringPermanentId".to_string(),
                Value::String(died.instance_id.clone()),
            ),
            (
                "triggeringPermanentController".to_string(),
                Value::String(died.controller.clone()),
            ),
            (
                "triggeringPermanentOwner".to_string(),
                Value::String(died.owner.clone()),
            ),
            (
                "triggeringPermanentPower".to_string(),
                Value::from(self.current_power(died)),
            ),
            (
                "triggeringPermanentToughness".to_string(),
                Value::from(self.current_toughness(died)),
            ),
            (
                "triggeringPermanentCounterCount".to_string(),
                Value::from(died.counters.values().copied().sum::<i32>()),
            ),
            (
                "triggeringPermanentCounters".to_string(),
                serde_json::to_value(&died.counters).unwrap_or(Value::Null),
            ),
            // Its status and designations as it last existed (CR 603.10a).
            (
                "triggeringPermanentFlags".to_string(),
                serde_json::to_value(&died.flags).unwrap_or(Value::Null),
            ),
            (
                "triggeringPermanentManaValue".to_string(),
                Value::from(mana_value(&died.definition)),
            ),
            (
                "triggeringPermanentWasCreature".to_string(),
                Value::Bool(self.permanent_is_creature(died)),
            ),
            (
                "triggeringPermanentWasToken".to_string(),
                Value::Bool(died.definition.is_token),
            ),
            // Its name as it last existed (CR 608.2h): a characteristic
            // relation reads it once the object is gone.
            (
                super::super::references::EVENT_OBJECT_LAST_KNOWN_NAME.to_string(),
                Value::String(died.definition.name.clone()),
            ),
            (
                damage_preparation::DEPARTED_EVENT_OBJECT_IDENTITY.to_string(),
                damage_preparation::departed_identity_value(died),
            ),
            (
                "triggeringPermanentWasAttacking".to_string(),
                Value::Bool(died.flags.get("attacking").copied().unwrap_or(false)),
            ),
            (
                "triggeringPermanentWasBlocking".to_string(),
                Value::Bool(died.flags.get("blocking").copied().unwrap_or(false)),
            ),
            (
                "triggerReason".to_string(),
                Value::String(reason.to_string()),
            ),
        ]);
        object_condition::record_ceased_token(&mut decisions, died);
        // `one or more` deaths record their members with their last known
        // characteristics (CR 603.2c, 603.10a): `those creatures`.
        let died_last_known = self.event_member_last_known(died);
        for (source, rule) in triggers {
            let records_set = triggered_event_variants(&rule["event"])
                .into_iter()
                .any(event_batch::event_is_aggregated);
            if self.aggregated_trigger_already_claimed(&source.instance_id, &rule) {
                if records_set {
                    self.join_event_object_set_member(
                        &source.instance_id,
                        &rule,
                        &died.instance_id,
                        Some(&died_last_known),
                    );
                }
                continue;
            }
            let mut trigger_decisions = decisions.clone();
            if records_set {
                self.record_event_object_set_member(
                    &mut trigger_decisions,
                    &died.instance_id,
                    Some(died_last_known.clone()),
                );
            }
            let multiplicity = trigger_sources
                .sources()
                .iter()
                .find(|captured| captured.source.instance_id == source.instance_id)
                .map(|captured| &captured.multiplicity);
            self.put_triggered_ability_on_stack_with_multiplicity(
                &source,
                rule,
                trigger_decisions,
                multiplicity,
                trigger_multiplicity::CapturedOccurrence::Death,
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
        self.publish_created_zone_change_triggers(
            zone_change_events::ZoneChangeGroup::Death,
            &death_record,
            &decisions,
        );
        let death_life_gains = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("creatureDeathLifeGainUntilEndOfTurn")
                    && modifier["expiresAfterTurn"].as_u64()
                        == Some(u64::from(self.state.turn_number))
                    && self.permanent_is_creature(died)
            })
            .filter_map(|modifier| {
                modifier["playerId"]
                    .as_str()
                    .zip(integer_value(&modifier["amount"]))
                    .map(|(player_id, amount)| (player_id.to_string(), amount))
            })
            .collect::<Vec<_>>();
        for (player_id, amount) in death_life_gains {
            let _ = self.gain_life(&player_id, amount, None);
        }
    }

    pub(in crate::engine) fn enqueue_life_gained_triggers(&mut self, player_id: &str, amount: i32) {
        self.publish_created_life_gained_triggers(player_id, amount);
        let sources = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.battlefield.iter())
            .filter(|source| {
                self.effective_rules(&source).iter().any(|rule| {
                    triggered_rule_supported(rule)
                        && self.rule_active_for_source(source, rule)
                        && triggered_event_variants(&rule["event"])
                            .iter()
                            .any(|event| value_kind(event) == Some("lifeGained"))
                })
            })
            .cloned()
            .collect::<Vec<_>>();
        for source in sources {
            // Every alternative of a `oneOf` event (`gain or lose life`)
            // is observed by its own kind's publication.
            for rule in self.effective_rules(&source).iter().filter(|rule| {
                triggered_rule_supported(rule)
                    && triggered_event_variants(&rule["event"])
                        .iter()
                        .any(|event| {
                            value_kind(event) == Some("lifeGained")
                                && match value_kind(&event["player"]) {
                                    Some("controllerOf") => source.controller == player_id,
                                    Some("opponentsOf") => source.controller != player_id,
                                    Some("eachPlayer") => true,
                                    _ => false,
                                }
                        })
            }) {
                self.put_triggered_ability_on_stack_with_decisions(
                    &source,
                    rule.clone(),
                    BTreeMap::from([
                        (
                            "triggeringPlayerId".to_string(),
                            Value::String(player_id.to_string()),
                        ),
                        ("lifeGainedAmount".to_string(), Value::from(amount)),
                    ]),
                );
                if self.check_quantity_failure().is_err() {
                    return;
                }
            }
        }
        self.enqueue_graveyard_life_gained_triggers(player_id, amount);
    }

    pub(in crate::engine) fn enqueue_life_lost_triggers(
        &mut self,
        player_id: &str,
        amount: i32,
        first_record: Option<usize>,
        paid: bool,
    ) {
        let sources = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.battlefield.iter())
            .filter(|source| {
                self.effective_rules(&source).iter().any(|rule| {
                    triggered_rule_supported(rule)
                        && self.rule_active_for_source(source, rule)
                        && triggered_event_variants(&rule["event"])
                            .iter()
                            .any(|event| value_kind(event) == Some("lifeLost"))
                })
            })
            .cloned()
            .collect::<Vec<_>>();
        for source in sources {
            let matching_rules = self
                .effective_rules(&source)
                .iter()
                .filter(|rule| {
                    triggered_rule_supported(rule)
                        && triggered_event_variants(&rule["event"])
                            .iter()
                            .any(|event| {
                                value_kind(event) == Some("lifeLost")
                                    && (paid || event["paidOnly"].as_bool() != Some(true))
                                    && self.event_player_reference_matches(
                                        &event["player"],
                                        &source,
                                        player_id,
                                    )
                            })
                })
                .cloned()
                .collect::<Vec<_>>();
            for rule in matching_rules {
                let mut decisions = BTreeMap::from([
                    (
                        "triggeringPlayerId".to_string(),
                        Value::String(player_id.to_string()),
                    ),
                    ("lifeLostAmount".to_string(), Value::from(amount)),
                ]);
                if let Some(first) = first_record {
                    decisions.insert(
                        previous_turn_events::LIFE_LOSS_FIRST_RECORD.to_string(),
                        Value::from(first),
                    );
                }
                self.put_triggered_ability_on_stack_with_decisions(&source, rule, decisions);
                if self.check_quantity_failure().is_err() {
                    return;
                }
            }
        }
    }

    pub(in crate::engine) fn enqueue_ring_tempted_triggers(&mut self, player_id: &str) {
        let observes = |source: &CardInstance, rule: &Value| {
            triggered_event_variants(&rule["event"])
                .iter()
                .any(|event| {
                    value_kind(event) == Some("ringTempted")
                        && self.event_player_reference_matches(&event["player"], source, player_id)
                })
        };
        let mut sources = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.battlefield.iter())
            .map(|source| {
                let rules = self
                    .effective_rules(source)
                    .iter()
                    .filter(|rule| {
                        triggered_rule_supported(rule)
                            && self.rule_active_for_source(source, rule)
                            && observes(source, *rule)
                    })
                    .cloned()
                    .collect::<Vec<_>>();
                (source.clone(), rules)
            })
            .collect::<Vec<_>>();
        // `When the Ring tempts you, return this card from your graveyard`
        // (CR 113.6).
        for (source, rule) in self.card_zone_triggered_rules(&observes) {
            sources.push((source, vec![rule]));
        }
        for (source, matching_rules) in sources {
            for rule in matching_rules {
                self.put_triggered_ability_on_stack_with_decisions(
                    &source,
                    rule,
                    BTreeMap::from([(
                        "triggeringPlayerId".to_string(),
                        Value::String(player_id.to_string()),
                    )]),
                );
                if self.check_quantity_failure().is_err() {
                    return;
                }
            }
        }
    }

    pub(in crate::engine) fn enqueue_class_level_triggers(
        &mut self,
        source: &CardInstance,
        level: i32,
    ) {
        let decisions = BTreeMap::from([(
            "classLevel".to_string(),
            Value::Number(serde_json::Number::from(level)),
        )]);
        let rules = self
            .effective_rules(&source)
            .iter()
            .filter(|rule| {
                triggered_rule_supported(rule)
                    && value_kind(&rule["event"]) == Some("classLeveled")
                    && integer_value(&rule["event"]["level"]).is_none_or(|value| value == level)
            })
            .cloned()
            .collect::<Vec<_>>();
        for rule in rules {
            self.put_triggered_ability_on_stack_with_decisions(source, rule, decisions.clone());
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    pub(in crate::engine) fn enqueue_token_created_triggers(
        &mut self,
        controller_id: &str,
        token: &CardInstance,
    ) {
        let sources = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.battlefield.iter().cloned())
            .collect::<Vec<_>>();
        let decisions = BTreeMap::from([(
            "triggeringPermanentId".to_string(),
            Value::String(token.instance_id.clone()),
        )]);
        for source in sources {
            if source.controller != controller_id {
                continue;
            }
            let rules = self
                .effective_rules(&source)
                .iter()
                .filter(|rule| {
                    triggered_rule_supported(rule)
                        && self.battlefield_observer_rule_active(&source, rule)
                        && triggered_event_variants(&rule["event"])
                            .iter()
                            .any(|event| {
                                matches!(
                                    value_kind(event),
                                    Some("tokenCreated" | "tokenCreatedOrSacrificed")
                                ) && event.get("where").is_none_or(|where_filter| {
                                    self.permanent_state_matches(token, where_filter)
                                })
                            })
                })
                .cloned()
                .collect::<Vec<_>>();
            for rule in rules {
                self.put_triggered_ability_on_stack_with_decisions(
                    &source,
                    rule,
                    decisions.clone(),
                );
                if self.check_quantity_failure().is_err() {
                    return;
                }
            }
        }
    }

    pub(in crate::engine) fn enqueue_mana_ability_activated_triggers(
        &mut self,
        mana_source: &CardInstance,
        produced_mana: &[String],
        tapped: bool,
    ) {
        // CR 106.12a: tapped for mana, by a {T} cost, and some made.
        let tapped_for_mana = tapped && !produced_mana.is_empty();
        // CR 605.4a: a triggered mana ability added its mana already.
        let resolved = self.mana_triggers_resolved_at_once(mana_source, produced_mana);
        // Permanents with their rules, then the cards in a graveyard or the
        // command zone with the rules that function there (`Whenever a
        // player taps a land for mana` on a plane, CR 113.6).
        let mut trigger_sources = self.sharing_static_modifiers(|engine| {
            engine
                .state
                .players
                .iter()
                .filter(|player| !player.has_lost)
                .flat_map(|player| player.battlefield.iter())
                .map(|source| {
                    let rules = engine
                        .effective_rules(source)
                        .iter()
                        .filter(|rule| engine.rule_active_for_source(source, rule))
                        .cloned()
                        .collect::<Vec<_>>();
                    (source.clone(), rules)
                })
                .collect::<Vec<_>>()
        });
        trigger_sources.extend(self.card_zone_observer_rules());
        let decisions = BTreeMap::from([
            (
                "triggeringPermanentId".to_string(),
                Value::String(mana_source.instance_id.clone()),
            ),
            (
                "triggeringPermanentController".to_string(),
                Value::String(mana_source.controller.clone()),
            ),
            (
                "triggeringPlayerId".to_string(),
                Value::String(mana_source.controller.clone()),
            ),
            ("manaProduced".to_string(), json!(produced_mana)),
        ]);
        for (trigger_source, source_rules) in trigger_sources {
            let rules = source_rules
                .iter()
                .filter(|rule| {
                    triggered_rule_supported(rule)
                        && !resolved
                            .iter()
                            .any(|(id, done)| *id == trigger_source.instance_id && done == *rule)
                        && triggered_event_variants(&rule["event"])
                            .iter()
                            .any(|event| match value_kind(event) {
                                Some("manaAbilityActivated") => {
                                    trigger_source.instance_id == mana_source.instance_id
                                }
                                Some("controlledPermanentManaAbilityActivated") => {
                                    tapped_for_mana
                                        && self.tapped_for_mana_observed(
                                            event,
                                            &trigger_source,
                                            mana_source,
                                        )
                                }
                                // CR 605.3a: only an observer of every
                                // activated ability sees a mana ability
                                // (`an ability of a creature`); `that isn't
                                // a mana ability`, a loyalty or a labelled
                                // ability never is one. The activating
                                // player is the mana source's controller.
                                Some("abilityActivated") => {
                                    event["includesManaAbilities"].as_bool() == Some(true)
                                        && event["loyaltyOnly"].as_bool() != Some(true)
                                        && event.get("abilityClass").is_none()
                                        && player_event_matchers::activation_player_observed(
                                            event,
                                            &trigger_source,
                                            &mana_source.controller,
                                        )
                                        && matches_card_filter(
                                            &mana_source.definition,
                                            &event["where"],
                                        )
                                }
                                _ => false,
                            })
                })
                .cloned()
                .collect::<Vec<_>>();
            for rule in rules {
                self.put_triggered_ability_on_stack_with_decisions(
                    &trigger_source,
                    rule,
                    decisions.clone(),
                );
                if self.check_quantity_failure().is_err() {
                    return;
                }
            }
        }
        if tapped_for_mana {
            self.publish_created_mana_ability_triggers(mana_source, &decisions, &resolved);
        }
    }
}
