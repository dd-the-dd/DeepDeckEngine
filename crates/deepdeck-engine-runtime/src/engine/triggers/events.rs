//! Spell-cast, player-event, state and step triggers, and delayed step
//! triggers.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn enqueue_spell_cast_triggers(
        &mut self,
        casting_player_id: &str,
        spell: &CardDefinition,
        cast_decisions: &BTreeMap<String, Value>,
    ) {
        let mut triggers = Vec::<(CardInstance, Value, trigger_multiplicity::TriggerOrigin)>::new();
        let cast_targets = self
            .state
            .stack
            .iter()
            .rev()
            .find(|object| {
                object.controller == casting_player_id && object.card.definition.id == spell.id
            })
            .map(|object| object.targets.clone())
            .unwrap_or_default();
        let spell_owner = self
            .state
            .stack
            .iter()
            .rev()
            .find(|object| {
                object.controller == casting_player_id && object.card.definition.id == spell.id
            })
            .map(|object| object.card.owner.clone());
        let cast_record = cast_events::CastEventRecord {
            caster: casting_player_id,
            owner: spell_owner.as_deref(),
            spell,
            decisions: cast_decisions,
            targets: &cast_targets,
        };
        for player in self.state.players.iter().filter(|player| !player.has_lost) {
            for source in &player.battlefield {
                let has_prowess = self.permanent_has_keyword(source, "prowess");
                if has_prowess && source.controller == casting_player_id && !is_creature(spell) {
                    triggers.push((
                        source.clone(),
                        json!({
                            "kind": "triggeredAbility",
                            "source": { "kind": "self" },
                            "event": {
                                "kind": "spellCast",
                                "player": {
                                    "kind": "controllerOf",
                                    "object": { "kind": "abilitySource" }
                                },
                                "where": {
                                    "kind": "not",
                                    "operand": {
                                        "kind": "cardTypeContains",
                                        "value": "Creature"
                                    }
                                }
                            },
                            "effects": [{
                                "kind": "modifyPowerToughness",
                                "object": { "kind": "abilitySource" },
                                "power": 1,
                                "toughness": 1,
                                "duration": { "kind": "untilEndOfCurrentTurn" }
                            }]
                        }),
                        trigger_multiplicity::TriggerOrigin::ObjectAbility,
                    ));
                }
                for rule in self.effective_rules(&source).iter() {
                    let is_prowess = value_kind(rule) == Some("prowess")
                        || (value_kind(rule) == Some("keywordAbility")
                            && value_kind(&rule["ability"]) == Some("prowess"));
                    if is_prowess {
                        continue;
                    }
                    let matches_spell_event = triggered_event_variants(&rule["event"])
                        .into_iter()
                        .any(|event| match value_kind(event) {
                            // One cast record, one matcher (cast_events).
                            Some("spellCast") => self.spell_cast_matches(
                                event,
                                &cast_record,
                                source,
                                cast_events::CastSubject::AnySpell,
                            ),
                            Some("spellCastOrdinal") => {
                                source.controller == casting_player_id
                                    && integer_value(&event["ordinal"]).is_some_and(|ordinal| {
                                        self.state
                                            .events
                                            .iter()
                                            .filter(|event| {
                                                event.turn_number == self.state.turn_number
                                                    && event.kind == "spellCast"
                                                    && event.player_id.as_deref()
                                                        == Some(casting_player_id)
                                            })
                                            .count()
                                            == ordinal.max(0) as usize
                                    })
                            }
                            Some("dilemmaFaced") => {
                                source.controller == casting_player_id
                                    && cast_decisions
                                        .get("chosenModes")
                                        .and_then(Value::as_array)
                                        .is_some_and(|modes| !modes.is_empty())
                            }
                            Some("spellCastTargetingControlledCreature") => {
                                source.controller == casting_player_id
                                    && cast_targets.values().any(|target| match target {
                                        TargetRef::Permanent { instance_id } => self
                                            .permanent_position(instance_id)
                                            .is_some_and(|(player_index, card_index)| {
                                                let permanent = &self.state.players[player_index]
                                                    .battlefield[card_index];
                                                permanent.controller == source.controller
                                                    && self.permanent_is_creature(permanent)
                                            }),
                                        _ => false,
                                    })
                            }
                            Some("spellCastTargetingOpponentOrCreature") => {
                                source.controller == casting_player_id
                                    && cast_targets.values().any(|target| match target {
                                        TargetRef::Player { player_id } => {
                                            player_id != &source.controller
                                        }
                                        TargetRef::Permanent { instance_id } => self
                                            .permanent_position(instance_id)
                                            .is_some_and(|(player_index, card_index)| {
                                                let permanent = &self.state.players[player_index]
                                                    .battlefield[card_index];
                                                permanent.controller != source.controller
                                                    && self.permanent_is_creature(permanent)
                                            }),
                                        TargetRef::Card { .. } | TargetRef::StackObject { .. } => {
                                            false
                                        }
                                    })
                            }
                            _ => false,
                        });
                    if triggered_rule_supported(rule) && matches_spell_event {
                        triggers.push((
                            source.clone(),
                            rule.clone(),
                            trigger_multiplicity::TriggerOrigin::ObjectAbility,
                        ));
                    }
                }
            }
        }
        if let Some(source) = self
            .state
            .stack
            .iter()
            .rev()
            .find(|object| object.card.definition.id == spell.id)
            .map(|object| object.card.clone())
        {
            // `When you cast this spell`: the spell observes its own cast.
            for rule in self.effective_rules(&source).iter().filter(|rule| {
                triggered_rule_supported(rule)
                    && triggered_event_variants(&rule["event"])
                        .iter()
                        .any(|event| {
                            self.spell_cast_matches(
                                event,
                                &cast_record,
                                &source,
                                cast_events::CastSubject::SourceSpell,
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
        for player in self.state.players.iter().filter(|player| !player.has_lost) {
            for source in player
                .exile
                .iter()
                .filter(|card| card.flags.get("suspended").copied().unwrap_or(false))
            {
                for rule in self.effective_rules(&source).iter().filter(|rule| {
                    triggered_rule_supported(rule)
                        // A rule stating exile as its zone of function is
                        // read by the card-zone observers (`card_zone_observers`).
                        && !zone_of_function::card_zone_trigger_rule(rule, "exile")
                        && triggered_event_variants(&rule["event"])
                            .iter()
                            .any(|event| {
                                value_kind(event) == Some("spellCast")
                                    && event["opponentOfSourceController"].as_bool() == Some(true)
                                    && source.controller != casting_player_id
                                    && matches_card_filter(spell, &event["where"])
                            })
                }) {
                    triggers.push((
                        source.clone(),
                        rule.clone(),
                        trigger_multiplicity::TriggerOrigin::ObjectAbility,
                    ));
                }
            }
        }
        for modifier in self.state.rule_modifiers.iter().filter(|modifier| {
            value_kind(modifier) == Some("emblemTriggeredAbility")
                && modifier["playerId"].as_str() == Some(casting_player_id)
        }) {
            let ability = &modifier["ability"];
            let matches_spell = triggered_event_variants(&ability["event"])
                .iter()
                .any(|event| {
                    value_kind(event) == Some("spellCast")
                        && matches_card_filter(spell, &event["where"])
                });
            if matches_spell
                && let Ok(mut source) =
                    serde_json::from_value::<CardInstance>(modifier["sourceCard"].clone())
            {
                source.controller = casting_player_id.to_string();
                triggers.push((
                    source,
                    ability.clone(),
                    trigger_multiplicity::TriggerOrigin::Emblem,
                ));
            }
        }
        triggers.extend(self.graveyard_spell_cast_triggers(&cast_record));
        triggers.extend(self.take_created_spell_cast_triggers(&cast_record));
        let mut consumed_delayed = Vec::new();
        for (index, modifier) in self.state.rule_modifiers.iter().enumerate() {
            if value_kind(modifier) == Some("delayedSpellCastTrigger")
                && modifier["playerId"].as_str() == Some(casting_player_id)
                && modifier["expiresAfterTurn"].as_u64() == Some(u64::from(self.state.turn_number))
                && let Ok(source) =
                    serde_json::from_value::<CardInstance>(modifier["sourceCard"].clone())
                // A source-relative amount is read as the spell is cast.
                && matches_card_filter(
                    spell,
                    &self.bind_source_relative_filter(&modifier["where"], &source),
                )
            {
                triggers.push((
                    source,
                    json!({
                        "kind": "triggeredAbility",
                        "source": { "kind": "self" },
                        "effects": modifier["effects"].clone(),
                    }),
                    trigger_multiplicity::TriggerOrigin::Delayed,
                ));
                consumed_delayed.push(index);
            }
        }
        for index in consumed_delayed.into_iter().rev() {
            self.state.rule_modifiers.remove(index);
        }
        let mut trigger_decisions = BTreeMap::from([
            (
                "triggeringPlayerId".to_string(),
                Value::String(casting_player_id.to_string()),
            ),
            (
                "triggeringSpellManaValue".to_string(),
                Value::from(mana_value_with_decisions(spell, cast_decisions)),
            ),
            (
                "triggeringSpellManaSpent".to_string(),
                Value::from(mana_spent_from_cast_decisions(cast_decisions)),
            ),
            // CR 702.33d: how many times the spell was kicked.
            (
                "triggeringSpellKickCount".to_string(),
                Value::from(crate::engine::casting_cost::KickRecord::of(cast_decisions).count),
            ),
            (
                "triggeringSpellManaSpentBySymbol".to_string(),
                mana_payment::triggering_spell_mana_spent_record(cast_decisions),
            ),
            (
                "triggeringSpellTypeLine".to_string(),
                Value::String(spell.type_line.clone()),
            ),
            (
                "triggeringSpellManaCost".to_string(),
                Value::String(spell.mana_cost.clone()),
            ),
            (
                "triggeringSpellXValue".to_string(),
                cast_decisions
                    .get("xValue")
                    .cloned()
                    .unwrap_or(Value::from(0)),
            ),
            (
                "triggeringSpellPower".to_string(),
                Value::from(parse_stat(&spell.power)),
            ),
        ]);
        if let Some(assist_player_id) = cast_decisions.get("assistPlayerId").cloned() {
            trigger_decisions.insert("assistPlayerId".to_string(), assist_player_id);
        }
        let mana_source_definitions = cast_decisions
            .get("manaPayment")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|payment| payment["sourceId"].as_str())
            .filter_map(|instance_id| {
                self.permanent_position(instance_id)
                    .map(|(player_index, card_index)| {
                        self.state.players[player_index].battlefield[card_index]
                            .definition
                            .clone()
                    })
                    .or_else(|| {
                        self.card_outside_battlefield(instance_id)
                            .map(|card| card.definition.clone())
                    })
            })
            .map(|definition| json!(definition))
            .collect::<Vec<_>>();
        trigger_decisions.insert(
            "triggeringSpellManaSourceDefinitions".to_string(),
            Value::Array(mana_source_definitions),
        );
        if let Some(stack_id) = self
            .state
            .stack
            .iter()
            .rev()
            .find(|object| object.card.definition.id == spell.id)
            .map(|object| object.id.clone())
        {
            trigger_decisions.insert("triggeringStackId".to_string(), Value::String(stack_id));
        }
        if let Some(stack_id) = trigger_decisions
            .get("triggeringStackId")
            .and_then(Value::as_str)
            && self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("copyControllerSpells")
                    && modifier["playerId"].as_str() == Some(casting_player_id)
                    && modifier["expiresAfterTurn"].as_u64()
                        == Some(u64::from(self.state.turn_number))
            })
        {
            self.copy_stack_object(stack_id);
        }
        for (source, rule, origin) in triggers {
            self.put_triggered_ability_on_stack_with_origin(
                &source,
                rule,
                trigger_decisions.clone(),
                origin,
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    pub(in crate::engine) fn enqueue_conjured_triggers(&mut self, conjuring_player_id: &str) {
        self.enqueue_player_event_triggers("cardConjured", conjuring_player_id, None);
    }

    pub(in crate::engine) fn enqueue_player_event_triggers(
        &mut self,
        event_kind: &str,
        event_player_id: &str,
        event_object_id: Option<&str>,
    ) {
        self.enqueue_observed_player_event_triggers(event_kind, event_player_id, event_object_id);
    }

    pub(in crate::engine) fn mark_bending_performed(
        &mut self,
        player_id: &str,
        form: &str,
        source_id: Option<String>,
    ) {
        let already_marked = self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("bendingPerformedThisTurn")
                && modifier["playerId"].as_str() == Some(player_id)
                && modifier["form"].as_str() == Some(form)
                && modifier["expiresAfterTurn"].as_u64() == Some(u64::from(self.state.turn_number))
        });
        if !already_marked {
            self.state.rule_modifiers.push(json!({
                "kind": "bendingPerformedThisTurn",
                "playerId": player_id,
                "form": form,
                "expiresAfterTurn": self.state.turn_number,
            }));
        }
        self.record_event(
            "bendingPerformed",
            Some(player_id.to_string()),
            source_id,
            json!({ "form": form }),
        );

        let triggers = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost)
            .flat_map(|player| player.battlefield.iter())
            .filter(|source| source.controller == player_id)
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
                                    value_kind(event) == Some("bendingPerformed")
                                        && event["forms"].as_array().is_some_and(|forms| {
                                            forms.iter().any(|value| value.as_str() == Some(form))
                                        })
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
                BTreeMap::from([("bendingForm".to_string(), Value::String(form.to_string()))]),
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    pub(in crate::engine) fn enqueue_state_triggers(&mut self) {
        // Every state-based action check reads the rules of every permanent
        // of one unchanged board: the battlefield-wide reads behind each
        // permanent's effective rules (printed board facts, static
        // modifiers) are made once for the whole scan, not once per
        // permanent.
        let triggers = {
            let _static_modifier_frame = statics::StaticModifierFrame::enter(self);
            let mut triggers = Vec::new();
            for source in self
                .state
                .players
                .iter()
                .filter(|player| !player.has_lost)
                .flat_map(|player| player.battlefield.iter())
            {
                for rule in self.effective_rules(source).iter().filter(|rule| {
                    triggered_rule_supported(rule)
                        && value_kind(&rule["event"]) == Some("stateConditionMet")
                        && self.condition_value_with_source(
                            &rule["event"]["condition"],
                            &source.controller,
                            &BTreeMap::new(),
                            Some(source),
                        )
                }) {
                    let already_pending = self.state.stack.iter().any(|object| {
                        object.ability_kind.as_deref() == Some("triggeredAbility")
                            && object.card.instance_id == source.instance_id
                            && object.ability_rule.as_ref() == Some(rule)
                    });
                    if !already_pending {
                        triggers.push((source.clone(), rule.clone()));
                    }
                }
            }
            triggers
        };
        for (source, rule) in triggers {
            self.put_triggered_ability_on_stack(&source, rule);
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    pub(in crate::engine) fn enqueue_step_triggers(&mut self, step: &str) {
        if step == "upkeep" {
            self.open_echo_upkeep_window();
            self.enqueue_initiative_upkeep_venture();
        }
        // CR 904.9: the archenemy sets a scheme in motion as their
        // precombat main phase begins, before that step's triggers.
        if step == "precombatMain" {
            self.set_archenemy_scheme_in_motion();
        }
        let active_player_id = self.state.players[self.state.active_player].id.clone();
        let mut sources = self
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .cloned()
            .map(|source| (source, "battlefield"))
            .collect::<Vec<_>>();
        sources.extend(
            self.state
                .players
                .iter()
                .flat_map(|player| player.command_zone.iter())
                .filter(|source| {
                    source.definition.printed_rules().iter().any(|rule| {
                        rule["triggerZone"].as_str() == Some("commandZoneOrBattlefield")
                            && triggered_rule_supported(rule)
                    })
                })
                .cloned()
                .map(|source| (source, "commandZone")),
        );
        sources.extend(self.graveyard_trigger_sources());
        // Triggered abilities that function in exile (CR 113.6k), printed or
        // keyword-expanded (for example Suspend, CR 702.62a).
        sources.extend(
            self.state
                .players
                .iter()
                .flat_map(|player| player.exile.iter())
                .filter(|source| {
                    source
                        .definition
                        .printed_rules()
                        .iter()
                        .cloned()
                        .chain(suspend_keyword::keyword_triggered_rules(source))
                        .any(|rule| {
                            suspend_keyword::rule_trigger_zone(&rule) == "exile"
                                && triggered_rule_supported(&rule)
                        })
                })
                .cloned()
                .map(|source| (source, "exile")),
        );
        if step == "upkeep" && self.state.turn_number == 1 {
            sources.extend(
                self.state
                    .players
                    .iter()
                    .flat_map(|player| player.hand.iter())
                    .filter(|source| {
                        source.definition.printed_rules().iter().any(|rule| {
                            rule["triggerZone"].as_str() == Some("hand")
                                && triggered_rule_supported(rule)
                        })
                    })
                    .cloned()
                    .map(|source| (source, "hand")),
            );
        }
        for (source, source_zone) in sources {
            // Effective layer: a permanent's functioning printed rules plus
            // granted triggered abilities; other zones keep printed rules.
            let mut candidate_rules = self
                .effective_rules(&source)
                .iter()
                .cloned()
                .collect::<Vec<_>>();
            if source_zone == "exile" {
                candidate_rules.extend(suspend_keyword::keyword_triggered_rules(&source));
            }
            // CR 109.5: "you" for an object outside the battlefield and stack
            // is its owner.
            let source_player = if source_zone == "exile" {
                source.owner.as_str()
            } else {
                source.controller.as_str()
            };
            let rules = candidate_rules
                .into_iter()
                .filter(|rule| {
                    triggered_rule_supported(rule)
                        && zone_of_function::trigger_zone_of_function(rule)
                            .functions_in(source_zone)
                        && rule.get("condition").is_none_or(|condition| {
                            self.condition_value_with_source(
                                condition,
                                &source.controller,
                                &BTreeMap::new(),
                                Some(&source),
                            )
                        })
                        && triggered_event_variants(&rule["event"])
                            .iter()
                            .any(|event| {
                                value_kind(event) == Some("stepBegan")
                                    && event["step"].as_str() == Some(step)
                                    && (event["firstOnly"].as_bool() != Some(true)
                                        || self.state.turn_number == 1)
                                    && event["mainPhaseOrdinal"].as_u64().is_none_or(|ordinal| {
                                        main_phase_ordinal_of_step(step) == Some(ordinal)
                                    })
                                    && self.step_owner_matches(
                                        &event["player"],
                                        &source,
                                        source_player,
                                        &active_player_id,
                                    )
                            })
                        && (source_zone != "battlefield"
                            || self.rule_active_for_source(&source, rule))
                })
                .collect::<Vec<_>>();
            for rule in rules {
                // The active player is the player whose step began: the
                // event-bound `that player` of a step trigger (CR 603.2).
                self.put_triggered_ability_on_stack_with_decisions(
                    &source,
                    rule,
                    BTreeMap::from([(
                        "triggeringPlayerId".to_string(),
                        Value::String(active_player_id.clone()),
                    )]),
                );
                if self.check_quantity_failure().is_err() {
                    return;
                }
            }
            self.enqueue_training_clock_for_source(&source, source_zone, step, &active_player_id);
            if step == "endStep"
                && source_zone == "battlefield"
                && source.controller == active_player_id
                && source
                    .flags
                    .get("impendingCostPaid")
                    .copied()
                    .unwrap_or(false)
                && source.counters.get("time").copied().unwrap_or(0) > 0
                && impending_ability(&source.definition).is_some()
            {
                self.put_triggered_ability_on_stack(
                    &source,
                    json!({
                        "kind": "triggeredAbility",
                        "source": { "kind": "self" },
                        "effects": [{
                            "kind": "removeCounters",
                            "permanent": { "kind": "self" },
                            "counter": "time",
                            "count": { "kind": "integer", "value": 1 },
                        }],
                    }),
                );
                if self.check_quantity_failure().is_err() {
                    return;
                }
            }
        }
        self.fire_delayed_step_triggers(step);
    }

    /// Puts every delayed trigger waiting for `step` on the stack (CR 603.7);
    /// returns how many were waiting.
    pub(in crate::engine) fn fire_delayed_step_triggers(&mut self, step: &str) -> usize {
        let delayed_step_triggers = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("delayedStepTrigger")
                    && modifier["step"].as_str().is_some_and(|waiting| {
                        super::super::created_trigger_sites::delayed_step_wakes(waiting, step)
                    })
                    && modifier["expiresAfterTurn"]
                        .as_u64()
                        .is_none_or(|turn| u64::from(self.state.turn_number) <= turn)
                    && modifier["notBeforeTurn"]
                        .as_u64()
                        .is_none_or(|turn| u64::from(self.state.turn_number) >= turn)
                    && modifier["turnPlayerId"].as_str().is_none_or(|player_id| {
                        self.state
                            .players
                            .get(self.state.active_player)
                            .is_some_and(|active| active.id == player_id)
                    })
                    // `the first upkeep`, `your first upkeep`: a step of the
                    // game's (or the controller's) first turn only.
                    && modifier["gameTurnOrdinal"].as_u64().is_none_or(|ordinal| {
                        self.game_turn_ordinal_matches(ordinal, modifier["turnPlayerId"].as_str())
                    })
                    // `that turn's STEP`: a step of the created turn only.
                    && modifier
                        .get("duringCreatedTurnId")
                        .is_none_or(|turn_id| self.created_turn_is_current(turn_id))
            })
            .cloned()
            .collect::<Vec<_>>();
        for modifier in &delayed_step_triggers {
            let Ok(mut source) =
                serde_json::from_value::<CardInstance>(modifier["sourceCard"].clone())
            else {
                continue;
            };
            if let Some(controller_id) = modifier["controllerId"].as_str() {
                source.controller = controller_id.to_string();
            }
            let mut decisions = modifier["trackedObjectId"]
                .as_str()
                .map(|instance_id| {
                    BTreeMap::from([(
                        "triggeringPermanentId".to_string(),
                        Value::String(instance_id.to_string()),
                    )])
                })
                .unwrap_or_default();
            if let Some(captured) = modifier["capturedBindings"].as_object() {
                decisions.extend(
                    captured
                        .iter()
                        .map(|(binding_id, value)| (binding_id.clone(), value.clone())),
                );
            }
            let mut rule = json!({
                "kind": "triggeredAbility",
                "source": { "kind": "self" },
                "effects": modifier["effects"].clone(),
            });
            // The intervening `if` (CR 603.4): publication suppresses the
            // trigger when it is false, and resolution checks it again. The
            // trigger is consumed either way.
            if let Some(condition) = modifier.get("condition") {
                rule["condition"] = condition.clone();
            }
            self.put_triggered_ability_on_stack_with_origin(
                &source,
                rule,
                decisions,
                trigger_multiplicity::TriggerOrigin::Delayed,
            );
            if self.check_quantity_failure().is_err() {
                return delayed_step_triggers.len();
            }
        }
        self.state.rule_modifiers.retain(|modifier| {
            !delayed_step_triggers
                .iter()
                .any(|consumed| consumed == modifier)
        });
        delayed_step_triggers.len()
    }
}
