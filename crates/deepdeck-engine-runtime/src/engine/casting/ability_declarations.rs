//! Activated and triggered ability declarations and cast-without-paying
//! actions.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn declarations_for_activated_rule(
        &self,
        rule: &Value,
        controller_id: &str,
        source_instance_id: &str,
    ) -> Option<Vec<CastingDeclaration>> {
        declaration_result::legacy_declarations(
            self.try_declarations_for_activated_rule_with_budget(
                rule,
                controller_id,
                source_instance_id,
                &mut |controller, spending| {
                    Ok::<_, std::convert::Infallible>(
                        self.maximum_potential_mana(controller, spending),
                    )
                },
            ),
        )
    }

    pub(in crate::engine) fn try_declarations_for_activated_rule_with_budget<E, B>(
        &self,
        rule: &Value,
        controller_id: &str,
        source_instance_id: &str,
        resolve_budget: &mut B,
    ) -> Result<Option<Vec<CastingDeclaration>>, declaration_result::DeclarationDependencyFailure<E>>
    where
        B: FnMut(&str, Option<&CardDefinition>) -> Result<usize, E>,
    {
        declaration_result::finish(self.read_activated_declarations_with_budget(
            rule,
            controller_id,
            source_instance_id,
            resolve_budget,
        ))
    }

    fn read_activated_declarations_with_budget<E, B>(
        &self,
        rule: &Value,
        controller_id: &str,
        source_instance_id: &str,
        resolve_budget: &mut B,
    ) -> Result<Vec<CastingDeclaration>, declaration_result::DeclarationReadFailure<E>>
    where
        B: FnMut(&str, Option<&CardDefinition>) -> Result<usize, E>,
    {
        use declaration_result::DeclarationReadFailure as Failure;

        fn bind_source_counts(value: &mut Value, source: &CardInstance) {
            if value_kind(value) == Some("countCounters")
                && matches!(value_kind(&value["object"]), Some("self" | "abilitySource"))
            {
                let count = value["counter"]
                    .as_str()
                    .and_then(|counter| source.counters.get(counter))
                    .copied()
                    .unwrap_or(0);
                *value = Value::from(count);
                return;
            }
            match value {
                Value::Array(values) => {
                    for value in values {
                        bind_source_counts(value, source);
                    }
                }
                Value::Object(values) => {
                    for value in values.values_mut() {
                        bind_source_counts(value, source);
                    }
                }
                _ => {}
            }
        }

        let mut declaration_rule = json!({
            "kind": "spellAbility",
            "source": { "kind": "self" },
            "effects": rule["effects"].clone(),
        });
        if let Some(declaration) = rule.get("declaration") {
            declaration_rule["declaration"] = declaration.clone();
        }
        // `another`: a declared choice that excludes the source names the
        // source object before enumeration, so no legal option is crowded
        // out by the declaration budget (CR 109.4 source identity).
        for decision in declaration_rule
            .get_mut("declaration")
            .and_then(|declaration| declaration.get_mut("decisions"))
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if decision["candidates"]["excludeSource"].as_bool() == Some(true) {
                decision["candidates"]["sourceInstanceId"] = json!(source_instance_id);
            }
        }
        let source = self
            .permanent_position(source_instance_id)
            .map(|(player_index, card_index)| {
                self.state.players[player_index].battlefield[card_index].clone()
            })
            .or_else(|| self.card_outside_battlefield(source_instance_id).cloned());
        if let Some(source) = source.as_ref()
            && let Some(declaration) = declaration_rule.get_mut("declaration")
        {
            bind_source_counts(declaration, source);
            for decision in declaration
                .get_mut("decisions")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                if let Some(candidates) = decision.get_mut("candidates") {
                    let _ = self.bind_source_candidates(candidates, source);
                }
            }
        }
        let mut definition = source
            .as_ref()
            .map(|card| card.definition.to_definition())
            .unwrap_or(CardDefinition {
                id: "activated-declaration".to_string(),
                name: "Activated declaration".to_string(),
                type_line: "Instant".to_string(),
                is_commander: false,
                is_token: false,
                is_game_piece: false,
                is_sideboard: false,
                mana_cost: String::new(),
                power: None,
                toughness: None,
                rules: Vec::new(),
            });
        let source_definition = definition.clone();
        definition.mana_cost.clear();
        definition.set_printed_rules(vec![declaration_rule]);
        // A `{T}` cost taps the source, so another tap cost of the same
        // activation (`Tap an untapped Ally you control`) cannot name it.
        let taps_source = rule["costs"].as_array().into_iter().flatten().any(|cost| {
            value_kind(cost) == Some("tap")
                && matches!(value_kind(&cost["object"]), Some("self" | "abilitySource"))
        });
        let tap_cost_target_ids = rule["costs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|cost| {
                taps_source
                    && value_kind(cost) == Some("tap")
                    && value_kind(&cost["object"]) == Some("chosenTarget")
            })
            .filter_map(|cost| cost["object"]["id"].as_str());
        let excluded_target_ids = rule["declaration"]["decisions"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|decision| decision["candidates"]["excludeSource"].as_bool() == Some(true))
            .filter_map(|decision| decision["id"].as_str())
            .chain(tap_cost_target_ids)
            .collect::<Vec<_>>();
        let mut declarations = self.read_card_declarations_with_budget(
            &definition,
            controller_id,
            None,
            TargetingSource::ability(&source_definition),
            None,
            resolve_budget,
        )?;
        let has_explicit_x_declaration = rule["declaration"]["decisions"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|decision| {
                decision["id"].as_str() == Some("xValue")
                    && value_kind(decision) == Some("chooseNumber")
            });
        if let Some(fixed_x_value) = rule
            .get("activationXValue")
            .and_then(|expression| {
                self.numeric_expression_with_source(expression, controller_id, source.as_ref())
            })
            .filter(|value| *value >= 0)
        {
            for declaration in &mut declarations {
                declaration
                    .decisions
                    .insert("xValue".to_string(), Value::from(fixed_x_value));
            }
        } else if !has_explicit_x_declaration
            && (rule["costs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|cost| value_kind(cost) == Some("payMana"))
                .filter_map(|cost| cost["manaCost"].as_str())
                .any(|mana_cost| mana_cost.contains("{X}"))
                || rule["costs"].as_array().into_iter().flatten().any(|cost| {
                    value_kind(cost) == Some("payWaterbend")
                        && value_kind(&cost["amount"]) == Some("decisionResult")
                }))
        {
            // An announced X is not looked for: its payment decides.
            let values = match action_selection_frame::stated_number(self, &definition, "xValue") {
                Some(x_value) => {
                    usize::try_from(x_value).map_or(1..=0, |value| value.max(1)..=value)
                }
                None if action_selection_frame::lowest_number(self, "xValue") => {
                    action_selection_frame::leave_untried(self, "xValue", 1, None);
                    1..=1
                }
                None => 1..=resolve_budget(controller_id, None).map_err(Failure::Dependency)?,
            };
            declarations = declarations
                .into_iter()
                .flat_map(|declaration| {
                    values.clone().map(move |x_value| {
                        let mut expanded = declaration.clone();
                        expanded
                            .decisions
                            .insert("xValue".to_string(), Value::from(x_value));
                        expanded
                    })
                })
                .collect();
        }
        if let Some(source) = source.as_ref() {
            for cost in rule["costs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|cost| {
                    value_kind(cost) == Some("removeCounters")
                        && value_kind(&cost["counter"]) == Some("decisionResult")
                })
            {
                let decision_id = cost["counter"]["decisionId"]
                    .as_str()
                    .ok_or(Failure::GrammarRejected)?;
                let count = integer_value(&cost["count"]).ok_or(Failure::GrammarRejected)?;
                let counter_names = source
                    .counters
                    .iter()
                    .filter(|(_, available)| **available >= count)
                    .map(|(counter, _)| counter.clone())
                    .collect::<Vec<_>>();
                declarations = declarations
                    .into_iter()
                    .flat_map(|declaration| {
                        counter_names.iter().map(move |counter| {
                            let mut expanded = declaration.clone();
                            expanded
                                .decisions
                                .insert(decision_id.to_string(), Value::String(counter.clone()));
                            expanded
                        })
                    })
                    .take(MAX_DECLARATION_OPTIONS)
                    .collect();
            }
        }
        declarations = self.expand_total_power_tap_declarations(
            rule,
            controller_id,
            source_instance_id,
            declarations,
        );
        declarations.retain(|declaration| {
            // A multi-object choice keys each object as `id:index`.
            let excludes_source = excluded_target_ids.iter().all(|target_id| {
                !declaration.targets.iter().any(|(id, target)| {
                    (id == target_id || id.starts_with(&format!("{target_id}:")))
                        && matches!(
                            target,
                            TargetRef::Permanent { instance_id } | TargetRef::Card { instance_id }
                                if instance_id == source_instance_id
                        )
                })
            });
            excludes_source
                && target_legality::declaration_respects_distinct_targets(
                    rule,
                    &declaration.targets,
                )
        });
        let declarations =
            self.retain_unchosen_activated_modes(rule, source_instance_id, declarations);
        Ok(declarations)
    }

    pub(in crate::engine) fn declarations_for_triggered_rule(
        &self,
        rule: &Value,
        controller_id: &str,
        source: &CardInstance,
        trigger_decisions: &BTreeMap<String, Value>,
    ) -> Result<Option<Vec<CastingDeclaration>>, EngineError> {
        let mut declaration_rule = json!({
            "kind": "spellAbility",
            "source": { "kind": "self" },
            "effects": rule["effects"].clone(),
        });
        if let Some(declaration) = rule.get("declaration") {
            declaration_rule["declaration"] = declaration.clone();
        }
        if let Some(distinct) = rule.get("distinctTargets") {
            declaration_rule["distinctTargets"] = distinct.clone();
        }
        if let Some(decisions) = declaration_rule["declaration"]["decisions"].as_array_mut() {
            for decision in decisions {
                let excludes_attached_permanent = value_kind(&decision["candidates"]["exclude"])
                    == Some("attachedPermanent")
                    && value_kind(&decision["candidates"]["exclude"]["attachment"]) == Some("self");
                if excludes_attached_permanent {
                    let Some(attached_id) = source.attached_to.as_ref() else {
                        return Ok(None);
                    };
                    decision["candidates"]["excludeInstanceId"] =
                        Value::String(attached_id.clone());
                    let Some(candidates) = decision["candidates"].as_object_mut() else {
                        return Ok(None);
                    };
                    candidates.remove("exclude");
                }
                if self
                    .bind_source_candidates(&mut decision["candidates"], source)
                    .is_none()
                {
                    return Ok(None);
                }
                // `another`/`other`: the triggered ability's source is not a
                // candidate (CR 109.4), as for an activated ability.
                if decision["candidates"]["excludeSource"].as_bool() == Some(true) {
                    decision["candidates"]["sourceInstanceId"] = json!(source.instance_id);
                }
                // `that player controls` / `defending player controls`: the
                // player the trigger's event recorded (CR 603.2).
                if value_kind(&decision["candidates"]["controller"]) == Some("triggeringPlayer") {
                    let Some(player) = trigger_decisions
                        .get("triggeringPlayerId")
                        .and_then(Value::as_str)
                    else {
                        return Ok(None);
                    };
                    decision["candidates"]["resolvedControllerIds"] = json!([player]);
                }
                if card_selection::resolve_triggering_zone_owner(
                    &mut decision["candidates"],
                    trigger_decisions,
                )
                .is_none()
                {
                    return Ok(None);
                }
            }
        }
        let mut definition = source.definition.clone();
        definition.mana_cost.clear();
        definition.set_printed_rules(vec![declaration_rule]);
        mana_discovery_session::ManaDiscoverySession::new(self).declarations_for_ability(
            &definition,
            controller_id,
            &source.definition,
        )
    }

    pub(in crate::engine) fn cast_without_paying_actions(
        &self,
        player_index: usize,
        cards: &[CardInstance],
        context: &str,
    ) -> Result<Vec<LegalAction>, EngineError> {
        self.cast_without_paying_actions_from_zone(player_index, cards, context, "exile")
    }

    pub(in crate::engine) fn cast_without_paying_actions_from_zone(
        &self,
        player_index: usize,
        cards: &[CardInstance],
        context: &str,
        source_zone: &str,
    ) -> Result<Vec<LegalAction>, EngineError> {
        self.cast_actions_from_zone(player_index, cards, context, source_zone, false)
    }

    pub(in crate::engine) fn cast_actions_from_zone(
        &self,
        player_index: usize,
        cards: &[CardInstance],
        context: &str,
        source_zone: &str,
        normal_costs_apply: bool,
    ) -> Result<Vec<LegalAction>, EngineError> {
        let player_id = self.state.players[player_index].id.clone();
        let session = mana_discovery_session::ManaDiscoverySession::new(self);
        let mut actions = Vec::new();
        for card in cards.iter().filter(|card| !is_land(&card.definition)) {
            if (is_instant(&card.definition) || is_sorcery(&card.definition))
                && !self.card_is_executable_spell(&card.definition)
            {
                continue;
            }
            if !self.spell_cast_legality_allows(&player_id, card, source_zone) {
                continue;
            }
            let Some(declarations) =
                session.declarations_for_card_source(&card.definition, &player_id, Some(card))?
            else {
                continue;
            };
            for (declaration_index, mut declaration) in declarations.into_iter().enumerate() {
                if !normal_costs_apply {
                    if declaration
                        .decisions
                        .get("xValue")
                        .and_then(Value::as_i64)
                        .is_some_and(|value| value != 0)
                    {
                        continue;
                    }
                    declaration
                        .decisions
                        .insert("xValue".to_string(), Value::from(0));
                }
                if !self.prepare_resolution_cast_declaration(
                    card,
                    &player_id,
                    source_zone,
                    &mut declaration.decisions,
                ) {
                    continue;
                }
                if source_zone == "hand"
                    && declaration.targets.values().any(|target| {
                        matches!(
                            target,
                            TargetRef::Card { instance_id }
                                if instance_id == &card.instance_id
                        )
                    })
                {
                    continue;
                }
                declaration.decisions.insert(
                    "castSourceZone".to_string(),
                    Value::String(source_zone.to_string()),
                );
                let life_cost = self.casting_additional_life_cost(
                    &card.definition,
                    &player_id,
                    &declaration.decisions,
                );
                if !self.can_pay_life_for(&player_id, life_cost, life::LifePaymentUse::CastSpell) {
                    continue;
                }
                let mut mana_costs = if normal_costs_apply {
                    self.checked_casting_mana_costs(
                        &card.definition,
                        &player_id,
                        &declaration.decisions,
                        Some(card),
                    )?
                } else {
                    self.checked_casting_mana_costs_for_base_components(
                        &card.definition,
                        &player_id,
                        &declaration.decisions,
                        Some(card),
                        Vec::new(),
                        self.resolution_cast_command_tax(card, source_zone),
                        0,
                    )?
                };
                let mut reserved = self.casting_reservations(
                    &card.definition,
                    &player_id,
                    &declaration.decisions,
                    &declaration.targets,
                );
                let waterbend_amount = self
                    .casting_waterbend_amount(&card.definition, &declaration.decisions)
                    .max(0) as usize;
                let waterbend_sources = self.state.players[player_index]
                    .battlefield
                    .iter()
                    .filter(|permanent| {
                        !permanent.tapped
                            && !reserved.contains(&permanent.instance_id)
                            && (has_card_type(&permanent.definition, "Artifact")
                                || has_card_type(&permanent.definition, "Creature"))
                    })
                    .take(waterbend_amount)
                    .map(|permanent| permanent.instance_id.clone())
                    .collect::<Vec<_>>();
                reserved.extend(waterbend_sources.iter().cloned());
                let remaining_waterbend = waterbend_amount.saturating_sub(waterbend_sources.len());
                if remaining_waterbend > 0 {
                    mana_costs.push(format!("{{{remaining_waterbend}}}"));
                }
                let improvise_count = declaration
                    .decisions
                    .get("improviseCount")
                    .and_then(Value::as_u64)
                    .and_then(|count| usize::try_from(count).ok())
                    .unwrap_or(0);
                let Some((mana_costs, improvise_sources)) = session
                    .improvise_reduction_for_mana_costs(
                        player_index,
                        &mana_costs,
                        &reserved,
                        Some(&card.definition),
                        improvise_count,
                    )?
                else {
                    continue;
                };
                reserved.extend(improvise_sources.iter().cloned());
                let convoke_count = declaration
                    .decisions
                    .get("convokeCount")
                    .and_then(Value::as_u64)
                    .and_then(|count| usize::try_from(count).ok())
                    .unwrap_or(0);
                // CR 601.2a: restricted mana reads the zone of the cast and
                // whether the caster owns it.
                let payment_zone = crate::engine::mana_spending_policy::cast_payment_zone(
                    source_zone,
                    self.card_zone_owner_id(&card.instance_id, source_zone)
                        .is_none_or(|owner| owner == player_id),
                );
                let Some((payment, convoke_sources)) = session.convoke_payment_for_mana_costs(
                    player_index,
                    &mana_costs,
                    &reserved,
                    Some(&card.definition),
                    Some(payment_zone),
                    convoke_count,
                )?
                else {
                    continue;
                };
                let mut decisions = declaration.decisions;
                decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
                if !convoke_sources.is_empty() {
                    decisions.insert("convokeSources".to_string(), json!(convoke_sources));
                }
                if !improvise_sources.is_empty() {
                    decisions.insert("improviseSources".to_string(), json!(improvise_sources));
                }
                if !payment.pool_indices.is_empty() {
                    decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                }
                if life_cost > 0 {
                    decisions.insert("castingLifePayment".to_string(), Value::from(life_cost));
                }
                if !normal_costs_apply {
                    decisions.insert("withoutPayingManaCost".to_string(), Value::Bool(true));
                    decisions.insert("xValue".to_string(), Value::from(0));
                }
                if context == "paradigm" {
                    decisions.insert("paradigmCopy".to_string(), Value::Bool(true));
                } else {
                    decisions.insert("castDuringResolution".to_string(), Value::Bool(true));
                }
                let mut payment_sources = payment
                    .activations
                    .iter()
                    .map(|activation| activation.source_id.clone())
                    .collect::<Vec<_>>();
                payment_sources.extend(waterbend_sources);
                payment_sources.extend(improvise_sources);
                payment_sources.extend(convoke_sources);
                actions.push(LegalAction {
                    id: format!("cast:{context}:{}:{declaration_index}", card.instance_id),
                    kind: ActionKind::CastSpell,
                    player_id: player_id.clone(),
                    label: if normal_costs_apply {
                        format!("Cast {}", card.definition.name)
                    } else {
                        format!("Cast {} without paying its mana cost", card.definition.name)
                    },
                    card_instance_id: Some(card.instance_id.clone()),
                    payment_sources,
                    decisions,
                    targets: declaration.targets,
                    target_order: declaration.target_order,
                    attacker_id: None,
                    blocker_id: None,
                });
            }
        }
        Ok(actions)
    }

    pub(in crate::engine) fn card_is_executable_spell(&self, card: &CardDefinition) -> bool {
        let spell_rules = card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("spellAbility"))
            .collect::<Vec<_>>();
        // A deferred `where X` reader is certified in its bound form, as
        // `rule_supported` does (`action_result_readers.rs`).
        !spell_rules.is_empty()
            && spell_rules.into_iter().all(|rule| {
                spell_rule_supported(&crate::engine::action_result_readers::bind_rule(rule))
            })
    }

    pub(in crate::engine) fn arcade_gannon_source_for_card(
        &self,
        player_id: &str,
        card: &CardInstance,
    ) -> Option<String> {
        let active_player_id = &self.state.players[self.state.active_player].id;
        if active_player_id != player_id
            || !(has_card_type(&card.definition, "Artifact")
                || type_line_contains(&card.definition.type_line, "Human"))
        {
            return None;
        }
        self.state.players.iter().find_map(|player| {
            player
                .battlefield
                .iter()
                .filter(|source| source.controller == player_id)
                .filter(|source| {
                    self.effective_rules(&source).iter().any(|rule| {
                        battlefield_static_rule_supported(rule)
                            && rule["modifiers"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .any(|modifier| {
                                    value_kind(modifier) == Some("arcadeGraveyardCasting")
                                })
                    })
                })
                .filter(|source| {
                    source.counters.get("quest").copied().unwrap_or(0)
                        >= mana_value(&card.definition)
                })
                .find(|source| {
                    !self.state.events.iter().any(|event| {
                        event.turn_number == self.state.turn_number
                            && event.kind == "spellCast"
                            && event.player_id.as_deref() == Some(player_id)
                            && event.detail["decisions"]["arcadeGannonSource"].as_str()
                                == Some(source.instance_id.as_str())
                    })
                })
                .map(|source| source.instance_id.clone())
        })
    }
}
