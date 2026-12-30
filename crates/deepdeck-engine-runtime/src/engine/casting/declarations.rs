//! Card declarations: keyword-cost, splice, escape and impending declarations
//! and the budgeted declaration entry points.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn declarations_for_keyword_cost(
        &self,
        assignments: Vec<CastingDeclaration>,
        cost: &Value,
        controller_id: &str,
        target_id: &str,
    ) -> Option<Vec<CastingDeclaration>> {
        match value_kind(cost) {
            Some("compositeCost") => {
                let parts = cost["costs"].as_array()?;
                let mut expanded = assignments;
                for (index, part) in parts.iter().enumerate() {
                    expanded = self.declarations_for_keyword_cost(
                        expanded,
                        part,
                        controller_id,
                        &format!("{target_id}{index}"),
                    )?;
                }
                // CR 601.2h: the parts of one cost choose distinct objects
                // (`Sacrifice three creatures`): no object pays two parts.
                let part_ids = (0..parts.len())
                    .map(|index| format!("{target_id}{index}"))
                    .collect::<Vec<_>>();
                expanded.retain(|assignment| {
                    let chosen = part_ids
                        .iter()
                        .filter_map(|id| assignment.targets.get(id))
                        .collect::<Vec<_>>();
                    chosen
                        .iter()
                        .enumerate()
                        .all(|(index, target)| !chosen[..index].contains(target))
                });
                Some(expanded)
            }
            Some("payMana") => Some(assignments),
            Some("behold") => {
                let count =
                    integer_value(&cost["count"]).and_then(|count| usize::try_from(count).ok())?;
                let player_index = self.player_index(controller_id).ok()?;
                let mut expanded = Vec::new();
                for assignment in assignments {
                    let mut candidates = self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|card| {
                            card.controller == controller_id
                                && matches_card_filter_with_decisions(
                                    &card.definition,
                                    &cost["where"],
                                    &assignment.decisions,
                                )
                        })
                        .map(|card| card.instance_id.clone())
                        .collect::<Vec<_>>();
                    candidates.extend(
                        self.state.players[player_index]
                            .hand
                            .iter()
                            .filter(|card| {
                                matches_card_filter_with_decisions(
                                    &card.definition,
                                    &cost["where"],
                                    &assignment.decisions,
                                )
                            })
                            .map(|card| card.instance_id.clone()),
                    );
                    for selection in
                        Self::resolution_selections(&candidates, count, MAX_DECLARATION_OPTIONS)
                    {
                        let mut next = assignment.clone();
                        next.decisions.insert(
                            target_id.to_string(),
                            Value::Array(selection.into_iter().map(Value::String).collect()),
                        );
                        expanded.push(next);
                        if expanded.len() >= MAX_DECLARATION_OPTIONS {
                            break;
                        }
                    }
                }
                Some(expanded)
            }
            // `Discard X cards` (CR 107.3, 601.2h): every selection of
            // exactly the announced X cards of the caster's hand.
            Some("discardChosenCards") => {
                let player_index = self.player_index(controller_id).ok()?;
                let mut expanded = Vec::new();
                for assignment in assignments {
                    let Some(count) = assignment
                        .decisions
                        .get("xValue")
                        .and_then(Value::as_i64)
                        .and_then(|count| usize::try_from(count).ok())
                    else {
                        continue;
                    };
                    let candidates = self.state.players[player_index]
                        .hand
                        .iter()
                        .filter(|card| {
                            matches_card_filter_with_decisions(
                                &card.definition,
                                &cost["where"],
                                &assignment.decisions,
                            )
                        })
                        .map(|card| card.instance_id.clone())
                        .collect::<Vec<_>>();
                    for selection in
                        Self::resolution_selections(&candidates, count, MAX_DECLARATION_OPTIONS)
                    {
                        let mut next = assignment.clone();
                        next.decisions.insert(
                            target_id.to_string(),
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
                Some(expanded)
            }
            Some("payLife") => {
                let amount = self.numeric_expression(&cost["amount"], controller_id)?;
                // CR 119.4: a player can pay life up to their life total.
                self.can_pay_life_for(controller_id, amount, life::LifePaymentUse::CastSpell)
                    .then_some(assignments)
            }
            // A sacrifice or a return to hand: one chosen permanent the payer
            // controls (CR 601.2b); a permanent that cannot be beamed up
            // (CR 702.196b) is no return candidate.
            Some(kind @ ("sacrificePermanent" | "returnPermanentToOwnersHand")) => {
                let returns = kind == "returnPermanentToOwnersHand";
                let candidates = self
                    .state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|permanent| {
                        permanent.controller == controller_id
                            && self.permanent_matches_effective_filter(permanent, &cost["where"])
                            && !(returns
                                && self.static_modifier_applies_to("cantBeBeamedUp", permanent))
                    })
                    .map(|permanent| TargetRef::Permanent {
                        instance_id: permanent.instance_id.clone(),
                    })
                    .collect::<Vec<_>>();
                let mut expanded = Vec::new();
                for assignment in assignments {
                    for candidate in &candidates {
                        let mut next = assignment.clone();
                        next.targets
                            .insert(target_id.to_string(), candidate.clone());
                        next.target_order.push(target_id.to_string());
                        expanded.push(next);
                        if expanded.len() >= MAX_DECLARATION_OPTIONS {
                            break;
                        }
                    }
                    if expanded.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                }
                Some(expanded)
            }
            Some("putCounters") => {
                let candidates = self
                    .state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|permanent| {
                        permanent.controller == controller_id
                            && self.permanent_matches_effective_filter(permanent, &cost["where"])
                    })
                    .map(|permanent| TargetRef::Permanent {
                        instance_id: permanent.instance_id.clone(),
                    })
                    .collect::<Vec<_>>();
                let mut expanded = Vec::new();
                for assignment in assignments {
                    for candidate in &candidates {
                        let mut next = assignment.clone();
                        next.targets
                            .insert(target_id.to_string(), candidate.clone());
                        next.target_order.push(target_id.to_string());
                        expanded.push(next);
                        if expanded.len() >= MAX_DECLARATION_OPTIONS {
                            break;
                        }
                    }
                    if expanded.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                }
                Some(expanded)
            }
            Some("putCountersOnSource") => Some(assignments),
            Some("tap") if cost.get("where").is_some() => {
                let candidates = self
                    .state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|permanent| {
                        permanent.controller == controller_id
                            && !permanent.tapped
                            && self.permanent_matches_effective_filter(permanent, &cost["where"])
                    })
                    .map(|permanent| TargetRef::Permanent {
                        instance_id: permanent.instance_id.clone(),
                    })
                    .collect::<Vec<_>>();
                let mut expanded = Vec::new();
                for assignment in assignments {
                    for candidate in &candidates {
                        let mut next = assignment.clone();
                        next.targets
                            .insert(target_id.to_string(), candidate.clone());
                        next.target_order.push(target_id.to_string());
                        expanded.push(next);
                        if expanded.len() >= MAX_DECLARATION_OPTIONS {
                            break;
                        }
                    }
                    if expanded.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                }
                Some(expanded)
            }
            Some("discardCard") => {
                let player_index = self.player_index(controller_id).ok()?;
                let candidates = self.state.players[player_index]
                    .hand
                    .iter()
                    .filter(|card| matches_card_filter(&card.definition, &cost["where"]))
                    .map(|card| TargetRef::Card {
                        instance_id: card.instance_id.clone(),
                    })
                    .collect::<Vec<_>>();
                let mut expanded = Vec::new();
                for assignment in assignments {
                    for candidate in &candidates {
                        let mut next = assignment.clone();
                        next.targets
                            .insert(target_id.to_string(), candidate.clone());
                        next.target_order.push(target_id.to_string());
                        expanded.push(next);
                        if expanded.len() >= MAX_DECLARATION_OPTIONS {
                            break;
                        }
                    }
                    if expanded.len() >= MAX_DECLARATION_OPTIONS {
                        break;
                    }
                }
                Some(expanded)
            }
            _ => None,
        }
    }

    pub(in crate::engine) fn try_expand_splice_declarations(
        &self,
        assignments: Vec<CastingDeclaration>,
        casting_card: &CardInstance,
        controller_id: &str,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
    ) -> Result<Option<Vec<CastingDeclaration>>, EngineError> {
        declaration_result::finish(self.read_splice_declarations(
            assignments,
            casting_card,
            controller_id,
            session,
        ))
        .map_err(declaration_result::DeclarationDependencyFailure::into_engine_error)
    }

    fn read_splice_declarations(
        &self,
        mut assignments: Vec<CastingDeclaration>,
        casting_card: &CardInstance,
        controller_id: &str,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
    ) -> Result<Vec<CastingDeclaration>, declaration_result::DeclarationReadFailure<EngineError>>
    {
        use declaration_result::DeclarationReadFailure as Failure;

        let player_index = self
            .player_index(controller_id)
            .ok()
            .ok_or(Failure::GrammarRejected)?;
        let splice_cards = self.state.players[player_index]
            .hand
            .iter()
            .filter(|card| card.instance_id != casting_card.instance_id)
            .filter_map(|card| {
                let ability = splice_ability(&card.definition)?;
                matches_card_filter(&casting_card.definition, &ability["onto"])
                    .then_some((card, ability))
            })
            .collect::<Vec<_>>();
        for (splice_card, ability) in splice_cards {
            let splice_rules = scoped_splice_spell_rules(splice_card);
            if splice_rules.is_empty() {
                return Err(Failure::GrammarRejected);
            }
            let mut splice_definition = splice_card.definition.clone();
            splice_definition.mana_cost.clear();
            splice_definition.set_printed_rules(splice_rules);
            let Some(splice_declarations) = session
                .declarations_for_card(&splice_definition, controller_id)
                .map_err(Failure::Dependency)?
            else {
                return Err(Failure::GrammarRejected);
            };
            let splice_cost = &ability["cost"];
            let splice_cost_target_id = format!("spliceCost:{}", splice_card.instance_id);
            let mut expanded = Vec::new();
            for assignment in assignments {
                expanded.push(assignment.clone());
                for splice_declaration in &splice_declarations {
                    let mut spliced = assignment.clone();
                    if splice_declaration
                        .decisions
                        .keys()
                        .any(|id| spliced.decisions.contains_key(id))
                        || splice_declaration
                            .targets
                            .keys()
                            .any(|id| spliced.targets.contains_key(id))
                    {
                        return Err(Failure::GrammarRejected);
                    }
                    spliced
                        .decisions
                        .extend(splice_declaration.decisions.clone());
                    spliced.targets.extend(splice_declaration.targets.clone());
                    spliced
                        .target_order
                        .extend(splice_declaration.target_order.clone());
                    let payment_options = self
                        .declarations_for_keyword_cost(
                            vec![spliced],
                            splice_cost,
                            controller_id,
                            &splice_cost_target_id,
                        )
                        .ok_or(Failure::GrammarRejected)?;
                    for mut spliced in payment_options {
                        let mut selected = spliced
                            .decisions
                            .get("splicedCards")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default();
                        selected.push(Value::String(splice_card.instance_id.clone()));
                        spliced
                            .decisions
                            .insert("splicedCards".to_string(), Value::Array(selected));
                        if let Some(mana_cost) = splice_cost["manaCost"].as_str() {
                            let mut costs = spliced
                                .decisions
                                .get("spliceManaCosts")
                                .and_then(Value::as_array)
                                .cloned()
                                .unwrap_or_default();
                            costs.push(Value::String(mana_cost.to_string()));
                            spliced
                                .decisions
                                .insert("spliceManaCosts".to_string(), Value::Array(costs));
                        }
                        expanded.push(spliced);
                        if expanded.len() >= MAX_DECLARATION_OPTIONS {
                            break;
                        }
                    }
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
        Ok(assignments)
    }

    pub(in crate::engine) fn expand_escape_declarations(
        &self,
        assignments: Vec<CastingDeclaration>,
        casting_card: &CardInstance,
        controller_id: &str,
    ) -> Option<Vec<CastingDeclaration>> {
        let ability = escape_ability(&casting_card.definition)?;
        let exile_cost = ability["costs"].as_array()?.get(1)?;
        let decision_id = exile_cost["decisionId"].as_str()?;
        let player_index = self.player_index(controller_id).ok()?;
        let candidates = self.escape_payment_candidates(
            exile_cost,
            controller_id,
            Some(casting_card.instance_id.as_str()),
        );
        // Exiling exactly N cards is payable whenever N candidates exist;
        // which ones is chosen while paying (CR 601.2h, 702.138a).
        if let Some(count) = keyword_programs::escape_exact_exile_count(exile_cost) {
            if candidates.len() < count {
                return Some(Vec::new());
            }
            return Some(
                assignments
                    .into_iter()
                    .map(|mut assignment| {
                        assignment
                            .decisions
                            .insert("useEscape".to_string(), Value::Bool(true));
                        assignment
                            .decisions
                            .insert(payment_count_key(decision_id), Value::from(count));
                        assignment
                    })
                    .take(MAX_DECLARATION_OPTIONS)
                    .collect(),
            );
        }
        // An aggregate condition over the chosen set (CR 702.138a) only grows
        // with more cards, so it is payable exactly when every candidate
        // together meets it; which cards is chosen while paying.
        let every_candidate = candidates.iter().filter_map(|instance_id| {
            self.state.players[player_index]
                .graveyard
                .iter()
                .find(|card| card.instance_id == *instance_id)
                .map(|card| &*card.definition)
        });
        if !keyword_programs::escape_selection_satisfies(exile_cost, every_candidate) {
            return Some(Vec::new());
        }
        Some(
            assignments
                .into_iter()
                .map(|mut assignment| {
                    assignment
                        .decisions
                        .insert("useEscape".to_string(), Value::Bool(true));
                    assignment
                        .decisions
                        .insert(payment_deferred_key(decision_id), Value::Bool(true));
                    assignment
                })
                .take(MAX_DECLARATION_OPTIONS)
                .collect(),
        )
    }
    pub(in crate::engine) fn expand_impending_declarations(
        &self,
        assignments: Vec<CastingDeclaration>,
        casting_card: &CardInstance,
    ) -> Vec<CastingDeclaration> {
        if impending_ability(&casting_card.definition).is_none() {
            return assignments;
        }
        assignments
            .into_iter()
            .flat_map(|assignment| {
                let mut normal = assignment.clone();
                normal
                    .decisions
                    .insert("useImpending".to_string(), Value::Bool(false));
                let mut impending = assignment;
                impending
                    .decisions
                    .insert("useImpending".to_string(), Value::Bool(true));
                [normal, impending]
            })
            .take(MAX_DECLARATION_OPTIONS)
            .collect()
    }

    pub(in crate::engine) fn declarations_for_card(
        &self,
        card: &CardDefinition,
        controller_id: &str,
    ) -> Option<Vec<CastingDeclaration>> {
        declaration_result::legacy_declarations(self.try_declarations_for_card_with_budget(
            card,
            controller_id,
            &mut |controller, spending| {
                Ok::<_, std::convert::Infallible>(self.maximum_potential_mana(controller, spending))
            },
        ))
    }

    pub(in crate::engine) fn try_declarations_for_card_with_budget<E, B>(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        resolve_budget: &mut B,
    ) -> Result<Option<Vec<CastingDeclaration>>, declaration_result::DeclarationDependencyFailure<E>>
    where
        B: FnMut(&str, Option<&CardDefinition>) -> Result<usize, E>,
    {
        self.try_declarations_for_card_source_with_budget(
            card,
            controller_id,
            TargetingSource::spell(card),
            None,
            false,
            resolve_budget,
        )
    }

    pub(in crate::engine) fn try_declarations_for_card_source_with_budget<E, B>(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        targeting: TargetingSource<'_>,
        casting_source: Option<&CardInstance>,
        stage_targets: bool,
        resolve_budget: &mut B,
    ) -> Result<Option<Vec<CastingDeclaration>>, declaration_result::DeclarationDependencyFailure<E>>
    where
        B: FnMut(&str, Option<&CardDefinition>) -> Result<usize, E>,
    {
        // A cast applied as a priority action may choose the objects of a
        // multi-object target slot while it is cast (staged_targets).
        let staging = stage_targets.then(|| TargetStaging {
            casting_card_id: casting_source.map(|source| source.instance_id.as_str()),
            source: targeting,
        });
        // A spell's distinct target slots name different objects.
        declaration_result::finish(self.read_card_declarations_with_budget(
            card,
            controller_id,
            casting_source,
            targeting,
            staging,
            resolve_budget,
        ))
        .map(|declarations| {
            declarations.map(|declarations| {
                declarations
                    .into_iter()
                    .filter(|declaration| {
                        card.printed_rules()
                            .iter()
                            .filter(|rule| value_kind(rule) == Some("spellAbility"))
                            .filter(|rule| {
                                target_legality::rule_declares_targets(rule, &declaration.targets)
                            })
                            .all(|rule| {
                                target_legality::declaration_respects_distinct_targets(
                                    rule,
                                    &declaration.targets,
                                )
                            })
                    })
                    .collect()
            })
        })
    }
}
