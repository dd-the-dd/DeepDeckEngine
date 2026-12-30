//! Runtime numeric expressions and their materialization.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn runtime_numeric_expression(
        &self,
        expression: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Option<i32> {
        // `up to one target`, with none chosen (CR 601.2c): the effect has no
        // object to measure, so the number is 0 (CR 107.2), and the rest of
        // the ability still resolves.
        if value_kind(&expression["object"]) == Some("chosenTarget")
            && expression["object"]["id"]
                .as_str()
                .is_some_and(|slot| optional_target_left_empty(slot, stack_object, decisions))
        {
            return Some(0);
        }
        if let Some(value) = integer_value(expression) {
            return Some(value);
        }
        // `other` naming the triggering event's object (CR 603.4).
        if let Some(value) =
            self.count_excluding_event_object(expression, stack_object, bindings, decisions)
        {
            return value;
        }
        if let Some(value) =
            self.runtime_numeric_aggregate(expression, stack_object, bindings, decisions)
        {
            return value;
        }
        if let Some(value) =
            self.resolution_record_numeric(expression, stack_object, bindings, decisions)
        {
            return value;
        }
        if let Some(value) = self.runtime_numeric_quantity(expression, stack_object, bindings) {
            return value;
        }
        if let Some(value) = random_outcome::random_outcome_value(expression, bindings) {
            return Some(value);
        }
        if let Some(value) = choice_procedures::vote_reader_value(expression, bindings) {
            return value;
        }
        if let Some(value) = self.member_record_numeric(expression, stack_object, bindings) {
            return value;
        }
        if let Some(value) = self.bound_object_numeric_read(expression, bindings, decisions) {
            return value;
        }
        if let Some(count) =
            self.runtime_related_permanent_count(expression, stack_object, bindings, decisions)
        {
            return count;
        }
        // An event object: live while it is the same incarnation, else its
        // last known characteristics (CR 400.7, 608.2h).
        if matches!(
            value_kind(&expression["object"]),
            Some("triggeringPermanent" | "observedEventObject")
        ) && let Some(value) = self.event_object_numeric(expression, stack_object)
        {
            return value;
        }
        if value_kind(&expression["object"]) == Some("chosenTarget")
            && let Some(target_id) = expression["object"]["id"].as_str()
            && matches!(
                stack_object.targets.get(target_id),
                Some(TargetRef::Permanent { .. })
            )
        {
            let property = match value_kind(expression) {
                Some("manaValueOf") => Some(object_lki::TargetNumericProperty::ManaValue),
                Some("powerOf") => Some(object_lki::TargetNumericProperty::Power),
                Some("toughnessOf") => Some(object_lki::TargetNumericProperty::Toughness),
                _ => None,
            };
            if let Some(property) = property {
                return self
                    .read_chosen_target_numeric(property, stack_object, target_id)
                    .ok();
            }
        }
        match value_kind(expression) {
            Some("countTurnsTaken") => {
                let player_id =
                    self.resolve_player(&expression["player"], stack_object, bindings)?;
                Some(count_turns_taken(&self.state.events, &player_id))
            }
            Some("countManaSymbolsInTriggeringSpell") => {
                let required_symbol = expression["symbol"].as_str()?;
                let mana_cost = decisions["triggeringSpellManaCost"].as_str()?;
                Some(
                    parse_mana_symbols(mana_cost)
                        .iter()
                        .filter(|symbol| symbol.split('/').any(|part| part == required_symbol))
                        .count() as i32,
                )
            }
            Some("countAttackingCreatures") => {
                let player_id =
                    self.resolve_player(&expression["player"], stack_object, bindings)?;
                Some(
                    self.state
                        .combat
                        .attackers
                        .iter()
                        .filter(|assignment| {
                            self.permanent_position(&assignment.attacker_id)
                                .is_some_and(|(player_index, card_index)| {
                                    let permanent =
                                        &self.state.players[player_index].battlefield[card_index];
                                    permanent.controller == player_id
                                        && self.permanent_is_creature(permanent)
                                })
                        })
                        .count() as i32,
                )
            }
            Some("negate") => self
                .runtime_numeric_expression(
                    &expression["operand"],
                    stack_object,
                    bindings,
                    decisions,
                )
                .map(|value| value.saturating_neg()),
            Some("countDistinctPowers" | "countDistinctColors") => {
                let player_id =
                    self.resolve_player(&expression["player"], stack_object, bindings)?;
                let player_index = self.player_index(&player_id).ok()?;
                if value_kind(expression) == Some("countDistinctPowers") {
                    Some(
                        self.state.players[player_index]
                            .battlefield
                            .iter()
                            .filter(|permanent| {
                                self.permanent_state_matches(permanent, &expression["where"])
                            })
                            .filter(|permanent| {
                                !expression["excludeSource"].as_bool().unwrap_or(false)
                                    || permanent.instance_id != stack_object.card.instance_id
                            })
                            .map(|permanent| self.current_power(permanent))
                            .collect::<BTreeSet<_>>()
                            .len() as i32,
                    )
                } else {
                    Some(
                        self.state.players[player_index]
                            .battlefield
                            .iter()
                            .filter(|permanent| {
                                self.permanent_state_matches(permanent, &expression["where"])
                            })
                            .filter(|permanent| {
                                !expression["excludeSource"].as_bool().unwrap_or(false)
                                    || permanent.instance_id != stack_object.card.instance_id
                            })
                            .flat_map(|permanent| card_color_symbols(&permanent.definition))
                            .collect::<BTreeSet<_>>()
                            .len() as i32,
                    )
                }
            }
            Some("countEvents" | "countEventsThisTurn" | "countEventsPreviousTurn") => {
                self.runtime_event_history_count(expression, stack_object, bindings)
            }
            Some("sumEventValuesThisTurn") => {
                let player_id =
                    self.resolve_player(&expression["player"], stack_object, bindings)?;
                let event_kind = expression["eventKind"].as_str()?;
                let detail_field = expression["detailField"].as_str()?;
                Some(
                    self.state
                        .events
                        .iter()
                        .filter(|event| event.turn_number == self.state.turn_number)
                        .filter(|event| event.kind == event_kind)
                        .filter(|event| event.player_id.as_deref() == Some(player_id.as_str()))
                        .filter(|event| {
                            expression["excludeSource"].as_bool() != Some(true)
                                || event.card_instance_id.as_deref()
                                    != Some(stack_object.card.instance_id.as_str())
                        })
                        // `it has dealt N damage to that player this turn`
                        // (CR 120.1): only the records whose damage source
                        // is the ability's source.
                        .filter(|event| {
                            value_kind(&expression["sourceObject"]) != Some("self")
                                || event.detail["source"].as_str()
                                    == Some(stack_object.card.instance_id.as_str())
                        })
                        .filter_map(|event| event.detail[detail_field].as_i64())
                        .filter_map(|value| i32::try_from(value).ok())
                        .fold(0_i32, i32::saturating_add),
                )
            }
            Some("add" | "subtract") => self
                .runtime_numeric_expression(&expression["left"], stack_object, bindings, decisions)
                .zip(self.runtime_numeric_expression(
                    &expression["right"],
                    stack_object,
                    bindings,
                    decisions,
                ))
                .map(|(left, right)| {
                    if value_kind(expression) == Some("add") {
                        left.saturating_add(right)
                    } else {
                        left.saturating_sub(right)
                    }
                }),
            Some("absoluteDifference") => self
                .runtime_numeric_expression(&expression["left"], stack_object, bindings, decisions)
                .zip(self.runtime_numeric_expression(
                    &expression["right"],
                    stack_object,
                    bindings,
                    decisions,
                ))
                .map(|(left, right)| left.abs_diff(right).min(i32::MAX as u32) as i32),
            Some("powerDifferenceOfChosenObjects") => {
                let decision_id = expression["decisionId"].as_str()?;
                let mut powers = stack_object
                    .targets
                    .iter()
                    .filter(|(target_id, _)| {
                        target_id.as_str() == decision_id
                            || target_id.starts_with(&format!("{decision_id}:"))
                    })
                    .filter_map(|(_, target)| match target {
                        TargetRef::Permanent { instance_id } => self
                            .permanent_position(instance_id)
                            .map(|(player_index, card_index)| {
                                self.current_power(
                                    &self.state.players[player_index].battlefield[card_index],
                                )
                            }),
                        _ => None,
                    });
                let first = powers.next()?;
                let second = powers.next()?;
                Some(first.abs_diff(second).min(i32::MAX as u32) as i32)
            }
            Some("countBoundObjects") => {
                match bindings.get(expression["binding"].as_str()?) {
                    Some(RuntimeBinding::Objects(objects)) => i32::try_from(objects.len()).ok(),
                    Some(RuntimeBinding::Target(_)) => Some(1),
                    Some(_) => None,
                    // CR 608.2c: an instruction that was not performed (a
                    // declined permission, a false gate) bound nothing and
                    // affected no object; only a reader that states it
                    // (`absentIsZero`) counts that absence as zero.
                    None if expression["absentIsZero"].as_bool() == Some(true) => Some(0),
                    None => None,
                }
            }
            Some("multiply") => self
                .runtime_numeric_expression(
                    expression.get("left").unwrap_or(&expression["value"]),
                    stack_object,
                    bindings,
                    decisions,
                )
                .zip(self.runtime_numeric_expression(
                    expression.get("right").unwrap_or(&expression["factor"]),
                    stack_object,
                    bindings,
                    decisions,
                ))
                .map(|(value, factor)| value.saturating_mul(factor)),
            Some("divide") => self
                .runtime_numeric_expression(&expression["left"], stack_object, bindings, decisions)
                .zip(self.runtime_numeric_expression(
                    &expression["right"],
                    stack_object,
                    bindings,
                    decisions,
                ))
                .and_then(|(left, right)| divide_integer(left, right, &expression["round"])),
            Some("countPermanents")
                if rule_contains_kind(&expression["where"], "chosenCreatureType") =>
            {
                let player_id = expression
                    .get("player")
                    .and_then(|player| self.resolve_player(player, stack_object, bindings))
                    .unwrap_or_else(|| stack_object.controller.clone());
                let player_index = self.player_index(&player_id).ok()?;
                let count = i32::try_from(
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|card| {
                            matches_card_filter_with_decisions(
                                &card.definition,
                                &expression["where"],
                                decisions,
                            )
                        })
                        .count(),
                )
                .ok()?;
                if expression["excludeSource"].as_bool() == Some(true) {
                    self.exclude_current_source_from_count(
                        count,
                        Some(&stack_object.card),
                        source_lki::source_has_departed(stack_object),
                        |current, current_player| {
                            current_player == player_id
                                && matches_card_filter_with_decisions(
                                    &current.definition,
                                    &expression["where"],
                                    decisions,
                                )
                        },
                    )
                } else {
                    Some(count)
                }
            }
            Some(
                "countPermanents"
                | "countPermanentsControlledByOpponents"
                | "greatestSharedCreatureTypeCount"
                | "countCards"
                | "countDistinctCardTypes"
                | "countDistinctPermanentNames"
                | "domainCount"
                | "countPlayerCounters"
                | "greatestPower"
                | "greatestToughness"
                | "greatestManaValue"
                | "greatestOpponentPermanentCount"
                | "sumManaValues"
                | "manaPoolSize"
                | "manaPoolSymbolCount",
            ) => {
                let player_id = expression
                    .get("player")
                    .or_else(|| expression.get("zone").and_then(|zone| zone.get("player")))
                    .and_then(|player| self.resolve_player(player, stack_object, bindings))
                    .unwrap_or_else(|| stack_object.controller.clone());
                if value_kind(expression) == Some("countPermanentsControlledByOpponents") {
                    return Some(
                        self.state
                            .players
                            .iter()
                            .filter(|player| !player.has_lost && player.id != player_id)
                            .flat_map(|player| player.battlefield.iter())
                            .filter(|card| self.permanent_state_matches(card, &expression["where"]))
                            .count() as i32,
                    );
                }
                let value = self.numeric_expression(expression, &player_id)?;
                if value_kind(expression) == Some("countPermanents")
                    && expression["excludeSource"].as_bool() == Some(true)
                {
                    self.exclude_current_source_from_count(
                        value,
                        Some(&stack_object.card),
                        source_lki::source_has_departed(stack_object),
                        |current, current_player| {
                            let player_in_scope =
                                if expression["allPlayers"].as_bool() == Some(true) {
                                    self.player_index(current_player)
                                        .ok()
                                        .is_some_and(|index| !self.state.players[index].has_lost)
                                } else {
                                    current_player == player_id
                                };
                            let ownership_matches = match expression["ownership"].as_str() {
                                Some("owned") => current.owner == player_id,
                                Some("notOwned") => current.owner != player_id,
                                _ => true,
                            };
                            player_in_scope
                                && ownership_matches
                                && self.permanent_state_matches(current, &expression["where"])
                        },
                    )
                } else {
                    Some(value)
                }
            }
            Some("countPlaneswalkerTypes") => {
                let player_id = self
                    .resolve_player(&expression["player"], stack_object, bindings)
                    .unwrap_or_else(|| stack_object.controller.clone());
                let player_index = self.player_index(&player_id).ok()?;
                let types = self.state.players[player_index]
                    .battlefield
                    .iter()
                    .filter(|card| has_card_type(&card.definition, "Planeswalker"))
                    .flat_map(|card| {
                        card.definition
                            .type_line
                            .split_once(" - ")
                            .map(|(_, subtypes)| {
                                subtypes
                                    .split_whitespace()
                                    .map(str::to_string)
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default()
                    })
                    .collect::<BTreeSet<_>>();
                i32::try_from(types.len()).ok()
            }
            Some("triggeringPermanentCounterCount") => {
                stack_object.decisions["triggeringPermanentCounterCount"]
                    .as_i64()
                    .and_then(|value| i32::try_from(value).ok())
            }
            Some("deadPermanentPower") => stack_object.decisions["deadPermanentPower"]
                .as_i64()
                .and_then(|value| i32::try_from(value).ok()),
            Some("countOpponents" | "countOpponentsAttackedThisCombat") => {
                self.numeric_expression(expression, &stack_object.controller)
            }
            // CR 700.5: the devotion of the player the expression names; the
            // total power of the creatures that player controls (`creatures
            // you control have total power N or greater`).
            Some("devotion" | "sumPowers") => {
                let player = self.resolve_player(&expression["player"], stack_object, bindings)?;
                self.numeric_expression(expression, &player)
            }
            Some("sourceCastXValue") => {
                self.source_cast_x_value(&stack_object.card.instance_id, decisions)
            }
            Some("countOpponentsWithPermanent") => {
                let controller = expression
                    .get("player")
                    .and_then(|player| self.resolve_player(player, stack_object, bindings))
                    .unwrap_or_else(|| stack_object.controller.clone());
                Some(
                    self.state
                        .players
                        .iter()
                        .filter(|player| !player.has_lost && player.id != controller)
                        .filter(|player| {
                            player.battlefield.iter().any(|permanent| {
                                self.permanent_matches_effective_filter(
                                    permanent,
                                    &expression["where"],
                                )
                            })
                        })
                        .count() as i32,
                )
            }
            Some("countPlayers") => i32::try_from(
                self.state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost)
                    .count(),
            )
            .ok(),
            Some("minimumHandSize" | "greatestHandSize" | "greatestOpponentHandSize") => {
                self.numeric_expression(expression, &stack_object.controller)
            }
            // The life history of the player the rule names (CR 119.3): an
            // unresolved player refuses instead of reading the controller's.
            Some("lifeGainedThisTurn" | "lifeLostThisTurn") => {
                let player_id = match expression.get("player") {
                    Some(player) => self.resolve_player(player, stack_object, bindings)?,
                    None => stack_object.controller.clone(),
                };
                self.numeric_expression(expression, &player_id)
            }
            Some("countPlayerZonesByCardCount") => {
                self.numeric_expression(expression, &stack_object.controller)
            }
            Some("lifeTotal") => {
                let player_id = expression
                    .get("player")
                    .and_then(|player| self.resolve_player(player, stack_object, bindings))
                    .unwrap_or_else(|| stack_object.controller.clone());
                self.numeric_expression(
                    &json!({
                        "kind": "lifeTotal",
                        "player": { "kind": "controller" },
                    }),
                    &player_id,
                )
            }
            Some("countCounters") => {
                let instance_id = match value_kind(&expression["object"]) {
                    Some("self" | "abilitySource") => stack_object.card.instance_id.clone(),
                    _ => self
                        .resolve_target(&expression["object"], stack_object, bindings)
                        .and_then(|target| match target {
                            TargetRef::Permanent { instance_id } => Some(instance_id),
                            _ => None,
                        })?,
                };
                self.permanent_position(&instance_id)
                    .map(|(player_index, card_index)| {
                        let counters =
                            &self.state.players[player_index].battlefield[card_index].counters;
                        expression["counter"].as_str().map_or_else(
                            || counters.values().copied().sum(),
                            |counter| counters.get(counter).copied().unwrap_or(0),
                        )
                    })
                    .or_else(|| {
                        let counters = &stack_object.card.counters;
                        Some(expression["counter"].as_str().map_or_else(
                            || counters.values().copied().sum(),
                            |counter| counters.get(counter).copied().unwrap_or(0),
                        ))
                    })
            }
            Some("countAttachments") => self.numeric_expression_with_source_and_decisions(
                expression,
                &stack_object.controller,
                Some(&stack_object.card),
                decisions,
            ),
            Some("abilitySourceLastKnownPower") => {
                let triggering_source_matches = stack_object.decisions["triggeringPermanentId"]
                    .as_str()
                    == Some(stack_object.card.instance_id.as_str());
                if triggering_source_matches {
                    stack_object.decisions["triggeringPermanentPower"]
                        .as_i64()
                        .and_then(|value| i32::try_from(value).ok())
                } else {
                    self.permanent_position(&stack_object.card.instance_id).map(
                        |(player_index, card_index)| {
                            self.current_power(
                                &self.state.players[player_index].battlefield[card_index],
                            )
                        },
                    )
                }
            }
            Some("powerOf" | "toughnessOf") => match value_kind(&expression["object"]) {
                Some("self" | "abilitySource") => {
                    let live_source = self.permanent_position(&stack_object.card.instance_id).map(
                        |(player_index, card_index)| {
                            &self.state.players[player_index].battlefield[card_index]
                        },
                    );
                    numeric_evaluation::evaluate_source_property(
                        value_kind(expression)?,
                        live_source,
                        stack_object,
                        |source| self.current_power(source),
                        |source| self.current_toughness(source),
                    )
                }
                _ => {
                    let TargetRef::Permanent { instance_id } =
                        self.resolve_target(&expression["object"], stack_object, bindings)?
                    else {
                        return self.card_reference_printed_stat(
                            expression,
                            stack_object,
                            bindings,
                        );
                    };
                    self.permanent_position(&instance_id)
                        .map(|(player_index, card_index)| {
                            let permanent =
                                &self.state.players[player_index].battlefield[card_index];
                            if value_kind(expression) == Some("powerOf") {
                                self.current_power(permanent)
                            } else {
                                self.current_toughness(permanent)
                            }
                        })
                }
            },
            Some("counterCountOf") => {
                let counter = expression["counter"].as_str()?;
                let permanent = match value_kind(&expression["object"]) {
                    Some("self" | "abilitySource") => self
                        .permanent_position(&stack_object.card.instance_id)
                        .map(|(player_index, card_index)| {
                            &self.state.players[player_index].battlefield[card_index]
                        })
                        .or(Some(&stack_object.card)),
                    _ => {
                        let TargetRef::Permanent { instance_id } =
                            self.resolve_target(&expression["object"], stack_object, bindings)?
                        else {
                            return None;
                        };
                        self.permanent_position(&instance_id)
                            .map(|(player_index, card_index)| {
                                &self.state.players[player_index].battlefield[card_index]
                            })
                    }
                }?;
                permanent.counters.get(counter).copied().or(Some(0))
            }
            Some("manaValueOf") => {
                let target = self.resolve_target(&expression["object"], stack_object, bindings)?;
                match target {
                    TargetRef::Permanent { instance_id } => self
                        .permanent_position(&instance_id)
                        .map(|(player_index, card_index)| {
                            mana_value(
                                &self.state.players[player_index].battlefield[card_index]
                                    .definition,
                            )
                        }),
                    TargetRef::Card { instance_id } => self
                        .card_outside_battlefield(&instance_id)
                        .map(|card| mana_value(&card.definition)),
                    TargetRef::StackObject { stack_id } => self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == stack_id)
                        // CR 202.3e: X on the stack is the announced value.
                        .map(|object| {
                            mana_value_with_decisions(&object.card.definition, &object.decisions)
                        }),
                    TargetRef::Player { .. } => None,
                }
            }
            Some("boundValue") => expression["id"]
                .as_str()
                .and_then(|id| bindings.get(id))
                .and_then(|binding| match binding {
                    RuntimeBinding::Integer(value) => Some(*value),
                    RuntimeBinding::Objects(objects) => i32::try_from(objects.len()).ok(),
                    _ => None,
                }),
            Some("decisionResult") => expression["decisionId"]
                .as_str()
                .and_then(|id| decisions.get(id))
                .and_then(|value| {
                    value
                        .as_i64()
                        .and_then(|value| i32::try_from(value).ok())
                        .or_else(|| self.deferred_card_characteristic(value))
                }),
            Some("triggeringSpellManaValue") => decisions
                .get("triggeringSpellManaValue")
                .and_then(Value::as_i64)
                .and_then(|value| i32::try_from(value).ok()),
            Some("triggeringSpellManaSpent") => decisions
                .get("triggeringSpellManaSpent")
                .and_then(Value::as_i64)
                .and_then(|value| i32::try_from(value).ok()),
            Some("manaSpentToCastSource") => Some(mana_spent_from_cast_decisions(decisions)),
            Some("manaSpentToCast") => self.runtime_mana_spent_to_cast(expression, stack_object),
            Some("kickCount") => Some(casting_cost::kick_count(
                expression,
                Some(&stack_object.card),
                stack_object_is_spell(stack_object).then_some(&stack_object.decisions),
            )),
            Some("additionalCostPaymentCount") => {
                Some(casting_cost::additional_cost_payment_count(
                    Some(&stack_object.card),
                    stack_object_is_spell(stack_object).then_some(&stack_object.decisions),
                ))
            }
            Some("opponentExtremum") => {
                let anchor = self.resolve_player(&expression["player"], stack_object, bindings)?;
                self.opponent_extremum(expression, &anchor)
            }
            Some("colorsOfManaSpentToCastSource") => {
                Some(mana_colors_spent_from_cast_decisions(decisions))
            }
            Some("countDecisionCardsMatching") => {
                let decision_id = expression["decisionId"].as_str()?;
                let count = decisions
                    .get(decision_id)?
                    .as_array()?
                    .iter()
                    .filter_map(Value::as_str)
                    .filter_map(|instance_id| self.card_outside_battlefield(instance_id))
                    .filter(|card| matches_card_filter(&card.definition, &expression["where"]))
                    .count();
                i32::try_from(count).ok()
            }
            Some("countObjects") => self
                .resolve_runtime_object_ids(
                    &expression["objects"],
                    stack_object,
                    bindings,
                    decisions,
                )
                .and_then(|objects| i32::try_from(objects.len()).ok()),
            Some("maximumManaValue") => self
                .resolve_object_ids(&expression["collection"], bindings, decisions)
                .and_then(|objects| {
                    objects
                        .iter()
                        .filter_map(|instance_id| {
                            self.permanent_position(instance_id)
                                .map(|(player_index, card_index)| {
                                    &self.state.players[player_index].battlefield[card_index]
                                })
                                .or_else(|| self.card_outside_battlefield(instance_id))
                                .or_else(|| {
                                    self.state
                                        .stack
                                        .iter()
                                        .find(|object| object.card.instance_id == *instance_id)
                                        .map(|object| &object.card)
                                })
                                .map(|card| mana_value(&card.definition))
                        })
                        .max()
                }),
            Some("minimum" | "maximum") => {
                let values = expression["operands"]
                    .as_array()?
                    .iter()
                    .map(|operand| {
                        self.runtime_numeric_expression(operand, stack_object, bindings, decisions)
                    })
                    .collect::<Option<Vec<_>>>()?;
                if value_kind(expression) == Some("minimum") {
                    values.into_iter().min()
                } else {
                    values.into_iter().max()
                }
            }
            Some("conditionalValue") => {
                let branch = if self.condition_value(
                    &expression["condition"],
                    &stack_object.controller,
                    decisions,
                ) {
                    &expression["ifTrue"]
                } else {
                    &expression["ifFalse"]
                };
                self.runtime_numeric_expression(branch, stack_object, bindings, decisions)
            }
            _ => None,
        }
    }

    pub(in crate::engine) fn materialize_runtime_numeric_expressions(
        &self,
        value: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Value {
        if value_kind(value).is_some()
            && numeric_expression_supported(value)
            && let Some(result) =
                self.runtime_numeric_expression(value, stack_object, bindings, decisions)
        {
            return json!({ "kind": "integer", "value": result });
        }
        match value {
            Value::Array(values) => Value::Array(
                values
                    .iter()
                    .map(|nested| {
                        self.materialize_runtime_numeric_expressions(
                            nested,
                            stack_object,
                            bindings,
                            decisions,
                        )
                    })
                    .collect(),
            ),
            Value::Object(object) => Value::Object(
                object
                    .iter()
                    .map(|(key, nested)| {
                        (
                            key.clone(),
                            self.materialize_runtime_numeric_expressions(
                                nested,
                                stack_object,
                                bindings,
                                decisions,
                            ),
                        )
                    })
                    .collect(),
            ),
            _ => value.clone(),
        }
    }

    fn value_references_transient_runtime_binding(value: &Value) -> bool {
        if matches!(
            value_kind(value),
            Some(
                "boundObjects"
                    | "singleBoundObject"
                    | "boundValue"
                    | "randomOutcomeValue"
                    | "recordedMemberValue"
                    | "greatestRecordedMemberValue"
                    | "totalRecordedMemberValue"
                    | "countBoundObjects"
                    | "decisionResult"
                    | "countDecisionCardsMatching"
                    | "triggeringPermanentCounterCount"
                    | "deadPermanentPower"
                    | "countManaSymbolsInTriggeringSpell"
                    | "abilitySourceLastKnownPower"
                    | "triggeringSpellManaValue"
                    | "triggeringSpellManaSpent"
                    | "manaSpentToCastSource"
                    | "colorsOfManaSpentToCastSource"
                    | "sourceCastXValue"
                    | "powerDifferenceOfChosenObjects"
            )
        ) {
            return true;
        }
        match value {
            Value::Array(values) => values
                .iter()
                .any(Self::value_references_transient_runtime_binding),
            Value::Object(values) => values
                .values()
                .any(Self::value_references_transient_runtime_binding),
            _ => false,
        }
    }

    /// Freezes only numeric values backed by transient effect bindings before
    /// a reflexive ability leaves the resolving effect's binding scope. Live
    /// game-state expressions remain in the nested rule and are evaluated by
    /// the intervening-if check both when the trigger is created and resolves.
    pub(in crate::engine) fn materialize_reflexive_numeric_expressions(
        &self,
        value: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Value {
        if value_kind(value).is_some()
            && numeric_expression_supported(value)
            && Self::value_references_transient_runtime_binding(value)
            && let Some(result) =
                self.runtime_numeric_expression(value, stack_object, bindings, decisions)
        {
            return json!({ "kind": "integer", "value": result });
        }
        match value {
            Value::Array(values) => Value::Array(
                values
                    .iter()
                    .map(|nested| {
                        self.materialize_reflexive_numeric_expressions(
                            nested,
                            stack_object,
                            bindings,
                            decisions,
                        )
                    })
                    .collect(),
            ),
            Value::Object(object) => Value::Object(
                object
                    .iter()
                    .map(|(key, nested)| {
                        (
                            key.clone(),
                            self.materialize_reflexive_numeric_expressions(
                                nested,
                                stack_object,
                                bindings,
                                decisions,
                            ),
                        )
                    })
                    .collect(),
            ),
            _ => value.clone(),
        }
    }
}

/// Whether the player declared no target for this slot: the committed empty
/// selection, never a slot nobody declared.
fn optional_target_left_empty(
    slot: &str,
    stack_object: &StackObject,
    decisions: &BTreeMap<String, Value>,
) -> bool {
    !stack_object.targets.contains_key(slot)
        && decisions
            .get(slot)
            .or_else(|| stack_object.decisions.get(slot))
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty)
}
