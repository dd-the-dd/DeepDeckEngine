//! Condition evaluation.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn condition_value(
        &self,
        condition: &Value,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
    ) -> bool {
        self.condition_value_with_source(condition, controller_id, decisions, None)
    }

    pub(in crate::engine) fn permission_condition_met(
        &self,
        permission: &Value,
        player_id: &str,
    ) -> bool {
        let source_linked_permission = matches!(
            value_kind(permission),
            Some("nullSummonerPermission" | "maralenPermission")
        );
        let linked_source_present = !source_linked_permission
            || permission["sourceCardInstanceId"]
                .as_str()
                .and_then(|source_id| self.permanent_position(source_id))
                .is_some_and(|(owner_index, card_index)| {
                    self.state.players[owner_index].battlefield[card_index].controller == player_id
                });
        let maralen_condition = value_kind(permission) != Some("maralenPermission")
            || permission["sourceCardInstanceId"]
                .as_str()
                .zip(permission["cardInstanceId"].as_str())
                .is_some_and(|(source_id, card_id)| {
                    let matching_creatures = self
                        .player_index(player_id)
                        .ok()
                        .map(|player_index| {
                            self.state.players[player_index]
                                .battlefield
                                .iter()
                                .filter(|permanent| {
                                    type_line_contains(&permanent.definition.type_line, "Elf")
                                        || type_line_contains(
                                            &permanent.definition.type_line,
                                            "Faerie",
                                        )
                                })
                                .count() as i32
                        })
                        .unwrap_or(0);
                    let mana_value_allowed = self
                        .card_outside_battlefield(card_id)
                        .is_some_and(|card| mana_value(&card.definition) <= matching_creatures);
                    let unused_this_turn = !self.state.events.iter().any(|event| {
                        event.turn_number == self.state.turn_number
                            && event.kind == "spellCast"
                            && event.player_id.as_deref() == Some(player_id)
                            && event.detail["decisions"]["maralenPermissionSource"].as_str()
                                == Some(source_id)
                    });
                    mana_value_allowed && unused_this_turn
                });
        linked_source_present
            && maralen_condition
            && permission.get("condition").is_none_or(|condition| {
                self.condition_value(condition, player_id, &BTreeMap::new())
            })
    }

    pub(in crate::engine) fn runtime_condition_value(
        &self,
        condition: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> bool {
        match value_kind(condition) {
            Some("objectOnBattlefield") => {
                self.resolved_object_is_on_battlefield(&condition["object"], stack_object, bindings)
            }
            Some("targetLegal") => condition["target"].as_str().is_some_and(|id| {
                self.target_was_legal_at_resolution_start(stack_object, id) == Some(true)
            }),
            Some("bindingNotEmpty") => condition["binding"]
                .as_str()
                .and_then(|id| bindings.get(id))
                .is_some_and(|binding| match binding {
                    RuntimeBinding::Objects(objects) => !objects.is_empty(),
                    RuntimeBinding::Player(_)
                    | RuntimeBinding::Target(_)
                    | RuntimeBinding::Integer(_) => true,
                }),
            Some("departedObjectMatches") => {
                self.departed_object_matches(condition, stack_object, bindings)
            }
            Some("noManaSpentToCastTargetSpell") => self
                .resolve_target(&condition["spell"], stack_object, bindings)
                .and_then(|target| match target {
                    TargetRef::StackObject { stack_id } => {
                        self.state.stack.iter().find(|object| object.id == stack_id)
                    }
                    _ => None,
                })
                .is_some_and(|spell| mana_spent_from_cast_decisions(&spell.decisions) == 0),
            Some("not") => !self.runtime_condition_value(
                &condition["operand"],
                stack_object,
                bindings,
                decisions,
            ),
            Some("or") => condition["operands"].as_array().is_some_and(|values| {
                values.iter().any(|value| {
                    self.runtime_condition_value(value, stack_object, bindings, decisions)
                })
            }),
            Some("and") => condition["operands"].as_array().is_some_and(|values| {
                values.iter().all(|value| {
                    self.runtime_condition_value(value, stack_object, bindings, decisions)
                })
            }),
            Some("compare") => {
                let Some(left) = self.runtime_numeric_expression(
                    &condition["left"],
                    stack_object,
                    bindings,
                    decisions,
                ) else {
                    return false;
                };
                let Some(right) = self.runtime_numeric_expression(
                    &condition["right"],
                    stack_object,
                    bindings,
                    decisions,
                ) else {
                    return false;
                };
                match condition["operator"].as_str() {
                    Some("<=") => left <= right,
                    Some("<") => left < right,
                    Some(">=") => left >= right,
                    Some(">") => left > right,
                    Some("==") => left == right,
                    Some("!=") => left != right,
                    _ => false,
                }
            }
            Some("playersEqual") => self
                .resolve_player(&condition["left"], stack_object, bindings)
                .zip(self.resolve_player(&condition["right"], stack_object, bindings))
                .is_some_and(|(left, right)| left == right),
            Some("objectMatchesFilter") => {
                self.object_condition_matches(condition, stack_object, bindings, decisions)
            }
            Some("objectIsAttacking") => self
                .resolve_target(&condition["object"], stack_object, bindings)
                .and_then(|target| match target {
                    TargetRef::Permanent { instance_id } => self
                        .permanent_position(&instance_id)
                        .map(|(player_index, card_index)| {
                            self.state.players[player_index].battlefield[card_index]
                                .flags
                                .get("attacking")
                                .copied()
                                .unwrap_or(false)
                        }),
                    _ => None,
                })
                .unwrap_or(false),
            Some("wasCastWithAlternativeCost") => {
                stack_object
                    .decisions
                    .get("useAlternativeCost")
                    .and_then(Value::as_bool)
                    == Some(true)
                    && stack_object
                        .decisions
                        .get("alternativeCostMode")
                        .and_then(Value::as_str)
                        == condition["mode"].as_str()
            }
            Some(kind) if state_condition_atoms::owns(kind) => self
                .state_condition_atom_at_resolution(condition, stack_object, bindings, decisions),
            _ => self.condition_value_with_source(
                condition,
                &stack_object.controller,
                decisions,
                Some(&stack_object.card),
            ),
        }
    }

    /// The first amount of `condition` that has no value and decides it
    /// (CR 608.2h gives most amounts one). A comparison without a value reads
    /// false, which the game cannot tell from a condition that is not met.
    /// An aggregate that requires members is undefined over none, by design.
    pub(in crate::engine) fn unresolved_condition_amount<'c>(
        &self,
        condition: &'c Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Option<&'c Value> {
        let unresolved = |operand: &'c Value| {
            self.unresolved_condition_amount(operand, stack_object, bindings, decisions)
        };
        match value_kind(condition)? {
            "not" => unresolved(&condition["operand"]),
            kind @ ("and" | "or") => {
                // One known operand is enough for `false` of an `and` and
                // for `true` of an `or`.
                let deciding = kind == "or";
                let operands = condition["operands"].as_array()?;
                let amounts = operands.iter().map(unresolved).collect::<Vec<_>>();
                let decided = operands.iter().zip(&amounts).any(|(operand, amount)| {
                    amount.is_none()
                        && self.runtime_condition_value(operand, stack_object, bindings, decisions)
                            == deciding
                });
                (!decided)
                    .then(|| amounts.into_iter().flatten().next())
                    .flatten()
            }
            "compare" => [&condition["left"], &condition["right"]]
                .into_iter()
                .find(|amount| {
                    !(value_kind(amount) == Some("aggregateObjects")
                        && amount["requireMembers"].as_bool() == Some(true))
                        && self
                            .runtime_numeric_expression(amount, stack_object, bindings, decisions)
                            .is_none()
                }),
            _ => None,
        }
    }

    /// Logs and records (`conditionUnresolved`) an amount of a triggered
    /// ability's `if` that has no value, once a turn for one source. The
    /// match goes on: the ability reads the condition as it did.
    pub(in crate::engine) fn report_unresolved_condition(
        &mut self,
        condition: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) {
        let Some(amount) =
            self.unresolved_condition_amount(condition, stack_object, bindings, decisions)
        else {
            return;
        };
        let source = &stack_object.card;
        let turn = self.state.turn_number;
        if self
            .state
            .events
            .iter()
            .rev()
            .take_while(|event| event.turn_number == turn)
            .any(|event| {
                event.kind == "conditionUnresolved"
                    && event.card_instance_id.as_deref() == Some(source.instance_id.as_str())
                    && event.detail["amount"] == *amount
            })
        {
            return;
        }
        eprintln!(
            "[engine-condition-unresolved] turn={turn} step={:?} source={} amount={amount}",
            self.state.step, source.definition.name,
        );
        self.record_event(
            "conditionUnresolved",
            Some(stack_object.controller.clone()),
            Some(source.instance_id.clone()),
            json!({ "amount": amount, "condition": condition }),
        );
    }

    pub(in crate::engine) fn condition_value_with_source(
        &self,
        condition: &Value,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
        source: Option<&CardInstance>,
    ) -> bool {
        match value_kind(condition) {
            Some("wasCastWithAlternativeCost") => {
                decisions.get("useAlternativeCost").and_then(Value::as_bool) == Some(true)
                    && decisions.get("alternativeCostMode").and_then(Value::as_str)
                        == condition["mode"].as_str()
            }
            // CR 603.4: an intervening `if` over an object is checked when
            // the trigger would be put on the stack, with the same evaluator
            // and references as on resolution (the source, its decisions).
            Some("objectMatchesFilter") => source.is_some_and(|source| {
                let mut pending = StackObject {
                    id: "pending-trigger-condition".to_string(),
                    controller: controller_id.to_string(),
                    card: source.clone(),
                    cant_be_countered: false,
                    exile_on_leave_stack: false,
                    ability_kind: Some("triggeredAbility".to_string()),
                    ability_rule: None,
                    decisions: decisions.clone(),
                    targets: BTreeMap::new(),
                };
                // A look-back trigger of a departed source (CR 603.10a).
                if let Some(departed) = self.departed_trigger_source(source) {
                    pending.card = departed.card;
                    for (key, value) in departed.decisions {
                        pending.decisions.entry(key).or_insert(value);
                    }
                }
                self.object_condition_matches(
                    condition,
                    &pending,
                    &BTreeMap::new(),
                    &pending.decisions,
                )
            }),
            Some("sourceOnBattlefield") => {
                source.is_some_and(|source| self.permanent_position(&source.instance_id).is_some())
            }
            Some("sourceIsSuspended") => {
                source.is_some_and(|source| self.source_is_suspended(source))
            }
            Some("sourceInZone") => source.is_some_and(|source| {
                condition["zone"]
                    .as_str()
                    .is_some_and(|zone| self.source_in_zone(source, zone))
            }),
            Some("sourceFlagSet") => source.is_some_and(|source| {
                condition["flag"].as_str().is_some_and(|flag| {
                    source.flags.get(flag).copied().unwrap_or_else(|| {
                        self.permanent_position(&source.instance_id)
                            .map(|(player_index, card_index)| {
                                self.state.players[player_index].battlefield[card_index]
                                    .flags
                                    .get(flag)
                                    .copied()
                                    .unwrap_or(false)
                            })
                            .unwrap_or(false)
                    })
                })
            }),
            Some("sourceIsModified") => source.is_some_and(|source| {
                self.permanent_position(&source.instance_id)
                    .map(|(player_index, card_index)| {
                        let permanent = &self.state.players[player_index].battlefield[card_index];
                        !permanent.counters.is_empty()
                            || self
                                .state
                                .players
                                .iter()
                                .flat_map(|player| player.battlefield.iter())
                                .any(|attachment| {
                                    attachment.attached_to.as_deref()
                                        == Some(permanent.instance_id.as_str())
                                        && (type_line_contains(
                                            &attachment.definition.type_line,
                                            "Equipment",
                                        ) || type_line_contains(
                                            &attachment.definition.type_line,
                                            "Aura",
                                        ))
                                })
                    })
                    .unwrap_or(false)
            }),
            Some("sourceIsCreature") => source.is_some_and(|source| {
                self.permanent_position(&source.instance_id)
                    .map(|(player_index, card_index)| {
                        self.permanent_is_creature(
                            &self.state.players[player_index].battlefield[card_index],
                        )
                    })
                    .unwrap_or(false)
            }),
            Some("notYourTurn") => self.state.players[self.state.active_player].id != controller_id,
            Some("triggeringSpellManaSourceMatches") => decisions
                .get("triggeringSpellManaSourceDefinitions")
                .and_then(Value::as_array)
                .is_some_and(|definitions| {
                    definitions.iter().any(|definition| {
                        serde_json::from_value::<CardDefinition>(definition.clone()).is_ok_and(
                            |definition| matches_card_filter(&definition, &condition["where"]),
                        )
                    })
                }),
            Some("manaSymbolsSpentToCastSource") => {
                let Some(source) = source else {
                    return false;
                };
                let mut required = BTreeMap::<&str, usize>::new();
                for symbol in condition["symbols"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    *required.entry(symbol).or_default() += 1;
                }
                required.into_iter().all(|(symbol, count)| {
                    source
                        .flags
                        .get(&format!("manaSpent:{symbol}:{count}"))
                        .copied()
                        .unwrap_or(false)
                })
            }
            Some("not") => !self.condition_value_with_source(
                &condition["operand"],
                controller_id,
                decisions,
                source,
            ),
            Some("or") => condition["operands"].as_array().is_some_and(|values| {
                values.iter().any(|value| {
                    self.condition_value_with_source(value, controller_id, decisions, source)
                })
            }),
            Some("and") => condition["operands"].as_array().is_some_and(|values| {
                values.iter().all(|value| {
                    self.condition_value_with_source(value, controller_id, decisions, source)
                })
            }),
            Some("controlsPermanent") => {
                let Ok(player_index) = self.player_index(controller_id) else {
                    return false;
                };
                self.state.players[player_index]
                    .battlefield
                    .iter()
                    .any(|card| {
                        !(condition["excludeSource"].as_bool() == Some(true)
                            && source.is_some_and(|source| source.instance_id == card.instance_id))
                            && condition["excludeName"]
                                .as_str()
                                .is_none_or(|name| !card.definition.name.eq_ignore_ascii_case(name))
                            && self.permanent_state_matches(card, &condition["where"])
                    })
            }
            Some("playerQuantifier") => {
                self.player_quantifier_holds(condition, controller_id, decisions, source)
            }
            Some("hasEnduringStory") => self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("enduringStory")
                    && modifier["playerId"].as_str() == Some(controller_id)
            }),
            Some("hasCityBlessing") => self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("cityBlessing")
                    && modifier["playerId"].as_str() == Some(controller_id)
            }),
            Some("compare") => {
                let left = self.numeric_expression_with_source_and_decisions(
                    &condition["left"],
                    controller_id,
                    source,
                    decisions,
                );
                let right = self.numeric_expression_with_source_and_decisions(
                    &condition["right"],
                    controller_id,
                    source,
                    decisions,
                );
                match (condition["operator"].as_str(), left, right) {
                    (Some(">="), Some(left), Some(right)) => left >= right,
                    (Some(">"), Some(left), Some(right)) => left > right,
                    (Some("<="), Some(left), Some(right)) => left <= right,
                    (Some("<"), Some(left), Some(right)) => left < right,
                    (Some("=="), Some(left), Some(right)) => left == right,
                    _ => false,
                }
            }
            Some("decisionWas" | "costWasPaid") => {
                condition["decisionId"]
                    .as_str()
                    .and_then(|id| decisions.get(id))
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                    == condition["value"].as_bool().unwrap_or(true)
            }
            Some("selectionContains") => {
                let Some(decision_id) = condition["selection"]["decisionId"].as_str() else {
                    return false;
                };
                let Some(expected) = condition["value"].as_str() else {
                    return false;
                };
                decisions.get(decision_id).is_some_and(|selection| {
                    selection
                        .as_array()
                        .is_some_and(|values| values.iter().any(|value| value == expected))
                        || selection.as_str() == Some(expected)
                })
            }
            Some("selectionCountAtLeast") => {
                let Some(decision_id) = condition["selection"]["decisionId"].as_str() else {
                    return false;
                };
                let Some(expected) = condition["value"].as_str() else {
                    return false;
                };
                let Some(minimum) = integer_value(&condition["minimum"])
                    .and_then(|minimum| usize::try_from(minimum).ok())
                else {
                    return false;
                };
                decisions
                    .get(decision_id)
                    .and_then(Value::as_array)
                    .is_some_and(|values| {
                        values
                            .iter()
                            .filter(|value| value.as_str() == Some(expected))
                            .count()
                            >= minimum
                    })
            }
            Some("selectionNotEmpty") => {
                let Some(decision_id) = condition["selection"]["decisionId"].as_str() else {
                    return false;
                };
                decisions
                    .get(decision_id)
                    .is_some_and(|selection| match selection {
                        Value::Array(values) => !values.is_empty(),
                        Value::Null => false,
                        Value::String(value) => !value.is_empty(),
                        _ => true,
                    })
            }
            Some("wasKicked") => casting_cost::was_kicked(source, decisions),
            Some("kickerCostWasPaid") => condition["cost"]
                .as_str()
                .is_some_and(|cost| casting_cost::kicker_cost_paid(cost, source, decisions)),
            Some("wasCast") => source
                .and_then(|card| card.flags.get("wasCast"))
                .copied()
                .unwrap_or(false),
            Some("wasCastFromHand") => source
                .and_then(|card| card.flags.get("wasCastFromHand"))
                .copied()
                .unwrap_or(false),
            Some(cast_events::CAST_DURING_MAIN_PHASE_FLAG) => source
                .and_then(|card| card.flags.get(cast_events::CAST_DURING_MAIN_PHASE_FLAG))
                .copied()
                .unwrap_or(false),
            Some("wasCastFromZone") => {
                decisions.get("castSourceZone").and_then(Value::as_str)
                    == condition["zone"].as_str()
            }
            // CR 702.30a: true during the upkeep that began after this
            // permanent came under its controller's control.
            Some("sourceNeedsEcho") => source.is_some_and(|source| {
                self.permanent_position(&source.instance_id)
                    .map(|(player_index, card_index)| {
                        self.state.players[player_index].battlefield[card_index]
                            .flags
                            .get(ECHO_UPKEEP_FLAG)
                            .copied()
                            .unwrap_or(false)
                    })
                    .unwrap_or_else(|| source.flags.get(ECHO_UPKEEP_FLAG).copied().unwrap_or(false))
            }),
            Some("isPrepared") => source.is_some_and(|source| {
                self.permanent_position(&source.instance_id)
                    .map(|(player_index, card_index)| {
                        self.state.players[player_index].battlefield[card_index]
                            .flags
                            .get("prepared")
                            .copied()
                            .unwrap_or(false)
                    })
                    .unwrap_or_else(|| source.flags.get("prepared").copied().unwrap_or(false))
            }),
            Some("hasCardType") => {
                let Some(expected_type) = condition["value"].as_str() else {
                    return false;
                };
                source.is_some_and(|source| {
                    self.permanent_position(&source.instance_id)
                        .map(|(player_index, card_index)| {
                            has_card_type(
                                &self.state.players[player_index].battlefield[card_index]
                                    .definition,
                                expected_type,
                            )
                        })
                        .unwrap_or_else(|| has_card_type(&source.definition, expected_type))
                })
            }
            Some("sorceryTiming") => {
                let jace_instant_override = source.is_some_and(|source| {
                    source.controller == controller_id
                        && has_card_type(&source.definition, "Planeswalker")
                        && type_line_contains(&source.definition.type_line, "Jace")
                        && self.state.rule_modifiers.iter().any(|modifier| {
                            value_kind(modifier) == Some("jaceLoyaltyAtInstantSpeed")
                                && modifier["playerId"].as_str() == Some(controller_id)
                                && modifier["expiresAfterTurn"].as_u64()
                                    == Some(u64::from(self.state.turn_number))
                        })
                });
                jace_instant_override
                    || self.player_index(controller_id).is_ok_and(|player_index| {
                        player_index == self.state.active_player
                            && matches!(
                                self.state.step,
                                GameStep::PrecombatMain | GameStep::PostcombatMain
                            )
                            && self.state.stack.is_empty()
                    })
            }
            // CR 702.49a/509.1h: an unblocked attacker you control exists,
            // read through the shared block-status atom.
            Some("ninjutsuTiming") => self.state.combat.attackers.iter().any(|attacker| {
                self.permanent_position(&attacker.attacker_id).is_some_and(
                    |(player_index, card_index)| {
                        let permanent = &self.state.players[player_index].battlefield[card_index];
                        permanent.controller == controller_id
                            && self.combat_block_status_matches(permanent, "isUnblockedAttacker")
                                == Some(true)
                    },
                )
            }),
            Some("duringControllerMainPhase") => {
                self.state.players[self.state.active_player].id == controller_id
                    && matches!(
                        self.state.step,
                        GameStep::PrecombatMain | GameStep::PostcombatMain
                    )
            }
            Some("duringControllerTurn") => {
                self.state.players[self.state.active_player].id == controller_id
            }
            Some("duringSteps") => {
                activated_rule_execution::during_steps_holds(&self.state.step, condition)
            }
            Some("isTapped") => source.is_some_and(|source| {
                self.permanent_position(&source.instance_id).is_some_and(
                    |(player_index, card_index)| {
                        self.state.players[player_index].battlefield[card_index].tapped
                    },
                )
            }),
            Some("isBlocking") => source.is_some_and(|source| {
                self.state
                    .combat
                    .blockers
                    .iter()
                    .any(|blocker| blocker.blocker_id == source.instance_id)
            }),
            Some("isAttacking") => {
                source.is_some_and(|source| source.flags.get("attacking").copied().unwrap_or(false))
            }
            Some("classLevelIs") => {
                let expected = integer_value(&condition["value"]).unwrap_or(1);
                source.is_some_and(|source| {
                    self.permanent_position(&source.instance_id)
                        .map(|(player_index, card_index)| {
                            self.state.players[player_index].battlefield[card_index]
                                .counters
                                .get("classLevel")
                                .copied()
                                .unwrap_or(1)
                        })
                        .unwrap_or(1)
                        == expected
                })
            }
            Some("delirium") => {
                let player_id = match value_kind(&condition["player"]) {
                    Some("controller") | None => controller_id,
                    _ => return false,
                };
                let Ok(player_index) = self.player_index(player_id) else {
                    return false;
                };
                self.state.players[player_index]
                    .graveyard
                    .iter()
                    .flat_map(|card| {
                        card.definition
                            .type_line
                            .split(" - ")
                            .next()
                            .unwrap_or_default()
                            .split_whitespace()
                    })
                    .filter(|card_type| {
                        matches!(
                            card_type.to_ascii_lowercase().as_str(),
                            "artifact"
                                | "battle"
                                | "creature"
                                | "enchantment"
                                | "instant"
                                | "kindred"
                                | "land"
                                | "planeswalker"
                                | "sorcery"
                        )
                    })
                    .map(|card_type| card_type.to_ascii_lowercase())
                    .collect::<BTreeSet<_>>()
                    .len()
                    >= 4
            }
            Some("completedDungeon") => self.state.events.iter().any(|event| {
                event.kind == "dungeonRoomEntered"
                    && event.player_id.as_deref() == Some(controller_id)
                    && event.detail["completed"].as_bool() == Some(true)
                    && condition["name"].as_str().is_none_or(|name| {
                        event.detail["dungeon"]
                            .as_str()
                            .is_some_and(|completed| completed.eq_ignore_ascii_case(name))
                    })
            }),
            Some("targetsShareCreatureType") => {
                let cards = condition["targets"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .filter_map(|decision_id| decisions.get(decision_id))
                    .filter_map(|selection| selection.as_array()?.first())
                    .filter_map(|target| serde_json::from_value::<TargetRef>(target.clone()).ok())
                    .filter_map(|target| match target {
                        TargetRef::Permanent { instance_id } => {
                            let (player_index, card_index) =
                                self.permanent_position(&instance_id)?;
                            Some(
                                self.state.players[player_index].battlefield[card_index]
                                    .definition
                                    .type_line
                                    .split(" - ")
                                    .nth(1)
                                    .unwrap_or_default()
                                    .split_whitespace()
                                    .map(ToOwned::to_owned)
                                    .collect::<BTreeSet<_>>(),
                            )
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                cards.len() == 2 && !cards[0].is_disjoint(&cards[1])
            }
            Some("controllerIsBeingAttacked") => self.state.combat.attackers.iter().any(|attack| {
                matches!(
                    &attack.defender,
                    TargetRef::Player { player_id } if player_id == controller_id
                )
            }),
            Some("sourceAttackingAlone") => {
                source.is_some_and(|source| self.permanent_is_attacking_alone(source))
            }
            Some("controlledCreatureAttackingAlone") => {
                self.state
                    .combat
                    .attackers
                    .iter()
                    .filter(|assignment| {
                        self.permanent_position(&assignment.attacker_id)
                            .is_some_and(|(player_index, card_index)| {
                                self.state.players[player_index].battlefield[card_index].controller
                                    == controller_id
                            })
                    })
                    .count()
                    == 1
            }
            Some(kind) if state_condition_atoms::owns(kind) => {
                self.state_condition_atom_with_source(condition, controller_id, source, decisions)
            }
            _ => false,
        }
    }
}
