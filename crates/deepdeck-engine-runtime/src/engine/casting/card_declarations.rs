//! Reading the declarations of a card cast or played from a zone.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn read_card_declarations_with_budget<E, B>(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        casting_source: Option<&CardInstance>,
        resolve_budget: &mut B,
    ) -> Result<Vec<CastingDeclaration>, declaration_result::DeclarationReadFailure<E>>
    where
        B: FnMut(&str, Option<&CardDefinition>) -> Result<usize, E>,
    {
        use declaration_result::DeclarationReadFailure as Failure;

        let started = Instant::now();
        fn mode_selections(
            options: &[Value],
            minimum: usize,
            maximum: usize,
            allow_repeated: bool,
        ) -> Vec<Value> {
            fn choose(
                options: &[Value],
                start: usize,
                remaining: usize,
                allow_repeated: bool,
                selected: &mut Vec<Value>,
                selections: &mut Vec<Value>,
            ) {
                if remaining == 0 {
                    selections.push(Value::Array(selected.clone()));
                    return;
                }
                for index in start..options.len() {
                    selected.push(options[index].clone());
                    choose(
                        options,
                        if allow_repeated { index } else { index + 1 },
                        remaining - 1,
                        allow_repeated,
                        selected,
                        selections,
                    );
                    selected.pop();
                    if selections.len() >= MAX_DECLARATION_OPTIONS {
                        return;
                    }
                }
            }

            let mut selections = Vec::new();
            let maximum = if allow_repeated {
                maximum
            } else {
                maximum.min(options.len())
            };
            for count in minimum..=maximum {
                choose(
                    options,
                    0,
                    count,
                    allow_repeated,
                    &mut Vec::new(),
                    &mut selections,
                );
                if selections.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            selections
        }

        let mut assignments = vec![CastingDeclaration {
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
            target_order: Vec::new(),
        }];
        if is_room_definition(card) {
            assignments = room_mana_costs(card)
                .iter()
                .enumerate()
                .map(|(door_index, _)| CastingDeclaration {
                    decisions: BTreeMap::from([("roomDoor".to_string(), Value::from(door_index))]),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                })
                .collect();
        }
        let has_explicit_x_declaration = card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("spellAbility"))
            .any(|rule| {
                rule["declaration"]["decisions"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|decision| {
                        decision["id"].as_str() == Some("xValue")
                            && value_kind(decision) == Some("chooseNumber")
                    })
            });
        if card.mana_cost.contains("{X}") && !has_explicit_x_declaration {
            let maximum = resolve_budget(controller_id, Some(card))
                .map_err(Failure::Dependency)?
                .min(MAX_DECLARATION_OPTIONS.saturating_sub(1));
            assignments = (0..=maximum)
                .map(|x_value| CastingDeclaration {
                    decisions: BTreeMap::from([("xValue".to_string(), Value::from(x_value))]),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                })
                .collect();
        }
        if card.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("keywordAbility")
                && value_kind(&rule["ability"]) == Some("delve")
        }) {
            let graveyard_cards = self
                .player_index(controller_id)
                .ok()
                .map(|player_index| {
                    self.state.players[player_index]
                        .graveyard
                        .iter()
                        .filter(|card| {
                            casting_source
                                .is_none_or(|source| source.instance_id != card.instance_id)
                        })
                        .map(|card| card.instance_id.clone())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let mut expanded = Vec::new();
            for assignment in assignments {
                let maximum = self
                    .checked_casting_mana_costs(
                        card,
                        controller_id,
                        &assignment.decisions,
                        casting_source,
                    )
                    .map_err(Failure::Evaluation)?
                    .iter()
                    .map(|cost| mana_cost_generic_amount(cost))
                    .sum::<i32>()
                    .max(0) as usize;
                for count in 0..=maximum.min(graveyard_cards.len()) {
                    let remaining = MAX_DECLARATION_OPTIONS.saturating_sub(expanded.len());
                    if remaining == 0 {
                        break;
                    }
                    for selection in Self::resolution_selections(&graveyard_cards, count, remaining)
                    {
                        let mut paid = assignment.clone();
                        paid.decisions.insert(
                            "delveCards".to_string(),
                            Value::Array(selection.into_iter().map(Value::String).collect()),
                        );
                        expanded.push(paid);
                    }
                }
                if expanded.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            assignments = expanded;
        }
        for ability in card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("keywordAbility"))
            .filter_map(|rule| {
                kicker_ability_supported(&rule["ability"]).then_some(&rule["ability"])
            })
        {
            if ability["repeatable"].as_bool() == Some(true) {
                let budget =
                    resolve_budget(controller_id, Some(card)).map_err(Failure::Dependency)?;
                assignments = casting_cost::multikicker_declarations(assignments, ability, budget);
            } else if ability["costs"].is_array() {
                for cost in kicker_costs(ability) {
                    let Some(decision_id) = kicker_cost_decision_id(cost) else {
                        return Err(Failure::GrammarRejected);
                    };
                    let mut expanded = Vec::new();
                    for assignment in assignments {
                        let mut not_kicked = assignment.clone();
                        not_kicked
                            .decisions
                            .insert(decision_id.clone(), Value::Bool(false));
                        expanded.push(not_kicked);

                        let mut kicked = assignment;
                        kicked
                            .decisions
                            .insert(decision_id.clone(), Value::Bool(true));
                        expanded.push(kicked);
                    }
                    assignments = expanded;
                }
            } else {
                let mut expanded = Vec::new();
                for assignment in assignments {
                    let mut not_kicked = assignment.clone();
                    not_kicked
                        .decisions
                        .insert("kicked".to_string(), Value::Bool(false));
                    expanded.push(not_kicked);

                    let mut kicked = assignment;
                    kicked
                        .decisions
                        .insert("kicked".to_string(), Value::Bool(true));
                    expanded.extend(self.kicker_cost_declarations(kicked, ability, controller_id));
                }
                assignments = expanded;
            }
        }
        for _ability in card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("keywordAbility"))
            .filter_map(|rule| {
                awaken_ability_supported(&rule["ability"]).then_some(&rule["ability"])
            })
        {
            let land_targets = self
                .target_candidates(
                    controller_id,
                    &json!({
                        "kind": "permanents",
                        "controller": {
                            "kind": "controllerOf",
                            "object": { "kind": "self" },
                        },
                        "where": { "kind": "cardTypeContains", "value": "Land" },
                    }),
                )
                .unwrap_or_default();
            let mut expanded = Vec::new();
            for assignment in assignments {
                let mut normal = assignment.clone();
                normal
                    .decisions
                    .insert("awakened".to_string(), Value::Bool(false));
                expanded.push(normal);
                for target in &land_targets {
                    let mut awakened = assignment.clone();
                    awakened
                        .decisions
                        .insert("awakened".to_string(), Value::Bool(true));
                    awakened
                        .targets
                        .insert("awakenLand".to_string(), target.clone());
                    awakened.target_order.push("awakenLand".to_string());
                    expanded.push(awakened);
                    if expanded.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                }
                if expanded.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            assignments = expanded;
        }
        if self.card_has_improvise(card, controller_id) {
            let available_artifacts = self
                .player_index(controller_id)
                .ok()
                .map(|player_index| {
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|permanent| {
                            permanent.controller == controller_id
                                && !permanent.tapped
                                && has_card_type(&permanent.definition, "Artifact")
                        })
                        .count()
                })
                .unwrap_or(0);
            let max_count = available_artifacts.min(MAX_REPLICATE_PAYMENTS).min(
                MAX_DECLARATION_OPTIONS
                    .checked_div(assignments.len().max(1))
                    .unwrap_or(1)
                    .saturating_sub(1),
            );
            let mut expanded = Vec::new();
            for assignment in assignments {
                let generic_cost = self
                    .checked_casting_mana_costs(
                        card,
                        controller_id,
                        &assignment.decisions,
                        casting_source,
                    )
                    .map_err(Failure::Evaluation)?
                    .iter()
                    .map(|cost| mana_cost_generic_amount(cost).max(0) as usize)
                    .sum::<usize>();
                for count in 0..=max_count.min(generic_cost) {
                    let mut paid = assignment.clone();
                    paid.decisions
                        .insert("improviseCount".to_string(), Value::from(count));
                    expanded.push(paid);
                }
            }
            assignments = expanded;
        }
        if self.card_has_convoke(card, controller_id) {
            let available_creatures = self
                .player_index(controller_id)
                .ok()
                .map(|player_index| {
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|permanent| {
                            permanent.controller == controller_id
                                && !permanent.tapped
                                && self.permanent_is_creature(permanent)
                        })
                        .count()
                })
                .unwrap_or(0);
            let max_count = available_creatures.min(MAX_REPLICATE_PAYMENTS).min(
                MAX_DECLARATION_OPTIONS
                    .checked_div(assignments.len().max(1))
                    .unwrap_or(1)
                    .saturating_sub(1),
            );
            let mut expanded = Vec::new();
            for assignment in assignments {
                for count in 0..=max_count {
                    let mut paid = assignment.clone();
                    paid.decisions
                        .insert("convokeCount".to_string(), Value::from(count));
                    expanded.push(paid);
                }
            }
            assignments = expanded;
        }
        for (rule_index, ability) in card
            .printed_rules()
            .iter()
            .enumerate()
            .filter(|(_, rule)| value_kind(rule) == Some("keywordAbility"))
            .filter_map(|(rule_index, rule)| {
                teamwork_ability_supported(&rule["ability"])
                    .then_some((rule_index, &rule["ability"]))
            })
        {
            let minimum_power = integer_value(&ability["minimumPower"]).unwrap_or(0).max(0);
            let candidates = self
                .state
                .players
                .iter()
                .flat_map(|player| player.battlefield.iter())
                .filter(|permanent| {
                    permanent.controller == controller_id
                        && !permanent.tapped
                        && self.permanent_is_creature(permanent)
                })
                .map(|permanent| permanent.instance_id.clone())
                .collect::<Vec<_>>();
            let mut combinations = Vec::new();
            for count in 1..=candidates.len() {
                combinations.extend(Self::resolution_selections(
                    &candidates,
                    count,
                    MAX_DECLARATION_OPTIONS.saturating_sub(combinations.len()),
                ));
                if combinations.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            combinations.retain(|selection| {
                selection
                    .iter()
                    .filter_map(|instance_id| self.permanent_position(instance_id))
                    .map(|(player_index, card_index)| {
                        self.current_power(
                            &self.state.players[player_index].battlefield[card_index],
                        )
                    })
                    .sum::<i32>()
                    >= minimum_power
            });
            let decision_id = teamwork_decision_id(rule_index);
            let mut expanded = Vec::new();
            for assignment in assignments {
                let mut unpaid = assignment.clone();
                unpaid
                    .decisions
                    .insert(decision_id.clone(), Value::Array(Vec::new()));
                unpaid
                    .decisions
                    .entry("teamworkPaid".to_string())
                    .or_insert(Value::Bool(false));
                expanded.push(unpaid);
                for selection in &combinations {
                    if expanded.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                    let mut paid = assignment.clone();
                    paid.decisions.insert(decision_id.clone(), json!(selection));
                    paid.decisions
                        .insert("teamworkPaid".to_string(), Value::Bool(true));
                    expanded.push(paid);
                }
                if expanded.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            assignments = expanded;
        }
        for (rule_index, _) in card.printed_rules().iter().enumerate().filter(|(_, rule)| {
            value_kind(rule) == Some("keywordAbility")
                && offspring_ability_supported(&rule["ability"])
        }) {
            let decision_id = offspring_decision_id(rule_index);
            let mut expanded = Vec::new();
            for assignment in assignments {
                let mut unpaid = assignment.clone();
                unpaid
                    .decisions
                    .insert(decision_id.clone(), Value::Bool(false));
                expanded.push(unpaid);

                let mut paid = assignment;
                paid.decisions
                    .insert(decision_id.clone(), Value::Bool(true));
                expanded.push(paid);
            }
            assignments = expanded;
        }
        if card.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("keywordAbility") && gift_ability_supported(&rule["ability"])
        }) {
            let opponents = self
                .state
                .players
                .iter()
                .filter(|player| !player.has_lost && player.id != controller_id)
                .map(|player| player.id.clone())
                .collect::<Vec<_>>();
            let mut expanded = Vec::new();
            for assignment in assignments {
                let mut without_gift = assignment.clone();
                without_gift
                    .decisions
                    .insert("giftRecipient".to_string(), Value::Null);
                expanded.push(without_gift);
                for opponent_id in &opponents {
                    let mut gifted = assignment.clone();
                    gifted.decisions.insert(
                        "giftRecipient".to_string(),
                        Value::String(opponent_id.clone()),
                    );
                    expanded.push(gifted);
                }
            }
            assignments = expanded;
        }
        if let Some(ability) = card.printed_rules().iter().find_map(|rule| {
            (value_kind(rule) == Some("keywordAbility")
                && sacrifice_creature_alternative_cost_supported(&rule["ability"]))
            .then_some(&rule["ability"])
        }) {
            let candidates = self
                .player_index(controller_id)
                .ok()
                .map(|player_index| {
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|permanent| {
                            permanent.controller == controller_id
                                && self.permanent_matches_effective_filter(
                                    permanent,
                                    &ability["where"],
                                )
                        })
                        .map(|permanent| permanent.instance_id.clone())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let mut expanded = Vec::new();
            for assignment in assignments {
                let mut normal = assignment.clone();
                normal.decisions.insert(
                    "useSacrificeAlternativeCost".to_string(),
                    Value::Bool(false),
                );
                expanded.push(normal);
                for instance_id in &candidates {
                    let mut alternative = assignment.clone();
                    alternative
                        .decisions
                        .insert("useSacrificeAlternativeCost".to_string(), Value::Bool(true));
                    alternative.decisions.insert(
                        "alternativeSacrifice".to_string(),
                        Value::String(instance_id.clone()),
                    );
                    expanded.push(alternative);
                }
            }
            assignments = expanded;
        }
        if let Some(ability) = card.printed_rules().iter().find_map(|rule| {
            (value_kind(rule) == Some("keywordAbility")
                && alternative_cost_supported(&rule["ability"]))
            .then_some(&rule["ability"])
        }) {
            let life_payment = ability["costs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|cost| value_kind(cost) == Some("payLife"))
                .filter_map(|cost| integer_value(&cost["amount"]))
                .sum::<i32>();
            let exile_filter = ability["costs"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|cost| value_kind(cost) == Some("exileCard"))
                .map(|cost| &cost["where"]);
            let return_filter = ability["costs"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|cost| value_kind(cost) == Some("returnPermanentToOwnersHand"))
                .map(|cost| &cost["where"]);
            let exile_candidates = if let Some(filter) = exile_filter {
                self.player_index(controller_id)
                    .ok()
                    .into_iter()
                    .flat_map(|player_index| self.state.players[player_index].hand.iter())
                    .filter(|candidate| matches_card_filter(&candidate.definition, filter))
                    .map(|candidate| Some(candidate.instance_id.clone()))
                    .collect::<Vec<_>>()
            } else {
                vec![None]
            };
            let return_candidates = if let Some(filter) = return_filter {
                self.state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|permanent| {
                        permanent.controller == controller_id
                            && self.permanent_matches_effective_filter(permanent, filter)
                    })
                    .map(|permanent| Some(permanent.instance_id.clone()))
                    .collect::<Vec<_>>()
            } else {
                vec![None]
            };
            let can_pay_life = self
                .player_index(controller_id)
                .is_ok_and(|player_index| self.state.players[player_index].life >= life_payment);
            let condition_met = ability.get("condition").is_none_or(|condition| {
                self.condition_value(condition, controller_id, &BTreeMap::new())
            });
            let mut expanded = Vec::new();
            for assignment in assignments {
                let mut normal = assignment.clone();
                normal
                    .decisions
                    .insert("useAlternativeCost".to_string(), Value::Bool(false));
                expanded.push(normal);
                if can_pay_life && condition_met {
                    for exile_id in &exile_candidates {
                        for return_id in &return_candidates {
                            let mut alternative = assignment.clone();
                            alternative
                                .decisions
                                .insert("useAlternativeCost".to_string(), Value::Bool(true));
                            alternative
                                .decisions
                                .insert("effectiveAlternativeCost".to_string(), ability.clone());
                            if let Some(mode) = ability.get("mode").and_then(Value::as_str) {
                                alternative.decisions.insert(
                                    "alternativeCostMode".to_string(),
                                    Value::String(mode.to_string()),
                                );
                            }
                            if ability["mode"].as_str() == Some("grantedWebSlinging")
                                && let Some(mana_cost) = ability["costs"]
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                    .find(|cost| value_kind(cost) == Some("payMana"))
                                    .and_then(|cost| cost["manaCost"].as_str())
                            {
                                alternative.decisions.insert(
                                    "alternativeManaCost".to_string(),
                                    Value::String(mana_cost.to_string()),
                                );
                            }
                            if let Some(instance_id) = exile_id {
                                alternative.decisions.insert(
                                    "alternativeExileCard".to_string(),
                                    Value::String(instance_id.clone()),
                                );
                            }
                            if let Some(instance_id) = return_id {
                                alternative.decisions.insert(
                                    "alternativeReturnPermanent".to_string(),
                                    Value::String(instance_id.clone()),
                                );
                                if let Some((permanent_player, permanent_index)) =
                                    self.permanent_position(instance_id)
                                {
                                    alternative.decisions.insert(
                                        "alternativeReturnedManaValue".to_string(),
                                        Value::from(mana_value(
                                            &self.state.players[permanent_player].battlefield
                                                [permanent_index]
                                                .definition,
                                        )),
                                    );
                                }
                            }
                            expanded.push(alternative);
                        }
                    }
                }
            }
            assignments = expanded;
        }
        assignments =
            self.expand_alternative_object_declarations(controller_id, casting_source, assignments);
        for (instance_index, _) in self.replicate_costs(card, controller_id).iter().enumerate() {
            let decision_id = replicate_decision_id(instance_index);
            let max_count = MAX_REPLICATE_PAYMENTS.min(
                MAX_DECLARATION_OPTIONS
                    .checked_div(assignments.len().max(1))
                    .unwrap_or(1)
                    .saturating_sub(1),
            );
            let mut expanded = Vec::new();
            for assignment in assignments {
                for count in 0..=max_count {
                    let mut paid = assignment.clone();
                    paid.decisions
                        .insert(decision_id.clone(), Value::from(count));
                    expanded.push(paid);
                    if expanded.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                }
                if expanded.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            assignments = expanded;
        }
        for (rule_index, rule) in card.printed_rules().iter().enumerate().filter(|(_, rule)| {
            value_kind(rule) == Some("keywordAbility")
                && waterbend_ability_supported(&rule["ability"])
        }) {
            let decision_id = waterbend_decision_id(rule_index);
            let optional = rule["ability"]["optional"].as_bool().unwrap_or(false);
            let variable = rule["ability"]["cost"]["manaCost"]
                .as_str()
                .is_some_and(|cost| cost.contains("{X}"));
            let mut expanded = Vec::new();
            for assignment in assignments {
                if optional {
                    let mut unpaid = assignment.clone();
                    unpaid
                        .decisions
                        .insert(decision_id.clone(), Value::Bool(false));
                    expanded.push(unpaid);
                }
                if variable {
                    for amount in 1..=10 {
                        let mut paid = assignment.clone();
                        paid.decisions
                            .insert(decision_id.clone(), Value::Bool(true));
                        paid.decisions
                            .insert(format!("waterbendX:{rule_index}"), Value::from(amount));
                        expanded.push(paid);
                    }
                } else {
                    let mut paid = assignment;
                    paid.decisions
                        .insert(decision_id.clone(), Value::Bool(true));
                    expanded.push(paid);
                }
            }
            assignments = expanded;
        }
        if card.printed_rules().iter().any(|rule| {
            value_kind(&rule["castingInstruction"]) == Some("sacrificeHalfControlledLands")
        }) {
            let candidates = self
                .player_index(controller_id)
                .ok()
                .map(|player_index| {
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|permanent| {
                            permanent.controller == controller_id && is_land(&permanent.definition)
                        })
                        .map(|permanent| permanent.instance_id.clone())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let required = candidates.len().div_ceil(2);
            let mut expanded = Vec::new();
            for assignment in assignments {
                for selection in Self::resolution_selections(
                    &candidates,
                    required,
                    MAX_DECLARATION_OPTIONS.saturating_sub(expanded.len()),
                ) {
                    let mut next = assignment.clone();
                    next.decisions.insert(
                        "castingLandSacrifices".to_string(),
                        Value::Array(selection.into_iter().map(Value::String).collect()),
                    );
                    expanded.push(next);
                    if expanded.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                }
                if expanded.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            assignments = expanded;
        }
        let conspire_instances = self.conspire_instance_count(card, controller_id);
        let spell_colors = card_color_symbols(card);
        for conspire_index in 0..conspire_instances {
            let decision_id = format!("conspireCreatures:{conspire_index}");
            let mut expanded = Vec::new();
            for assignment in assignments {
                let mut declined = assignment.clone();
                declined
                    .decisions
                    .insert(decision_id.clone(), Value::Array(Vec::new()));
                expanded.push(declined);

                let reserved = Self::casting_reserved_permanents(&assignment.decisions);
                let candidates = self
                    .state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|permanent| {
                        permanent.controller == controller_id
                            && self.permanent_is_creature(permanent)
                            && !permanent.tapped
                            && !reserved.contains(&permanent.instance_id)
                            && !card_color_symbols(&permanent.definition).is_disjoint(&spell_colors)
                    })
                    .map(|permanent| permanent.instance_id.clone())
                    .collect::<Vec<_>>();
                for selection in Self::resolution_selections(
                    &candidates,
                    2,
                    MAX_DECLARATION_OPTIONS.saturating_sub(expanded.len()),
                ) {
                    let mut paid = assignment.clone();
                    paid.decisions.insert(
                        decision_id.clone(),
                        Value::Array(selection.into_iter().map(Value::String).collect()),
                    );
                    expanded.push(paid);
                    if expanded.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                }
                if expanded.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            assignments = expanded;
        }
        assignments = self.expand_casualty_declarations(card, controller_id, assignments);
        if let Some(enchant_ability) = card.printed_rules().iter().find_map(|rule| {
            (value_kind(rule) == Some("keywordAbility")
                && value_kind(&rule["ability"]) == Some("enchant"))
            .then_some(&rule["ability"])
        }) {
            let candidates_shape = enchant_candidates_shape(enchant_ability);
            let candidates = self
                .target_candidates(controller_id, &candidates_shape)
                .ok_or(Failure::GrammarRejected)?;
            let mut expanded = Vec::new();
            for assignment in assignments {
                for target in &candidates {
                    let mut next = assignment.clone();
                    next.targets
                        .insert("enchantTarget".to_string(), target.clone());
                    next.target_order.push("enchantTarget".to_string());
                    expanded.push(next);
                }
            }
            assignments = expanded;
        }
        if let Some(bestow_cost) = card.printed_rules().iter().find_map(|rule| {
            (value_kind(rule) == Some("keywordAbility")
                && value_kind(&rule["ability"]) == Some("bestow"))
            .then(|| rule["ability"]["manaCost"].as_str())
            .flatten()
        }) {
            let candidates = self
                .target_candidates(
                    controller_id,
                    &json!({
                        "kind": "permanents",
                        "where": { "kind": "cardTypeContains", "value": "Creature" },
                    }),
                )
                .ok_or(Failure::GrammarRejected)?;
            let mut expanded = Vec::new();
            for assignment in assignments {
                let mut creature_cast = assignment.clone();
                creature_cast
                    .decisions
                    .insert("useBestow".to_string(), Value::Bool(false));
                expanded.push(creature_cast);
                for target in &candidates {
                    let mut bestowed = assignment.clone();
                    bestowed
                        .decisions
                        .insert("useBestow".to_string(), Value::Bool(true));
                    bestowed.decisions.insert(
                        "bestowManaCost".to_string(),
                        Value::String(bestow_cost.to_string()),
                    );
                    bestowed
                        .targets
                        .insert("enchantTarget".to_string(), target.clone());
                    bestowed.target_order.push("enchantTarget".to_string());
                    expanded.push(bestowed);
                }
            }
            assignments = expanded;
        }
        for rule in card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("spellAbility"))
        {
            if !declaration_shape_supported(rule) {
                return Err(Failure::GrammarRejected);
            }
            for decision in rule["declaration"]["decisions"]
                .as_array()
                .into_iter()
                .flatten()
            {
                let id = decision["id"]
                    .as_str()
                    .ok_or(Failure::GrammarRejected)?
                    .to_string();
                match value_kind(decision) {
                    Some("chooseNumber") => {
                        let minimum = integer_value(&decision["minimum"])
                            .or_else(|| {
                                self.numeric_expression(&decision["minimum"], controller_id)
                            })
                            .ok_or(Failure::GrammarRejected)?;
                        let explicit_maximum = decision.get("maximum").and_then(|maximum| {
                            integer_value(maximum)
                                .or_else(|| self.numeric_expression(maximum, controller_id))
                        });
                        let maximum = match explicit_maximum {
                            Some(maximum) => maximum,
                            None if id == "xValue"
                                || id == casting_cost::ADDITIONAL_COST_REPETITIONS_DECISION =>
                            {
                                resolve_budget(controller_id, Some(card))
                                    .map_err(Failure::Dependency)?
                                    as i32
                            }
                            None => (MAX_DECLARATION_OPTIONS - 1) as i32,
                        };
                        let mut next = Vec::new();
                        for assignment in &assignments {
                            for value in minimum..=maximum {
                                let mut expanded = assignment.clone();
                                expanded.decisions.insert(id.clone(), Value::from(value));
                                next.push(expanded);
                                if next.len() >= MAX_DECLARATION_OPTIONS {
                                    break;
                                }
                            }
                            if next.len() >= MAX_DECLARATION_OPTIONS {
                                break;
                            }
                        }
                        assignments = next;
                    }
                    Some("chooseModes") => {
                        let mut next = Vec::new();
                        for assignment in &assignments {
                            let minimum = usize::try_from(
                                self.numeric_expression_with_source_and_decisions(
                                    &decision["minimum"],
                                    controller_id,
                                    None,
                                    &assignment.decisions,
                                )
                                .ok_or(Failure::GrammarRejected)?,
                            )
                            .ok()
                            .ok_or(Failure::GrammarRejected)?;
                            let maximum = usize::try_from(
                                self.numeric_expression_with_source_and_decisions(
                                    &decision["maximum"],
                                    controller_id,
                                    None,
                                    &assignment.decisions,
                                )
                                .ok_or(Failure::GrammarRejected)?,
                            )
                            .ok()
                            .ok_or(Failure::GrammarRejected)?;
                            if maximum < minimum {
                                return Err(Failure::GrammarRejected);
                            }
                            let selections = mode_selections(
                                decision["options"]
                                    .as_array()
                                    .ok_or(Failure::GrammarRejected)?,
                                minimum,
                                maximum,
                                decision["allowRepeated"].as_bool().unwrap_or(false),
                            );
                            for selection in &selections {
                                let mut expanded = assignment.clone();
                                expanded.decisions.insert(id.clone(), selection.clone());
                                next.push(expanded);
                                if next.len() >= MAX_DECLARATION_OPTIONS {
                                    break;
                                }
                            }
                            next.extend(keyword_programs::entwined_mode_declarations(
                                card,
                                decision,
                                &id,
                                assignment,
                                &selections,
                            ));
                            if next.len() >= MAX_DECLARATION_OPTIONS {
                                break;
                            }
                        }
                        assignments = next;
                    }
                    Some("chooseOption") => {
                        let mut next = Vec::new();
                        for assignment in &assignments {
                            for option in decision["options"]
                                .as_array()
                                .ok_or(Failure::GrammarRejected)?
                            {
                                let mut expanded = assignment.clone();
                                expanded.decisions.insert(id.clone(), option.clone());
                                next.push(expanded);
                                if next.len() >= MAX_DECLARATION_OPTIONS {
                                    break;
                                }
                            }
                            if next.len() >= MAX_DECLARATION_OPTIONS {
                                break;
                            }
                        }
                        assignments = next;
                    }
                    Some("chooseTargets" | "chooseObjects") => {
                        let is_target_choice = value_kind(decision) == Some("chooseTargets");
                        let mut next = Vec::new();
                        for assignment in assignments {
                            let candidates = self
                                .selection_candidates_with_decisions(
                                    controller_id,
                                    &decision["candidates"],
                                    &assignment.decisions,
                                    is_target_choice,
                                )
                                .ok_or(Failure::GrammarRejected)?;
                            let (minimum_value, maximum_value) = if is_target_choice {
                                (
                                    self.numeric_expression_with_source_and_decisions(
                                        &decision["minimum"],
                                        controller_id,
                                        None,
                                        &assignment.decisions,
                                    )
                                    .ok_or(Failure::GrammarRejected)?,
                                    self.numeric_expression_with_source_and_decisions(
                                        &decision["maximum"],
                                        controller_id,
                                        None,
                                        &assignment.decisions,
                                    )
                                    .ok_or(Failure::GrammarRejected)?,
                                )
                            } else {
                                let quantity = chosen_object_costs::declared_chosen_quantity(
                                    &decision["quantity"],
                                    &assignment.decisions,
                                )
                                .ok_or(Failure::GrammarRejected)?;
                                (quantity, quantity)
                            };
                            let minimum = usize::try_from(minimum_value)
                                .ok()
                                .ok_or(Failure::GrammarRejected)?;
                            let maximum = usize::try_from(maximum_value)
                                .ok()
                                .ok_or(Failure::GrammarRejected)?
                                .min(MAX_DECLARATION_OPTIONS);
                            let is_active = decision.get("condition").is_none_or(|condition| {
                                self.condition_value(
                                    condition,
                                    controller_id,
                                    &assignment.decisions,
                                )
                            });
                            if !is_active {
                                next.push(assignment);
                                continue;
                            }
                            if maximum < minimum {
                                continue;
                            }
                            for count in minimum..=maximum.min(candidates.len()) {
                                for selection in Self::target_selections(
                                    &candidates,
                                    count,
                                    MAX_DECLARATION_OPTIONS.saturating_sub(next.len()),
                                )
                                .into_iter()
                                .filter(|selection| {
                                    decision
                                        .get("selectionConstraint")
                                        .is_none_or(|constraint| {
                                            self.target_selection_satisfies_constraint(
                                                selection,
                                                constraint,
                                                &assignment,
                                            )
                                        })
                                }) {
                                    let mut expanded = assignment.clone();
                                    expanded.decisions.insert(
                                        id.clone(),
                                        Value::Array(
                                            selection
                                                .iter()
                                                .map(|target| {
                                                    serde_json::to_value(target)
                                                        .unwrap_or(Value::Null)
                                                })
                                                .collect(),
                                        ),
                                    );
                                    for (target_index, target) in selection.into_iter().enumerate()
                                    {
                                        let target_id = if count == 1 {
                                            id.clone()
                                        } else {
                                            format!("{id}:{target_index}")
                                        };
                                        expanded.targets.insert(target_id.clone(), target);
                                        if is_target_choice {
                                            expanded.target_order.push(target_id);
                                        }
                                    }
                                    next.push(expanded);
                                    if next.len() >= MAX_DECLARATION_OPTIONS {
                                        break;
                                    }
                                }
                                if next.len() >= MAX_DECLARATION_OPTIONS {
                                    break;
                                }
                            }
                            if next.len() >= MAX_DECLARATION_OPTIONS {
                                break;
                            }
                        }
                        assignments = next;
                    }
                    Some("divideQuantityAmongTargets") => {
                        let target_decision_id = decision["targetsDecisionId"]
                            .as_str()
                            .ok_or(Failure::GrammarRejected)?;
                        let minimum = integer_value(&decision["minimumPerTarget"])
                            .ok_or(Failure::GrammarRejected)?;
                        let mut next = Vec::new();
                        for assignment in assignments {
                            let target_count = assignment
                                .decisions
                                .get(target_decision_id)
                                .ok_or(Failure::GrammarRejected)?
                                .as_array()
                                .ok_or(Failure::GrammarRejected)?
                                .len();
                            let quantity = self
                                .numeric_expression_with_source_and_decisions(
                                    &decision["quantity"],
                                    controller_id,
                                    None,
                                    &assignment.decisions,
                                )
                                .ok_or(Failure::GrammarRejected)?;
                            for division in positive_integer_compositions(
                                quantity,
                                target_count,
                                minimum,
                                MAX_DECLARATION_OPTIONS.saturating_sub(next.len()),
                            ) {
                                let mut expanded = assignment.clone();
                                expanded.decisions.insert(
                                    id.clone(),
                                    Value::Array(division.into_iter().map(Value::from).collect()),
                                );
                                next.push(expanded);
                            }
                            if next.len() >= MAX_DECLARATION_OPTIONS {
                                break;
                            }
                        }
                        assignments = next;
                    }
                    _ => return Err(Failure::GrammarRejected),
                }
            }
        }
        for (rule_index, cost) in
            card.printed_rules()
                .iter()
                .enumerate()
                .filter_map(|(index, rule)| {
                    (value_kind(rule) == Some("keywordAbility")
                        && escalate_ability_supported(&rule["ability"]))
                    .then_some((index, &rule["ability"]["cost"]))
                })
        {
            let mut expanded = Vec::new();
            for assignment in assignments {
                let payment_count = escalate_payment_count(&assignment.decisions);
                let mut payment_options = vec![assignment];
                for payment_index in 0..payment_count {
                    payment_options = self
                        .declarations_for_keyword_cost(
                            payment_options,
                            cost,
                            controller_id,
                            &format!("escalateCost:{rule_index}:{payment_index}"),
                        )
                        .ok_or(Failure::GrammarRejected)?;
                }
                payment_options.retain(|candidate| {
                    let selected = (0..payment_count)
                        .filter_map(|payment_index| {
                            candidate
                                .targets
                                .get(&format!("escalateCost:{rule_index}:{payment_index}"))
                        })
                        .collect::<Vec<_>>();
                    selected
                        .iter()
                        .enumerate()
                        .all(|(index, target)| !selected[..index].contains(target))
                });
                let remaining = MAX_DECLARATION_OPTIONS.saturating_sub(expanded.len());
                expanded.extend(payment_options.into_iter().take(remaining));
                if expanded.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
            }
            assignments = expanded;
        }
        assignments.retain(|assignment| {
            self.declared_x_is_legal_for_selected_casting_cost(
                card,
                controller_id,
                &assignment.decisions,
            ) && assignment.target_order.iter().all(|target_id| {
                let Some(target) = assignment.targets.get(target_id) else {
                    return false;
                };
                match target {
                    TargetRef::Permanent { instance_id } => self
                        .permanent_position(instance_id)
                        .map(|(player_index, card_index)| {
                            let permanent =
                                &self.state.players[player_index].battlefield[card_index];
                            !self.permanent_is_protected_from_card(permanent, card)
                                && !self.static_targeting_prohibited(
                                    permanent,
                                    controller_id,
                                    card,
                                    true,
                                )
                                && !(permanent.controller != controller_id
                                    && self.permanent_has_hexproof_from_own_colors_against(
                                        permanent, card,
                                    ))
                                && !(permanent.controller != controller_id
                                    && self.permanent_has_keyword(
                                        permanent,
                                        "protectionFromOpponents",
                                    ))
                                && (permanent.controller == controller_id
                                    || !self.temporary_hexproof_from_card_for_permanent(
                                        permanent, card,
                                    ))
                        })
                        .unwrap_or(true),
                    TargetRef::Player { player_id } => {
                        player_id == controller_id
                            || !self.temporary_hexproof_from_card_for_player(player_id, card)
                    }
                    TargetRef::Card { .. } | TargetRef::StackObject { .. } => true,
                }
            })
        });
        for assignment in &mut assignments {
            self.capture_declared_target_incarnations(assignment)
                .map_err(Failure::Capture)?;
        }
        let elapsed = started.elapsed();
        if elapsed >= Duration::from_millis(250) {
            eprintln!(
                "[engine-slow] declarations elapsedMs={} card={:?} controller={} count={}",
                elapsed.as_millis(),
                card.name,
                controller_id,
                assignments.len(),
            );
        }
        Ok(assignments)
    }
}

fn positive_integer_compositions(
    total: i32,
    parts: usize,
    minimum: i32,
    maximum: usize,
) -> Vec<Vec<i32>> {
    fn build(
        remaining: i32,
        parts_left: usize,
        minimum: i32,
        current: &mut Vec<i32>,
        results: &mut Vec<Vec<i32>>,
        maximum: usize,
    ) {
        if results.len() >= maximum {
            return;
        }
        if parts_left == 1 {
            if remaining >= minimum {
                current.push(remaining);
                results.push(current.clone());
                current.pop();
            }
            return;
        }
        let reserved = minimum.saturating_mul(parts_left.saturating_sub(1) as i32);
        for value in minimum..=remaining.saturating_sub(reserved) {
            current.push(value);
            build(
                remaining - value,
                parts_left - 1,
                minimum,
                current,
                results,
                maximum,
            );
            current.pop();
            if results.len() >= maximum {
                return;
            }
        }
    }

    if parts == 0 || minimum < 1 || total < minimum.saturating_mul(parts as i32) {
        return Vec::new();
    }
    let mut results = Vec::new();
    build(
        total,
        parts,
        minimum,
        &mut Vec::new(),
        &mut results,
        maximum,
    );
    results
}
