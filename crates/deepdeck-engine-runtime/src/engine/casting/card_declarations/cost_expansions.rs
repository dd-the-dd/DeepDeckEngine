//! Declarations a card's casting costs expand into.

use super::super::super::*;
use declaration_result::DeclarationReadFailure as Failure;

impl GameEngine {
    /// The cast origin of the card a declaration is read for: the zone it
    /// is in and its owner (CR 601.2a); unknown without a casting card.
    fn casting_source_origin<'a>(
        &'a self,
        casting_source: Option<&'a CardInstance>,
    ) -> Option<SpellCastOrigin<'a>> {
        casting_source.and_then(|source| {
            self.card_outside_battlefield_zone(&source.instance_id)
                .map(|zone| SpellCastOrigin {
                    zone,
                    owner: &source.owner,
                })
        })
    }

    /// Expands declarations by every affordable value of a mana-cost X without an explicit declaration.
    pub(super) fn expand_mana_x_declarations<E, B>(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        mut assignments: Vec<CastingDeclaration>,
        resolve_budget: &mut B,
    ) -> Result<Vec<CastingDeclaration>, Failure<E>>
    where
        B: FnMut(&str, Option<&CardDefinition>) -> Result<usize, E>,
    {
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
        Ok(assignments)
    }

    /// Expands declarations by every number of graveyard cards delve can exile.
    pub(super) fn expand_delve_declarations<E>(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        casting_source: Option<&CardInstance>,
        mut assignments: Vec<CastingDeclaration>,
    ) -> Result<Vec<CastingDeclaration>, Failure<E>> {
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
        Ok(assignments)
    }

    /// Expands declarations by every kicker and multikicker payment.
    pub(super) fn expand_kicker_declarations<E, B>(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        mut assignments: Vec<CastingDeclaration>,
        resolve_budget: &mut B,
    ) -> Result<Vec<CastingDeclaration>, Failure<E>>
    where
        B: FnMut(&str, Option<&CardDefinition>) -> Result<usize, E>,
    {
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
        Ok(assignments)
    }

    /// Expands declarations by every number of artifacts improvise can tap.
    pub(super) fn expand_improvise_declarations<E>(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        casting_source: Option<&CardInstance>,
        mut assignments: Vec<CastingDeclaration>,
    ) -> Result<Vec<CastingDeclaration>, Failure<E>> {
        if self.card_has_improvise(
            card,
            controller_id,
            self.casting_source_origin(casting_source),
        ) {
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
        Ok(assignments)
    }

    /// Expands declarations by every number of creatures convoke can tap.
    pub(super) fn expand_convoke_declarations(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        casting_source: Option<&CardInstance>,
        mut assignments: Vec<CastingDeclaration>,
    ) -> Vec<CastingDeclaration> {
        if self.card_has_convoke(
            card,
            controller_id,
            self.casting_source_origin(casting_source),
        ) {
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
        assignments
    }

    /// Expands declarations by every creature group that can pay a teamwork cost.
    pub(super) fn expand_teamwork_declarations(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        mut assignments: Vec<CastingDeclaration>,
    ) -> Vec<CastingDeclaration> {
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
        assignments
    }

    /// Expands declarations by paying or not paying each offspring cost.
    pub(super) fn expand_offspring_declarations(
        &self,
        card: &CardDefinition,
        mut assignments: Vec<CastingDeclaration>,
    ) -> Vec<CastingDeclaration> {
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
        assignments
    }

    /// Expands declarations by each creature an alternative sacrifice cost can sacrifice.
    pub(super) fn expand_sacrifice_creature_alternative_cost_declarations(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        mut assignments: Vec<CastingDeclaration>,
    ) -> Vec<CastingDeclaration> {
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
        assignments
    }

    /// Expands declarations by paying or not paying a nonmana alternative cost.
    pub(super) fn expand_alternative_cost_declarations(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        mut assignments: Vec<CastingDeclaration>,
    ) -> Vec<CastingDeclaration> {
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
        assignments
    }

    /// Expands declarations by every number of replicate payments.
    pub(super) fn expand_replicate_declarations(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        mut assignments: Vec<CastingDeclaration>,
    ) -> Vec<CastingDeclaration> {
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
        assignments
    }

    /// Expands declarations by every waterbend payment.
    pub(super) fn expand_waterbend_declarations(
        &self,
        card: &CardDefinition,
        mut assignments: Vec<CastingDeclaration>,
    ) -> Vec<CastingDeclaration> {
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
        assignments
    }

    /// Expands declarations by every choice of half the controlled lands to sacrifice.
    pub(super) fn expand_sacrifice_half_lands_declarations(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        mut assignments: Vec<CastingDeclaration>,
    ) -> Vec<CastingDeclaration> {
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
        assignments
    }

    /// Expands declarations by every pair of creatures that can pay each conspire cost.
    pub(super) fn expand_conspire_declarations(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        casting_source: Option<&CardInstance>,
        mut assignments: Vec<CastingDeclaration>,
    ) -> Vec<CastingDeclaration> {
        let conspire_instances = self.conspire_instance_count(
            card,
            controller_id,
            self.casting_source_origin(casting_source),
        );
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
        assignments
    }

    /// Expands declarations by every number of escalate payments.
    pub(super) fn expand_escalate_declarations<E>(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        mut assignments: Vec<CastingDeclaration>,
    ) -> Result<Vec<CastingDeclaration>, Failure<E>> {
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
        Ok(assignments)
    }
}
