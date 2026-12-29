//! Combat triggers: declared attackers and damage to players.

use super::super::*;

impl GameEngine {
    /// CR 509.1h, 509.3c: created triggers observing an attacker becoming
    /// blocked (`whenever that creature becomes blocked`), bound to the
    /// attacker and its defending player as the printed observers are. A
    /// trigger observing one attacker triggers once per combat however many
    /// creatures block it.
    pub(in crate::engine) fn publish_created_attacker_blocked_triggers(
        &mut self,
        record: &event_model::CombatEventRecord,
    ) -> Result<(), EngineError> {
        let group = event_model::PublicationGroup::AttackerBlocked;
        let triggers = self.take_created_triggers(|engine, observer, rule| {
            engine.rule_matches_combat_record(rule, group, record, observer)
        });
        for (source, rule) in triggers {
            let claim = format!("{}#{}", source.instance_id, record.attacker);
            if self.aggregated_trigger_already_claimed(&claim, &rule) {
                continue;
            }
            let mut decisions = BTreeMap::from([
                (
                    "triggeringPermanentId".to_string(),
                    Value::String(record.attacker.clone()),
                ),
                (
                    "triggeringPlayerId".to_string(),
                    Value::String(record.defending_player.clone()),
                ),
            ]);
            self.bind_generic_block_counterparts(&rule, group, record, &mut decisions);
            self.publish_triggered_ability(
                &source,
                rule,
                decisions,
                None,
                trigger_multiplicity::CapturedOccurrence::Live,
                trigger_multiplicity::TriggerOrigin::Delayed,
            );
            self.check_quantity_failure()?;
        }
        Ok(())
    }

    pub(in crate::engine) fn enqueue_damage_to_opponent_triggers(
        &mut self,
        source_controller: &str,
        damaged_player_id: &str,
        amount: i32,
        source_id: &str,
        combat: bool,
    ) {
        self.enqueue_player_damage_observers(
            source_controller,
            source_id,
            combat,
            &[player_damage_batch::PlayerDamageRecord {
                player_id: damaged_player_id.into(),
                amount,
                // Observers read neither field; the damage record has both.
                infect: false,
                life_lost: 0,
            }],
            None,
        );
    }

