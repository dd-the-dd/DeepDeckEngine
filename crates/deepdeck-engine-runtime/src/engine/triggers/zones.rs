//! Triggers on cards entering and leaving graveyards and permanents leaving
//! the battlefield.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn enqueue_card_discarded_triggers(
        &mut self,
        discarding_player_id: &str,
    ) {
        self.enqueue_madness_trigger(discarding_player_id);
        let discarded_id = self
            .state
            .events
            .iter()
            .rev()
            .find(|event| {
                event.kind == "cardDiscarded"
                    && event.player_id.as_deref() == Some(discarding_player_id)
            })
            .and_then(|event| event.card_instance_id.clone());
        let discarded_card = discarded_id
            .as_deref()
            .and_then(|instance_id| self.card_after_player_action(instance_id));
        let sources = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.battlefield.iter().cloned())
            .collect::<Vec<_>>();
        for source in sources {
            let rules = self
                .effective_rules(&source)
                .iter()
                .filter(|rule| {
                    triggered_rule_supported(rule)
                        && self.rule_active_for_source(&source, rule)
                        && triggered_event_variants(&rule["event"])
                            .iter()
                            .any(|event| {
                                (value_kind(event) == Some("playerDiscardedCard")
                                    && self.player_card_action_matches(
                                        event,
                                        &source,
                                        discarding_player_id,
                                        discarded_card.as_ref(),
                                    ))
                                    || (value_kind(event) == Some("opponentDiscardedCard")
                                        && source.controller != discarding_player_id)
                            })
                })
                .cloned()
                .collect::<Vec<_>>();
            for rule in rules {
                let mut decisions = BTreeMap::from([(
                    "triggeringPlayerId".to_string(),
                    Value::String(discarding_player_id.to_string()),
                )]);
                if let Some(instance_id) = &discarded_id {
                    decisions.insert(
                        "discardedCardInstanceId".to_string(),
                        Value::String(instance_id.clone()),
                    );
                    // The discarded card as the event's card (`exile that
                    // card from your graveyard`): `capture_event_object`
                    // records the zone and incarnation it was put into, so
                    // `triggeringCard` finds it only while it stays there
                    // (CR 400.7).
                    decisions.insert(
                        "triggeringPermanentId".to_string(),
                        Value::String(instance_id.clone()),
                    );
                }
                self.put_triggered_ability_on_stack_with_decisions(&source, rule, decisions);
                if self.check_quantity_failure().is_err() {
                    return;
                }
            }
        }
        if let Some(instance_id) = &discarded_id {
            self.observe_discard_for_batch(discarding_player_id, instance_id);
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
        let discarded = self
            .state
            .events
            .iter()
            .rev()
            .find(|event| {
                event.kind == "cardDiscarded"
                    && event.player_id.as_deref() == Some(discarding_player_id)
            })
            .and_then(|event| event.card_instance_id.as_deref())
            .and_then(|instance_id| {
                self.player_index(discarding_player_id)
                    .ok()
                    .and_then(|player_index| {
                        self.state.players[player_index]
                            .graveyard
                            .iter()
                            .find(|card| card.instance_id == instance_id)
                            .cloned()
                    })
            });
        if let Some(discarded) = discarded {
            if !self.enqueue_self_discard_triggers(&discarded, discarding_player_id) {
                return;
            }
            self.enqueue_cards_entered_graveyard_triggers_from(
                discarding_player_id,
                std::slice::from_ref(&discarded),
                "hand",
            );
        } else {
            self.enqueue_opponent_card_entered_graveyard_triggers(discarding_player_id, &[]);
        }
    }

    fn enqueue_opponent_card_entered_graveyard_triggers(
        &mut self,
        player_id: &str,
        cards: &[CardInstance],
    ) {
        let sources = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.battlefield.iter())
            .filter(|source| source.controller != player_id)
            .cloned()
            .collect::<Vec<_>>();
        let mut triggers = Vec::new();
        for source in sources {
            for rule in self.effective_rules(&source).iter() {
                if !triggered_rule_supported(rule) {
                    continue;
                }
                let events = triggered_event_variants(&rule["event"])
                    .into_iter()
                    .filter(|event| value_kind(event) == Some("opponentCardEnteredGraveyard"))
                    .collect::<Vec<_>>();
                if events.is_empty() {
                    continue;
                }
                if cards.is_empty() {
                    if events.iter().any(|event| event.get("where").is_none()) {
                        triggers.push((source.clone(), rule.clone(), None));
                    }
                    continue;
                }
                for card in cards {
                    if events.iter().any(|event| {
                        event
                            .get("where")
                            .is_none_or(|filter| matches_card_filter(&card.definition, filter))
                    }) {
                        triggers.push((
                            source.clone(),
                            rule.clone(),
                            Some(card.instance_id.clone()),
                        ));
                    }
                }
            }
        }
        for (source, rule, triggering_card_id) in triggers {
            let mut decisions = BTreeMap::from([(
                "triggeringPlayerId".to_string(),
                Value::String(player_id.to_string()),
            )]);
            if let Some(card_id) = triggering_card_id {
                decisions.insert(
                    "triggeringCardIds".to_string(),
                    Value::Array(vec![Value::String(card_id)]),
                );
            }
            self.put_triggered_ability_on_stack_with_decisions(&source, rule, decisions);
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    pub(in crate::engine) fn enqueue_cards_entered_graveyard_triggers(
        &mut self,
        player_id: &str,
        cards: &[CardInstance],
    ) {
        self.enqueue_cards_entered_graveyard_triggers_with_record(player_id, cards, true, None);
    }

    /// Cards entering a graveyard from a known zone (CR 400.1): the arrival
    /// records carry their origin for `from your library`-style patterns.
    pub(in crate::engine) fn enqueue_cards_entered_graveyard_triggers_from(
        &mut self,
        player_id: &str,
        cards: &[CardInstance],
        from: &'static str,
    ) {
        self.enqueue_cards_entered_graveyard_triggers_with_record(
            player_id,
            cards,
            true,
            Some(from),
        );
    }

    /// Records one batched graveyard arrival with its origin zone when the
    /// recorder knows it. The per-card departure, mill and discard records
    /// precede it; zone-history readers classify the batch by its origin.
    pub(in crate::engine) fn record_cards_entered_graveyard_event(
        &mut self,
        player_id: &str,
        cards: &[CardInstance],
        from: Option<&'static str>,
    ) {
        if cards.is_empty() {
            return;
        }
        self.record_event(
            "cardsEnteredGraveyard",
            Some(player_id.to_string()),
            None,
            event_history::graveyard_arrival_detail_from(cards, from),
        );
    }

    pub(in crate::engine) fn enqueue_recorded_cards_entered_graveyard_triggers(
        &mut self,
        player_id: &str,
        cards: &[CardInstance],
    ) {
        // Recorded sacrifice batches: the cards came from the battlefield.
        self.enqueue_cards_entered_graveyard_triggers_with_record(
            player_id,
            cards,
            false,
            Some("battlefield"),
        );
    }

    fn enqueue_cards_entered_graveyard_triggers_with_record(
        &mut self,
        player_id: &str,
        cards: &[CardInstance],
        record_event: bool,
        from: Option<&'static str>,
    ) {
        if cards.is_empty() {
            return;
        }
        let mut triggers = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.battlefield.iter().cloned())
            .filter(|source| source.controller == player_id)
            .flat_map(|source| {
                self.effective_rules(&source)
                    .iter()
                    .filter(|rule| {
                        triggered_rule_supported(rule)
                            && self.rule_active_for_source(&source, rule)
                            && triggered_event_variants(&rule["event"])
                                .iter()
                                .any(|event| {
                                    value_kind(event) == Some("cardsEnteredGraveyard")
                                        && cards.iter().any(|card| {
                                            matches_card_filter(&card.definition, &event["where"])
                                        })
                                })
                    })
                    .cloned()
                    .map(|rule| (source.clone(), rule))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        triggers.extend(cards.iter().flat_map(|source| {
            // The card's own `put into a graveyard from anywhere` abilities.
            // Leaving the battlefield looks back (CR 603.10a): the card's
            // graveyard abilities did not function there, so only a rule
            // about the card itself sees that arrival, never a generic
            // observer pattern the card happens to match.
            let arrival = zone_change_events::ZoneChangeRecord {
                object: source,
                from,
                to: "graveyard",
                reason: None,
            };
            self.effective_rules(&source)
                .iter()
                .filter(|rule| {
                    triggered_rule_supported(rule)
                        && (from != Some("battlefield")
                            || zone_change_events::rule_subject_is_source(rule))
                        && self.rule_matches_zone_change(
                            rule,
                            zone_change_events::ZoneChangeGroup::GraveyardArrival,
                            &arrival,
                            source,
                        )
                })
                .cloned()
                .map(|rule| (source.clone(), rule))
                .collect::<Vec<_>>()
        }));
        // Battlefield observers of cards arriving in a graveyard (generic
        // move pattern): per card, or once per simultaneous event.
        let mut arrival_observers = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.battlefield.iter())
            .flat_map(|observer| {
                self.effective_rules(&observer)
                    .iter()
                    .filter(|rule| {
                        triggered_rule_supported(rule)
                            && self.rule_active_for_source(observer, rule)
                    })
                    .filter_map(|rule| {
                        let matching = cards
                            .iter()
                            .filter(|card| {
                                self.rule_matches_zone_change(
                                    rule,
                                    zone_change_events::ZoneChangeGroup::GraveyardArrival,
                                    &zone_change_events::ZoneChangeRecord {
                                        object: card,
                                        from,
                                        to: "graveyard",
                                        reason: None,
                                    },
                                    observer,
                                )
                            })
                            .map(|card| Value::String(card.instance_id.clone()))
                            .collect::<Vec<_>>();
                        (!matching.is_empty()).then(|| (observer.clone(), rule.clone(), matching))
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        arrival_observers.extend(self.graveyard_arrival_observers(cards, from));
        let card_ids = cards
            .iter()
            .map(|card| card.instance_id.clone())
            .collect::<Vec<_>>();
        if record_event {
            self.record_cards_entered_graveyard_event(player_id, cards, from);
        }
        for (observer, rule, matching) in arrival_observers {
            let aggregated = triggered_event_variants(&rule["event"])
                .into_iter()
                .any(event_batch::event_is_aggregated);
            let occurrences = if aggregated {
                if self.aggregated_trigger_already_claimed(&observer.instance_id, &rule) {
                    continue;
                }
                vec![matching]
            } else {
                matching.into_iter().map(|id| vec![id]).collect()
            };
            for ids in occurrences {
                // One arriving card names the player whose graveyard it
                // entered, its owner (CR 400.3, 404.1): `that player`.
                let holder = match ids.as_slice() {
                    [Value::String(id)] => cards
                        .iter()
                        .find(|card| &card.instance_id == id)
                        .map(|card| card.owner.clone()),
                    _ => None,
                };
                let mut decisions =
                    BTreeMap::from([("triggeringCardIds".to_string(), Value::Array(ids.clone()))]);
                // The arrived cards as the batch's recorded set (`those
                // cards`, CR 603.2c), read where each now is.
                if aggregated {
                    decisions.insert(
                        crate::engine::references::EVENT_OBJECT_SET_DECISION.to_string(),
                        Value::Array(ids),
                    );
                }
                if let Some(owner) = holder {
                    decisions.insert("triggeringPlayerId".to_string(), Value::String(owner));
                }
                self.put_triggered_ability_on_stack_with_decisions(
                    &observer,
                    rule.clone(),
                    decisions,
                );
                if self.check_quantity_failure().is_err() {
                    return;
                }
            }
        }
        for (source, rule) in triggers {
            self.put_triggered_ability_on_stack_with_decisions(
                &source,
                rule,
                BTreeMap::from([(
                    "triggeringCardIds".to_string(),
                    Value::Array(card_ids.iter().cloned().map(Value::String).collect()),
                )]),
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
        self.enqueue_opponent_card_entered_graveyard_triggers(player_id, cards);
    }

    pub(in crate::engine) fn enqueue_cards_left_graveyard_triggers(
        &mut self,
        player_id: &str,
        card_ids: &[String],
    ) {
        if card_ids.is_empty() {
            return;
        }
        self.record_cards_left_graveyard(player_id, card_ids);
        let sources = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.battlefield.iter().cloned())
            .collect::<Vec<_>>();
        for source in sources {
            if source.controller != player_id {
                continue;
            }
            let mut triggers = Vec::new();
            for rule in self.effective_rules(&source).iter() {
                if !triggered_rule_supported(rule) || !self.rule_active_for_source(&source, rule) {
                    continue;
                }
                let Some((aggregation, matching_card_ids)) =
                    triggered_event_variants(&rule["event"])
                        .iter()
                        .find_map(|event| {
                            if value_kind(event) != Some("cardsLeftGraveyard") {
                                return None;
                            }
                            let matching_card_ids = card_ids
                                .iter()
                                .filter(|instance_id| {
                                    self.permanent_position(instance_id)
                                        .map(|(player_index, card_index)| {
                                            &self.state.players[player_index].battlefield
                                                [card_index]
                                        })
                                        .or_else(|| self.card_outside_battlefield(instance_id))
                                        .is_some_and(|card| {
                                            event.get("where").is_none_or(|filter| {
                                                matches_card_filter(&card.definition, filter)
                                            })
                                        })
                                })
                                .cloned()
                                .collect::<Vec<_>>();
                            (!matching_card_ids.is_empty()).then(|| {
                                (
                                    event
                                        .get("aggregation")
                                        .and_then(Value::as_str)
                                        .unwrap_or("oneOrMore"),
                                    matching_card_ids,
                                )
                            })
                        })
                else {
                    continue;
                };
                match aggregation {
                    "perCard" => triggers.extend(
                        matching_card_ids
                            .into_iter()
                            .map(|card_id| (rule.clone(), vec![card_id])),
                    ),
                    // Missing aggregation preserves the historical batch semantics.
                    "oneOrMore" => triggers.push((rule.clone(), matching_card_ids)),
                    _ => continue,
                }
            }
            for (rule, triggering_card_ids) in triggers {
                let ids =
                    Value::Array(triggering_card_ids.into_iter().map(Value::String).collect());
                let mut decisions =
                    BTreeMap::from([("triggeringCardIds".to_string(), ids.clone())]);
                // `one or more cards leave your graveyard`: the departed cards
                // as the batch's recorded set (`those cards`, CR 603.2c).
                if triggered_event_variants(&rule["event"])
                    .into_iter()
                    .any(|event| {
                        value_kind(event) == Some("cardsLeftGraveyard")
                            && event["aggregation"].as_str().unwrap_or("oneOrMore") == "oneOrMore"
                    })
                {
                    decisions.insert(
                        crate::engine::references::EVENT_OBJECT_SET_DECISION.to_string(),
                        ids,
                    );
                }
                self.put_triggered_ability_on_stack_with_decisions(&source, rule, decisions);
                if self.check_quantity_failure().is_err() {
                    return;
                }
            }
        }
    }

    pub(in crate::engine) fn enqueue_dungeon_completed_triggers(
        &mut self,
        player_id: &str,
        dungeon_id: &str,
    ) {
        let observes = |source: &CardInstance, rule: &Value| {
            source.controller == player_id
                && triggered_event_variants(&rule["event"])
                    .iter()
                    .any(|event| value_kind(event) == Some("dungeonCompleted"))
        };
        let mut triggers = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.battlefield.iter().cloned())
            .flat_map(|source| {
                self.effective_rules(&source)
                    .iter()
                    .filter(|rule| {
                        triggered_rule_supported(rule)
                            && self.rule_active_for_source(&source, rule)
                            && observes(&source, *rule)
                    })
                    .cloned()
                    .map(|rule| (source.clone(), rule))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        // `Whenever you complete a dungeon, ... return this card from your
        // graveyard` (CR 113.6): the owner of a card-zone source is its
        // controller.
        triggers.extend(self.card_zone_triggered_rules(&observes));
        for (source, rule) in triggers {
            self.put_triggered_ability_on_stack_with_decisions(
                &source,
                rule,
                BTreeMap::from([(
                    "completedDungeonId".to_string(),
                    Value::String(dungeon_id.to_string()),
                )]),
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    pub(in crate::engine) fn restore_departure_linked_copies(&mut self, source_id: &str) {
        let linked_copy_restorations = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("copyWhileSourceOnBattlefield")
                    && modifier["sourceCardInstanceId"].as_str() == Some(source_id)
            })
            .cloned()
            .collect::<Vec<_>>();
        for restoration in &linked_copy_restorations {
            let Some(target_id) = restoration["targetCardInstanceId"].as_str() else {
                continue;
            };
            let Some((player_index, card_index)) = self.permanent_position(target_id) else {
                continue;
            };
            let Ok(original_definition) =
                serde_json::from_value::<CardDefinition>(restoration["originalDefinition"].clone())
            else {
                continue;
            };
            let original_printed_definition = serde_json::from_value::<Option<CardDefinition>>(
                restoration["originalPrintedDefinition"].clone(),
            )
            .unwrap_or(None);
            let restored = &mut self.state.players[player_index].battlefield[card_index];
            restored.definition = original_definition.into();
            restored.printed_definition = original_printed_definition.map(Into::into);
        }
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("copyWhileSourceOnBattlefield")
                || modifier["sourceCardInstanceId"].as_str() != Some(source_id)
                    && modifier["targetCardInstanceId"].as_str() != Some(source_id)
        });
    }

    pub(in crate::engine) fn enqueue_permanent_left_triggers_with_sources(
        &mut self,
        left: &CardInstance,
        destination: &str,
        captured: &[battlefield_departure::DepartureTriggerSource],
        captured_power: Option<i32>,
    ) {
        self.restore_departure_linked_copies(&left.instance_id);
        // CR 301.5c: an attachment that leaves while attached becomes
        // unattached from its host (look-back on its own abilities).
        self.publish_departed_attachment_unattached(left);
        let sources = captured;
        let departure_power = captured_power.unwrap_or_else(|| self.current_power(left));
        let mut decisions = BTreeMap::from([
            (
                "triggeringPermanentId".to_string(),
                Value::String(left.instance_id.clone()),
            ),
            (
                "triggeringPermanentController".to_string(),
                Value::String(left.controller.clone()),
            ),
            (
                "triggeringPermanentPower".to_string(),
                Value::from(departure_power),
            ),
            (
                "triggeringPermanentWasAttacking".to_string(),
                Value::Bool(left.flags.get("attacking").copied().unwrap_or(false)),
            ),
            // The departed permanent as it last existed on the battlefield,
            // the same last-known record a death writes (CR 603.10a): an
            // intervening `if it had counters on it` reads these.
            (
                "triggeringPermanentOwner".to_string(),
                Value::String(left.owner.clone()),
            ),
            (
                "triggeringPermanentToughness".to_string(),
                Value::from(self.current_toughness(left)),
            ),
            (
                "triggeringPermanentCounterCount".to_string(),
                Value::from(left.counters.values().copied().sum::<i32>()),
            ),
            (
                "triggeringPermanentCounters".to_string(),
                serde_json::to_value(&left.counters).unwrap_or(Value::Null),
            ),
            (
                "triggeringPermanentFlags".to_string(),
                serde_json::to_value(&left.flags).unwrap_or(Value::Null),
            ),
            (
                "triggeringPermanentWasCreature".to_string(),
                Value::Bool(self.permanent_is_creature(left)),
            ),
            (
                "triggeringPermanentWasToken".to_string(),
                Value::Bool(left.definition.is_token),
            ),
            // Its name as it last existed (CR 608.2h): a characteristic
            // relation reads it once the object is gone.
            (
                super::super::references::EVENT_OBJECT_LAST_KNOWN_NAME.to_string(),
                Value::String(left.definition.name.clone()),
            ),
            (
                "leftBattlefieldDestination".to_string(),
                Value::String(destination.to_string()),
            ),
        ]);
        // CR 400.7: the departed object is no longer the incarnation the
        // event saw. Capture that now, as putting the trigger on the stack
        // would, so the intervening `if` (CR 603.4) reads its last-known
        // record instead of looking for it on the battlefield.
        self.capture_event_object(&mut decisions);
        if let Err(error) = self.enqueue_delayed_zone_change_triggers(left, destination, &decisions)
        {
            self.defer_quantity_failure(error);
            return;
        }
        // One typed record of the zone-change family, matched by the sources
        // captured before the departure (look-back, CR 603.10a).
        let departure_record = zone_change_events::ZoneChangeRecord {
            object: left,
            from: Some("battlefield"),
            to: destination,
            reason: None,
        };
        for observer in sources {
            let source = &observer.source;
            let rules = observer
                .rules
                .iter()
                .filter(|rule| {
                    triggered_rule_supported(rule)
                        && rule.get("condition").is_none_or(|condition| {
                            // CR 603.4: the intervening `if` sees the
                            // departure record it is published with.
                            self.condition_value_with_source(
                                condition,
                                &source.controller,
                                &decisions,
                                Some(&source),
                            )
                        })
                        && self.rule_matches_zone_change(
                            rule,
                            zone_change_events::ZoneChangeGroup::Departure,
                            &departure_record,
                            source,
                        )
                })
                .cloned()
                .collect::<Vec<_>>();
            for rule in rules {
                // `one or more` departures: once per simultaneous event.
                if self.aggregated_trigger_already_claimed(&source.instance_id, &rule) {
                    continue;
                }
                self.put_triggered_ability_on_stack_with_multiplicity(
                    &source,
                    rule,
                    decisions.clone(),
                    Some(&observer.multiplicity),
                    trigger_multiplicity::CapturedOccurrence::Departure,
                );
                if self.check_quantity_failure().is_err() {
                    return;
                }
            }
        }
        // The same record observed from a graveyard or the command zone
        // (CR 113.6), by the observers present before the departure.
        for (source, rule) in self.card_zone_departure_triggers(&departure_record, &decisions) {
            if self.aggregated_trigger_already_claimed(&source.instance_id, &rule) {
                continue;
            }
            self.put_triggered_ability_on_stack_with_decisions(&source, rule, decisions.clone());
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
        self.publish_created_departure_triggers(&departure_record, &decisions);
        self.queue_linked_exile_return(left);
        let linked_token_ids = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("exileTokenWhenSourceLeaves")
                    && modifier["sourceCardInstanceId"].as_str() == Some(left.instance_id.as_str())
            })
            .filter_map(|modifier| modifier["tokenId"].as_str().map(ToOwned::to_owned))
            .collect::<Vec<_>>();
        if !linked_token_ids.is_empty() {
            self.state.rule_modifiers.retain(|modifier| {
                value_kind(modifier) != Some("exileTokenWhenSourceLeaves")
                    || modifier["sourceCardInstanceId"].as_str() != Some(left.instance_id.as_str())
            });
            self.put_triggered_ability_on_stack_with_origin(
                left,
                json!({
                    "kind": "triggeredAbility",
                    "source": { "kind": "self" },
                    "effects": [{ "kind": "exileLinkedTokens" }],
                }),
                BTreeMap::from([(
                    "linkedTokenIds".to_string(),
                    Value::Array(linked_token_ids.into_iter().map(Value::String).collect()),
                )]),
                trigger_multiplicity::TriggerOrigin::Delayed,
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
        let linked_cards = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("returnExiledCardWhenTokenLeaves")
                    && modifier["tokenId"].as_str() == Some(left.instance_id.as_str())
            })
            .filter_map(|modifier| modifier["cardInstanceId"].as_str().map(ToOwned::to_owned))
            .collect::<Vec<_>>();
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("returnExiledCardWhenTokenLeaves")
                || modifier["tokenId"].as_str() != Some(left.instance_id.as_str())
        });
        for instance_id in linked_cards {
            self.put_triggered_ability_on_stack_with_origin(
                left,
                json!({
                    "kind": "triggeredAbility",
                    "source": { "kind": "self" },
                    "effects": [{ "kind": "returnLinkedExiledCardToHand" }],
                }),
                BTreeMap::from([("linkedExiledCardId".to_string(), Value::String(instance_id))]),
                trigger_multiplicity::TriggerOrigin::Unproven,
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("usedPersistentMode")
                || modifier["sourceCardInstanceId"].as_str() != Some(left.instance_id.as_str())
        });
    }
}