    pub(in crate::engine) fn enqueue_declared_attacker_triggers(
        &mut self,
        attacker_ids: &[String],
    ) {
        self.enqueue_myriad_triggers(attacker_ids);
        let mut triggers = Vec::new();
        // One typed record per declared attacker (event_model).
        let attack_records = self.attack_records(attacker_ids);
        let attacking_controllers = attacker_ids
            .iter()
            .filter_map(|attacker_id| self.permanent_position(attacker_id))
            .map(|(player_index, card_index)| {
                self.state.players[player_index].battlefield[card_index]
                    .controller
                    .clone()
            })
            .collect::<BTreeSet<_>>();
        let opponent_attack_triggers = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| value_kind(modifier) == Some("delayedOpponentAttackTrigger"))
            .cloned()
            .collect::<Vec<_>>();
        for modifier in opponent_attack_triggers {
            let controller_id = modifier["controllerId"].as_str().unwrap_or_default();
            let matching_attackers = self
                .state
                .combat
                .attackers
                .iter()
                .filter(|assignment| attacker_ids.contains(&assignment.attacker_id))
                .filter(|assignment| assignment.defending_player_id != controller_id)
                .map(|assignment| Value::String(assignment.attacker_id.clone()))
                .collect::<Vec<_>>();
            if matching_attackers.is_empty() {
                continue;
            }
            let Some(source) = modifier
                .get("sourceCard")
                .cloned()
                .and_then(|source| serde_json::from_value::<CardInstance>(source).ok())
            else {
                continue;
            };
            self.put_triggered_ability_on_stack_with_origin(
                &source,
                json!({
                    "kind": "triggeredAbility",
                    "source": { "kind": "self" },
                    "effects": modifier["effects"],
                }),
                BTreeMap::from([(
                    "triggeringAttackerIds".to_string(),
                    Value::Array(matching_attackers),
                )]),
                trigger_multiplicity::TriggerOrigin::Delayed,
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
            if let Some(last) = self.state.stack.last_mut() {
                last.controller = controller_id.to_string();
            }
        }
        let protected_delayed_triggers = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("delayedTriggeredAbility")
                    && matches!(
                        value_kind(&modifier["event"]),
                        Some("permanentAttacks" | "permanentAttacksProtectedPlayerOrPlaneswalker")
                    )
            })
            .cloned()
            .collect::<Vec<_>>();
        for modifier in protected_delayed_triggers {
            let Some(source) = modifier
                .get("sourceCard")
                .cloned()
                .and_then(|source| serde_json::from_value::<CardInstance>(source).ok())
            else {
                continue;
            };
            let controller_id = modifier["controllerId"]
                .as_str()
                .unwrap_or(source.controller.as_str())
                .to_string();
            let matching_attackers = self
                .state
                .combat
                .attackers
                .iter()
                .filter(|assignment| attacker_ids.contains(&assignment.attacker_id))
                .filter(|assignment| {
                    if value_kind(&modifier["event"]) == Some("permanentAttacks") {
                        let Some((player_index, card_index)) =
                            self.permanent_position(&assignment.attacker_id)
                        else {
                            return false;
                        };
                        let attacker = &self.state.players[player_index].battlefield[card_index];
                        self.permanent_matches_effective_filter(
                            attacker,
                            &modifier["event"]["attacker"],
                        ) && self.attack_defender_matches_predicate(
                            &modifier["event"]["defender"],
                            &assignment.defender,
                        )
                    } else {
                        modifier["event"]["protectedPlayerId"].as_str().is_some_and(
                            |protected_player_id| {
                                assignment.defending_player_id == protected_player_id
                            },
                        )
                    }
                })
                .map(|assignment| assignment.attacker_id.clone())
                .collect::<Vec<_>>();
            for attacker_id in matching_attackers {
                self.put_triggered_ability_on_stack_with_origin(
                    &source,
                    json!({
                        "kind": "triggeredAbility",
                        "source": { "kind": "self" },
                        "effects": modifier["effects"],
                    }),
                    BTreeMap::from([(
                        "triggeringPermanentId".to_string(),
                        Value::String(attacker_id),
                    )]),
                    trigger_multiplicity::TriggerOrigin::Delayed,
                );
                if self.check_quantity_failure().is_err() {
                    return;
                }
                if let Some(last) = self.state.stack.last_mut() {
                    last.controller = controller_id.clone();
                }
            }
        }
        let delayed_triggers = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("delayedAttackTrigger")
                    && modifier["playerId"]
                        .as_str()
                        .is_some_and(|player_id| attacking_controllers.contains(player_id))
            })
            .filter_map(|modifier| {
                let source = modifier
                    .get("sourceCard")
                    .cloned()
                    .and_then(|source| serde_json::from_value::<CardInstance>(source).ok())
                    .or_else(|| {
                        modifier["sourceCardInstanceId"]
                            .as_str()
                            .and_then(|source_id| self.permanent_position(source_id))
                            .map(|(player_index, card_index)| {
                                self.state.players[player_index].battlefield[card_index].clone()
                            })
                    })?;
                let mut rule = json!({
                    "kind": "triggeredAbility",
                    "source": { "kind": "self" },
                    "event": {
                        "kind": "declaredAttackers",
                        "player": modifier["playerId"],
                    },
                    "effects": modifier["effects"],
                });
                if let Some(declaration) = modifier.get("declaration") {
                    rule["declaration"] = declaration.clone();
                }
                Some((source, rule, trigger_multiplicity::TriggerOrigin::Delayed))
            })
            .collect::<Vec<_>>();
        triggers.extend(delayed_triggers);
        for attacker_id in attacker_ids {
            let Some((player_index, card_index)) = self.permanent_position(attacker_id) else {
                continue;
            };
            let source = self.state.players[player_index].battlefield[card_index].clone();
            if self.ring_bearer_level(&source) >= 2 {
                triggers.push((
                    source.clone(),
                    json!({
                        "kind": "triggeredAbility",
                        "source": { "kind": "self" },
                        "event": { "kind": "declaredAttacker", "object": { "kind": "self" } },
                        "effects": [
                            {
                                "kind": "drawCards",
                                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                                "count": { "kind": "integer", "value": 1 },
                            },
                            {
                                "kind": "discardCards",
                                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                                "count": { "kind": "integer", "value": 1 },
                            },
                        ],
                    }),
                    trigger_multiplicity::TriggerOrigin::Emblem,
                ));
            }
            if let Some(quantity) = self
                .effective_rules(&source)
                .iter()
                .filter(|rule| {
                    rule["temporaryUntilTurn"]
                        .as_u64()
                        .is_none_or(|turn| turn >= u64::from(self.state.turn_number))
                })
                .find_map(|rule| {
                    let abilities = match value_kind(rule) {
                        Some("keywordAbility") => vec![&rule["ability"]],
                        Some("keywordAbilityGroup") => {
                            rule["abilities"].as_array()?.iter().collect()
                        }
                        _ => return None,
                    };
                    abilities.into_iter().find_map(|ability| {
                        (value_kind(ability) == Some("annihilator"))
                            .then(|| integer_value(&ability["quantity"]))
                            .flatten()
                    })
                })
            {
                triggers.push((
                    source.clone(),
                    json!({
                        "kind": "triggeredAbility",
                        "source": { "kind": "self" },
                        "event": {
                            "kind": "declaredAttacker",
                            "object": { "kind": "self" },
                        },
                        "effects": [{
                            "kind": "sacrificePermanents",
                            "player": { "kind": "triggeringPlayer" },
                            "where": Value::Null,
                            "count": { "kind": "integer", "value": quantity },
                        }],
                    }),
                    trigger_multiplicity::TriggerOrigin::ObjectAbility,
                ));
            }
            let record = attack_records
                .iter()
                .find(|record| record.attacker == *attacker_id);
            for rule in self.effective_rules(&source).iter().filter(|rule| {
                triggered_rule_supported(rule)
                    && record.is_some_and(|record| {
                        self.rule_matches_combat_record(
                            rule,
                            event_model::PublicationGroup::AttackSource,
                            record,
                            &source,
                        )
                    })
                    && rule.get("condition").is_none_or(|condition| {
                        self.condition_value_with_source(
                            condition,
                            &source.controller,
                            &BTreeMap::new(),
                            Some(&source),
                        )
                    })
            }) {
                triggers.push((
                    source.clone(),
                    rule.clone(),
                    trigger_multiplicity::TriggerOrigin::ObjectAbility,
                ));
            }
        }
        let battlefield_sources = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.battlefield.iter().cloned())
            .collect::<Vec<_>>();
        // Observers of each attacker: permanents, and the cards in a
        // graveyard or the command zone whose rules function there (CR
        // 113.6), with the same attack matcher.
        let observes_attack = |rule: &Value| {
            triggered_rule_supported(rule)
                && event_model::rule_combat_patterns(rule)
                    .iter()
                    .any(|pattern| pattern.group == event_model::PublicationGroup::AttackControlled)
        };
        let mut attack_observers = battlefield_sources
            .iter()
            .map(|source| {
                let rules = self
                    .effective_rules(source)
                    .iter()
                    .filter(|rule| observes_attack(*rule))
                    .cloned()
                    .collect::<Vec<_>>();
                (source.clone(), rules)
            })
            .collect::<Vec<_>>();
        attack_observers.extend(self.card_zone_observer_rules().into_iter().map(
            |(source, rules)| {
                let rules = rules
                    .into_iter()
                    .filter(|rule| observes_attack(rule))
                    .collect::<Vec<_>>();
                (source, rules)
            },
        ));
        for (source, rules) in &attack_observers {
            for rule in rules.iter().cloned() {
                let matching_attackers = attack_records
                    .iter()
                    .filter(|record| {
                        self.rule_matches_combat_record(
                            &rule,
                            event_model::PublicationGroup::AttackControlled,
                            record,
                            source,
                        )
                    })
                    .filter_map(|record| {
                        self.combat_attacker_instance(&record.attacker)
                            .map(|attacker| (attacker, record.defending_player.clone()))
                    })
                    .collect::<Vec<_>>();
                // A generic pattern names the defending player (CR 506.2);
                // the historical kind keeps the attacker's controller.
                let generic = event_model::rule_combat_patterns(&rule)
                    .iter()
                    .any(|pattern| {
                        pattern.generic
                            && pattern.group == event_model::PublicationGroup::AttackControlled
                    });
                for (attacker, defending_player) in matching_attackers {
                    self.put_triggered_ability_on_stack_with_decisions(
                        source,
                        rule.clone(),
                        BTreeMap::from([
                            (
                                "triggeringPermanentId".to_string(),
                                Value::String(attacker.instance_id),
                            ),
                            (
                                "triggeringPlayerId".to_string(),
                                Value::String(if generic {
                                    defending_player
                                } else {
                                    attacker.controller
                                }),
                            ),
                        ]),
                    );
                    if self.check_quantity_failure().is_err() {
                        return;
                    }
                }
            }
        }
        if let [attacker_id] = attacker_ids {
            let attacker_controller =
                self.permanent_position(attacker_id)
                    .map(|(player_index, card_index)| {
                        self.state.players[player_index].battlefield[card_index]
                            .controller
                            .clone()
                    });
            if let Some(attacker_controller) = attacker_controller {
                let exalted_sources = battlefield_sources
                    .iter()
                    .filter(|source| {
                        source.controller == attacker_controller
                            && self.permanent_has_keyword(source, "exalted")
                    })
                    .cloned()
                    .collect::<Vec<_>>();
                for source in exalted_sources {
                    self.put_triggered_ability_on_stack_with_decisions(
                        &source,
                        json!({
                            "kind": "triggeredAbility",
                            "source": { "kind": "self" },
                            "event": {
                                "kind": "declaredAttacker",
                                "object": { "kind": "self" },
                            },
                            "effects": [{
                                "kind": "modifyPowerToughness",
                                "object": { "kind": "triggeringPermanent" },
                                "power": { "kind": "integer", "value": 1 },
                                "toughness": { "kind": "integer", "value": 1 },
                                "duration": { "kind": "untilEndOfCurrentTurn" },
                            }],
                        }),
                        BTreeMap::from([(
                            "triggeringPermanentId".to_string(),
                            Value::String(attacker_id.clone()),
                        )]),
                    );
                    if self.check_quantity_failure().is_err() {
                        return;
                    }
                }
            }
        }
        for source in battlefield_sources {
            for rule in self.effective_rules(&source).iter().filter(|rule| {
                triggered_rule_supported(rule)
                    && (attack_records.iter().any(|record| {
                        self.rule_matches_combat_record(
                            rule,
                            event_model::PublicationGroup::AttackAttached,
                            record,
                            &source,
                        )
                    }) || triggered_event_variants(&rule["event"])
                        .iter()
                        .any(|event| match value_kind(event) {
                            Some("attackDeclaredWithSourceOrCommander") => {
                                attacker_ids.contains(&source.instance_id)
                                    || attacker_ids.iter().any(|attacker_id| {
                                        self.permanent_position(attacker_id).is_some_and(
                                            |(player_index, card_index)| {
                                                let attacker = &self.state.players[player_index]
                                                    .battlefield[card_index];
                                                attacker.controller == source.controller
                                                    && is_commander_definition(&attacker.definition)
                                            },
                                        )
                                    })
                            }
                            Some("controlledCreaturesAttacked") => {
                                self.attack_batch_observed(event, &source, attacker_ids)
                            }
                            _ => false,
                        }))
            }) {
                if !triggers
                    .iter()
                    .any(|(candidate_source, candidate_rule, candidate_origin)| {
                        *candidate_origin == trigger_multiplicity::TriggerOrigin::ObjectAbility
                            && candidate_source.instance_id == source.instance_id
                            && candidate_rule == rule
                    })
                {
                    triggers.push((
                        source.clone(),
                        rule.clone(),
                        trigger_multiplicity::TriggerOrigin::ObjectAbility,
                    ));
                }
            }
        }
        triggers.extend(self.graveyard_attack_batch_triggers(attacker_ids));
        for (source, rule, origin) in triggers {
            let triggering_attacker = attacker_ids
                .iter()
                .find(|attacker_id| **attacker_id == source.instance_id)
                .or_else(|| {
                    source
                        .attached_to
                        .as_ref()
                        .filter(|attached_to| attacker_ids.contains(attached_to))
                })
                .or_else(|| attacker_ids.first())
                .cloned();
            let mut decisions = triggering_attacker
                .map(|attacker_id| {
                    let mut decisions = BTreeMap::from([(
                        "triggeringPermanentId".to_string(),
                        Value::String(attacker_id.clone()),
                    )]);
                    if let Some(defending_player_id) = self
                        .state
                        .combat
                        .attackers
                        .iter()
                        .find(|assignment| assignment.attacker_id == attacker_id)
                        .map(|assignment| assignment.defending_player_id.clone())
                    {
                        decisions.insert(
                            "triggeringPlayerId".to_string(),
                            Value::String(defending_player_id),
                        );
                    }
                    decisions
                })
                .unwrap_or_default();
            self.bind_attack_batch_count(&rule, &source, attacker_ids, &mut decisions);
            self.put_triggered_ability_on_stack_with_origin(&source, rule, decisions, origin);
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
        self.publish_attackers_attacked_player(attacker_ids);
        self.publish_created_attack_triggers(&attack_records);
    }

    pub(in crate::engine) fn enqueue_controlled_combat_damage_draw_triggers(
        &mut self,
        source_id: &str,
        amount: i32,
    ) {
        let Some((source_player, source_index)) = self.permanent_position(source_id) else {
            return;
        };
        let damage_source = self.state.players[source_player].battlefield[source_index].clone();
        let modifiers = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("controlledCombatDamageDrawUntilEndOfTurn")
                    && modifier["playerId"].as_str() == Some(damage_source.controller.as_str())
                    && modifier["permanentId"].as_str().is_none_or(|permanent_id| {
                        permanent_id == damage_source.instance_id.as_str()
                    })
                    && modifier["cardName"].as_str().is_none_or(|name| {
                        name.eq_ignore_ascii_case(&damage_source.definition.name)
                    })
                    && modifier["expiresAfterTurn"].as_u64()
                        == Some(u64::from(self.state.turn_number))
            })
            .filter_map(|modifier| {
                let count = integer_value(&modifier["count"]).filter(|count| *count > 0)?;
                Some((
                    serde_json::from_value::<CardInstance>(modifier["sourceCard"].clone()).ok()?,
                    if modifier["useDamageAmount"].as_bool() == Some(true) {
                        amount.max(0)
                    } else {
                        count
                    },
                ))
            })
            .collect::<Vec<_>>();
        for (source, count) in modifiers {
            self.put_triggered_ability_on_stack_with_origin(
                &source,
                json!({
                    "kind": "triggeredAbility",
                    "source": { "kind": "self" },
                    "effects": [{
                        "kind": "drawCards",
                        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                        "count": { "kind": "integer", "value": count },
                    }],
                }),
                BTreeMap::from([(
                    "triggeringPermanentId".to_string(),
                    Value::String(source_id.to_string()),
                )]),
                trigger_multiplicity::TriggerOrigin::Unproven,
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    pub(in crate::engine) fn enqueue_combat_damage_to_player_triggers(
        &mut self,
        source_id: &str,
        player_id: &str,
        amount: i32,
    ) {
        let Some((source_player, source_index)) = self.permanent_position(source_id) else {
            return;
        };
        let damage_source = self.state.players[source_player].battlefield[source_index].clone();
        // Permanents with their rules, then the cards in a graveyard or the
        // command zone with the rules that function there (CR 113.6).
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
                    .cloned()
                    .collect::<Vec<_>>();
                (source.clone(), rules)
            })
            .collect::<Vec<_>>();
        sources.extend(self.card_zone_observer_rules());
        let decisions = BTreeMap::from([
            (
                "triggeringPlayerId".to_string(),
                Value::String(player_id.to_string()),
            ),
            (
                "triggeringPermanentId".to_string(),
                Value::String(source_id.to_string()),
            ),
            ("damageAmount".to_string(), Value::from(amount)),
        ]);
        if self.ring_bearer_level(&damage_source) >= 4 {
            self.put_triggered_ability_on_stack_with_origin(
                &damage_source,
                json!({
                    "kind": "triggeredAbility",
                    "source": { "kind": "self" },
                    "event": { "kind": "combatDamageToPlayer", "source": { "kind": "self" } },
                    "effects": [{
                        "kind": "loseLife",
                        "player": {
                            "kind": "opponentsOf",
                            "player": { "kind": "abilityController" },
                        },
                        "amount": { "kind": "integer", "value": 3 },
                    }],
                }),
                decisions.clone(),
                trigger_multiplicity::TriggerOrigin::Emblem,
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
        let delayed = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("delayedCombatDamageTrigger")
                    && modifier["permanentId"].as_str() == Some(source_id)
                    && modifier["expiresAfterCombatTurn"].as_u64()
                        == Some(u64::from(self.state.turn_number))
            })
            .filter_map(|modifier| {
                let source =
                    serde_json::from_value::<CardInstance>(modifier["sourceCard"].clone()).ok()?;
                Some((source, modifier["effects"].clone()))
            })
            .collect::<Vec<_>>();
        for (source, effects) in delayed {
            self.put_triggered_ability_on_stack_with_origin(
                &source,
                json!({ "kind": "triggeredAbility", "source": { "kind": "self" }, "effects": effects }),
                decisions.clone(), trigger_multiplicity::TriggerOrigin::Delayed,
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
        self.state.rule_modifiers.retain(|modifier| {
            !(value_kind(modifier) == Some("delayedCombatDamageTrigger")
                && modifier["permanentId"].as_str() == Some(source_id)
                && modifier["expiresAfterCombatTurn"].as_u64()
                    == Some(u64::from(self.state.turn_number)))
        });
        self.publish_encoded_triggers(&damage_source, &decisions);
        if self.check_quantity_failure().is_err() {
            return;
        }
        // One typed record of the damage family (damage_events).
        let record = damage_events::DamageEventRecord {
            source: source_id.to_string(),
            source_controller: Some(damage_source.controller.clone()),
            recipient: damage_events::DamageRecipientRecord::Player(player_id.to_string()),
            amount,
            combat: true,
            batch: None,
        };
        self.publish_created_damage_triggers(
            damage_events::DamageGroup::CombatToPlayer,
            &record,
            &decisions,
        );
        self.publish_created_controlled_combat_damage_triggers(
            &damage_source,
            player_id,
            &decisions,
        );
        for (source, source_rules) in sources {
            let rules = source_rules
                .iter()
                .filter(|rule| {
                    triggered_rule_supported(rule)
                        && (self
                            .rule_matches_damage_record(
                                rule,
                                damage_events::DamageGroup::CombatToPlayer,
                                &record,
                                &source,
                            )
                            .is_some()
                            || triggered_event_variants(&rule["event"])
                                .into_iter()
                                .any(|event| match value_kind(event) {
                                    Some("controlledCreaturesCombatDamageToPlayer") => {
                                        source.controller == damage_source.controller
                                            && event.get("where").is_none_or(|where_filter| {
                                                self.permanent_matches_effective_filter(
                                                    &damage_source,
                                                    where_filter,
                                                )
                                            })
                                    }
                                    Some("combatDamageReceived") => {
                                        source.controller == player_id
                                            && event.get("where").is_none_or(|where_filter| {
                                                self.permanent_matches_effective_filter(
                                                    &damage_source,
                                                    where_filter,
                                                )
                                            })
                                    }
                                    _ => false,
                                }))
                })
                .cloned()
                .collect::<Vec<_>>();
            for rule in rules {
                let received_damage_trigger = triggered_event_variants(&rule["event"])
                    .iter()
                    .any(|event| value_kind(event) == Some("combatDamageReceived"));
                if received_damage_trigger {
                    if let Some(pending) = self.state.stack.iter_mut().find(|object| {
                        object.card.instance_id == source.instance_id
                            && object.ability_rule.as_ref() == Some(&rule)
                            && object.decisions["triggeringPlayerId"].as_str() == Some(player_id)
                    }) {
                        let mut source_ids = pending.decisions["combatDamageSourceIds"]
                            .as_array()
                            .cloned()
                            .unwrap_or_default();
                        if !source_ids.iter().any(|id| id.as_str() == Some(source_id)) {
                            source_ids.push(Value::String(source_id.to_string()));
                        }
                        pending.decisions.insert(
                            "combatDamageSourceIds".to_string(),
                            Value::Array(source_ids),
                        );
                        // `those creatures` (CR 510.2, 603.2c).
                        crate::engine::effect_domains::event_object_set::append_event_object_set_member(
                            &mut pending.decisions,
                            source_id,
                            None,
                        );
                    } else {
                        let mut received_decisions = decisions.clone();
                        received_decisions
                            .insert("combatDamageSourceIds".to_string(), json!([source_id]));
                        crate::engine::effect_domains::event_object_set::append_event_object_set_member(
                            &mut received_decisions,
                            source_id,
                            None,
                        );
                        self.put_triggered_ability_on_stack_with_decisions(
                            &source,
                            rule,
                            received_decisions,
                        );
                        if self.check_quantity_failure().is_err() {
                            return;
                        }
                    }
                    continue;
                }
                let grouped_trigger =
                    triggered_event_variants(&rule["event"])
                        .iter()
                        .any(|event| {
                            value_kind(event) == Some("controlledCreaturesCombatDamageToPlayer")
                        });
                let mut grouped_trigger_already_pending = false;
                if grouped_trigger {
                    // The grouped sources join the pending trigger as its
                    // recorded set (`those creatures`, CR 510.2, 603.2c).
                    for pending in self.state.stack.iter_mut().filter(|object| {
                        object.card.instance_id == source.instance_id
                            && object.ability_rule.as_ref() == Some(&rule)
                            && object.decisions["triggeringPlayerId"].as_str() == Some(player_id)
                    }) {
                        crate::engine::effect_domains::event_object_set::append_event_object_set_member(
                            &mut pending.decisions,
                            source_id,
                            None,
                        );
                        grouped_trigger_already_pending = true;
                    }
                }
                if !grouped_trigger_already_pending {
                    let mut grouped_decisions = decisions.clone();
                    if grouped_trigger {
                        crate::engine::effect_domains::event_object_set::append_event_object_set_member(
                            &mut grouped_decisions,
                            source_id,
                            None,
                        );
                    }
                    self.put_triggered_ability_on_stack_with_decisions(
                        &source,
                        rule,
                        grouped_decisions,
                    );
                    if self.check_quantity_failure().is_err() {
                        return;
                    }
                }
            }
        }
        let defender_is_monarch = self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("monarch")
                && modifier["playerId"].as_str() == Some(player_id)
        });
        if amount > 0 && defender_is_monarch && damage_source.controller != player_id {
            self.become_monarch(&damage_source.controller);
        }
        self.enqueue_initiative_combat_damage(player_id, &damage_source.controller, amount);
    }
}
