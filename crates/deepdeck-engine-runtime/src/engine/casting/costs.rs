//! Casting cost payment: mana and life costs, additional costs, sacrifice,
//! discard, exile, counter, escalate and delve costs.

use super::super::*;

/// Where a spell being cast comes from (CR 601.2a): the zone its card was
/// cast from and the owner of that card, as a keyword granted to the spells
/// a player casts from a zone (`Spells you cast from exile have convoke`)
/// reads it. `None` at a caller means the origin is unknown.
#[derive(Clone, Copy, Debug)]
pub(in crate::engine) struct SpellCastOrigin<'a> {
    pub zone: &'a str,
    pub owner: &'a str,
}

/// The cast-origin fields a spell grant may carry, the same ones a casting
/// cost reduction reads (`sourceZone`, `sourceZoneNot`, `sourceZoneOwner`).
pub(in crate::engine) fn spell_grant_origin_supported(modifier: &Value) -> bool {
    let zone = |field: &str| {
        modifier
            .get(field)
            .is_none_or(|zone| matches!(zone.as_str(), Some("hand" | "graveyard" | "exile")))
    };
    zone("sourceZone")
        && zone("sourceZoneNot")
        && !(modifier.get("sourceZone").is_some() && modifier.get("sourceZoneNot").is_some())
        && modifier
            .get("sourceZoneOwner")
            .is_none_or(|owner| owner.as_str() == Some("caster"))
}

/// Whether a spell grant's cast origin admits a spell `caster_id` casts
/// from `origin` (CR 601.2a). A grant without an origin admits every spell;
/// a grant with one never admits a spell whose origin is unknown.
pub(in crate::engine) fn spell_grant_origin_admits(
    modifier: &Value,
    caster_id: &str,
    origin: Option<SpellCastOrigin<'_>>,
) -> bool {
    let zone = modifier["sourceZone"].as_str();
    let zone_not = modifier["sourceZoneNot"].as_str();
    let caster_owned = modifier["sourceZoneOwner"].as_str() == Some("caster");
    if zone.is_none() && zone_not.is_none() && !caster_owned {
        return true;
    }
    let Some(origin) = origin else {
        return false;
    };
    zone.is_none_or(|zone| zone == origin.zone)
        && zone_not.is_none_or(|zone| zone != origin.zone)
        && (!caster_owned || origin.owner == caster_id)
}

impl GameEngine {
    pub(in crate::engine) fn payment_for_mana_costs(
        &self,
        player_index: usize,
        mana_costs: &[String],
        excluded_sources: &CostReservations,
        spending_card: Option<&CardDefinition>,
    ) -> Option<ManaPayment> {
        self.payment_for_mana_costs_with_context(
            player_index,
            mana_costs,
            excluded_sources,
            spending_card,
            None,
            None,
        )
    }

    pub(in crate::engine) fn payment_for_activation_mana_costs(
        &self,
        player_index: usize,
        mana_costs: &[String],
        excluded_sources: &CostReservations,
        ability_source: &CardDefinition,
    ) -> Option<ManaPayment> {
        self.payment_for_mana_costs_with_context(
            player_index,
            mana_costs,
            excluded_sources,
            None,
            Some(ability_source),
            None,
        )
    }

    fn collect_conditional_mana_costs(
        &self,
        costs: &Value,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
        collected: &mut Vec<String>,
    ) {
        for cost in costs.as_array().into_iter().flatten() {
            match value_kind(cost) {
                Some("payMana") => {
                    if let Some(mana_cost) = cost["manaCost"].as_str() {
                        collected.push(mana_cost.to_string());
                    }
                }
                Some("conditional") => {
                    let branch =
                        if self.condition_value(&cost["condition"], controller_id, decisions) {
                            &cost["then"]
                        } else {
                            &cost["else"]
                        };
                    self.collect_conditional_mana_costs(
                        branch,
                        controller_id,
                        decisions,
                        collected,
                    );
                }
                Some("repeat") => {
                    for _ in 0..casting_cost::repeated_cost_times(cost, decisions) {
                        self.collect_conditional_mana_costs(
                            &cost["costs"],
                            controller_id,
                            decisions,
                            collected,
                        );
                    }
                }
                _ => {}
            }
        }
    }

    fn collect_conditional_life_costs(
        &self,
        costs: &Value,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
    ) -> i32 {
        costs
            .as_array()
            .into_iter()
            .flatten()
            .map(|cost| match value_kind(cost) {
                Some("payLife") => integer_value(&cost["amount"])
                    .or_else(|| {
                        (value_kind(&cost["amount"]) == Some("sourceCastXValue")).then(|| {
                            decisions
                                .get("xValue")
                                .and_then(Value::as_i64)
                                .and_then(|value| i32::try_from(value).ok())
                                .unwrap_or(0)
                        })
                    })
                    .unwrap_or(0)
                    .max(0),
                Some("conditional") => {
                    let branch =
                        if self.condition_value(&cost["condition"], controller_id, decisions) {
                            &cost["then"]
                        } else {
                            &cost["else"]
                        };
                    self.collect_conditional_life_costs(branch, controller_id, decisions)
                }
                _ => 0,
            })
            .sum()
    }

    pub(in crate::engine) fn casting_additional_life_cost(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
    ) -> i32 {
        let declared_cost = card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("spellAbility"))
            .map(|rule| {
                self.collect_conditional_life_costs(
                    &rule["declaration"]["additionalCosts"],
                    controller_id,
                    decisions,
                )
            })
            .sum::<i32>();
        let escalate_cost = escalate_cost(card)
            .filter(|cost| value_kind(cost) == Some("payLife"))
            .and_then(|cost| {
                self.numeric_expression(&cost["amount"], controller_id)
                    .or_else(|| {
                        (value_kind(&cost["amount"]) == Some("sourceCastXValue")).then(|| {
                            decisions
                                .get("xValue")
                                .and_then(Value::as_i64)
                                .and_then(|value| i32::try_from(value).ok())
                                .unwrap_or(0)
                        })
                    })
            })
            .unwrap_or(0)
            .max(0)
            .saturating_mul(escalate_payment_count(decisions) as i32);
        declared_cost.saturating_add(escalate_cost)
    }

    pub(in crate::engine) fn card_has_convoke(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        origin: Option<SpellCastOrigin<'_>>,
    ) -> bool {
        printed_keyword_abilities(card).any(convoke_ability_supported)
            || self
                .shared_battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    source.controller == controller_id
                        && value_kind(modifier) == Some("grantConvoke")
                        && modifier["spells"]["controller"]
                            .get("kind")
                            .and_then(Value::as_str)
                            == Some("controllerOf")
                        && matches_stack_filter(card, &modifier["spells"]["where"])
                        && spell_grant_origin_admits(modifier, controller_id, origin)
                        && self.spell_grant_ordinal_open(
                            modifier,
                            controller_id,
                            &modifier["spells"]["where"],
                        )
                })
    }

    pub(in crate::engine) fn card_has_improvise(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        origin: Option<SpellCastOrigin<'_>>,
    ) -> bool {
        printed_keyword_abilities(card).any(improvise_ability_supported)
            || self
                .shared_battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    source.controller == controller_id
                        && value_kind(modifier) == Some("grantImprovise")
                        && modifier["spells"]["controller"]
                            .get("kind")
                            .and_then(Value::as_str)
                            == Some("controllerOf")
                        && matches_stack_filter(card, &modifier["spells"]["where"])
                        && spell_grant_origin_admits(modifier, controller_id, origin)
                        && self.spell_grant_ordinal_open(
                            modifier,
                            controller_id,
                            &modifier["spells"]["where"],
                        )
                })
    }

    pub(in crate::engine) fn conspire_instance_count(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        origin: Option<SpellCastOrigin<'_>>,
    ) -> usize {
        let printed = card
            .printed_rules()
            .iter()
            .filter(|rule| {
                value_kind(rule) == Some("keywordAbility")
                    && value_kind(&rule["ability"]) == Some("conspire")
            })
            .count();
        let granted = self
            .shared_battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                source.controller == controller_id
                    && value_kind(modifier) == Some("grantConspire")
                    && modifier["spells"]["controller"]
                        .get("kind")
                        .and_then(Value::as_str)
                        == Some("controllerOf")
                    && matches_stack_filter(card, &modifier["spells"]["where"])
                    && spell_grant_origin_admits(modifier, controller_id, origin)
            })
            .count();
        printed + granted
    }

    pub(in crate::engine) fn replicate_costs(
        &self,
        card: &CardDefinition,
        controller_id: &str,
    ) -> Vec<String> {
        let printed = card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("keywordAbility"))
            .filter_map(|rule| {
                replicate_ability_supported(&rule["ability"])
                    .then(|| rule["ability"]["cost"]["manaCost"].as_str())
                    .flatten()
                    .map(ToOwned::to_owned)
            });
        let granted = self
            .battlefield_static_modifiers()
            .into_iter()
            .filter(move |(source, modifier)| {
                source.controller == controller_id
                    && value_kind(modifier) == Some("grantReplicate")
                    && modifier["spells"]["controller"]
                        .get("kind")
                        .and_then(Value::as_str)
                        == Some("controllerOf")
                    && matches_stack_filter(card, &modifier["spells"]["where"])
            })
            .filter_map(|(_, modifier)| {
                modifier["cost"]["manaCost"].as_str().map(ToOwned::to_owned)
            });
        printed.chain(granted).collect()
    }

    pub(in crate::engine) fn casting_reserved_permanents(
        decisions: &BTreeMap<String, Value>,
    ) -> BTreeSet<String> {
        let mut reserved = decisions
            .iter()
            .filter(|(decision_id, _)| {
                decision_id.as_str() == "castingSacrifices"
                    || decision_id.as_str() == "castingLandSacrifices"
                    || decision_id.starts_with("conspireCreatures:")
                    || decision_id.starts_with("teamworkCreatures:")
            })
            .flat_map(|(_, value)| value.as_array().into_iter().flatten())
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect::<BTreeSet<_>>();
        if let Some(instance_id) = decisions
            .get("alternativeSacrifice")
            .and_then(Value::as_str)
        {
            reserved.insert(instance_id.to_string());
        }
        if let Some(instance_id) = decisions
            .get("staticCastingSacrifice")
            .and_then(Value::as_str)
        {
            reserved.insert(instance_id.to_string());
        }
        // CR 702.180b: the creature tapped for harmonize is part of the total
        // cost; it can't also tap for mana, convoke or improvise.
        if let Some(instance_id) = decisions
            .get(super::keyword_costs::HARMONIZE_TAP_DECISION)
            .and_then(Value::as_str)
        {
            reserved.insert(instance_id.to_string());
        }
        reserved
    }

    pub(in crate::engine) fn casting_cost_choice_detail(
        &self,
        card: &CardDefinition,
        decisions: &BTreeMap<String, Value>,
        mana_costs: &[String],
    ) -> Option<String> {
        let payable_mana = mana_costs
            .iter()
            .filter(|cost| !cost.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(" + ");
        let mana_label = || {
            if payable_mana.is_empty() {
                "pay the mana cost".to_string()
            } else {
                format!("pay {payable_mana}")
            }
        };

        if let Some(use_alternative) = decisions.get("useAlternativeCost").and_then(Value::as_bool)
        {
            if !use_alternative {
                return Some(mana_label());
            }

            let mut details = self
                .selected_alternative_cost(card, decisions)
                .and_then(|ability| ability["costs"].as_array().cloned())
                .into_iter()
                .flatten()
                .filter(|cost| value_kind(cost) == Some("payLife"))
                .filter_map(|cost| integer_value(&cost["amount"]))
                .filter(|amount| *amount > 0)
                .map(|amount| format!("pay {amount} life"))
                .collect::<Vec<_>>();
            for instance_id in casting_cost::alternative_exile_ids(decisions) {
                details.push(format!(
                    "exile {} from hand",
                    self.card_name_for_instance(instance_id)
                ));
            }
            if let Some(instance_id) = decisions
                .get("alternativeReturnPermanent")
                .and_then(Value::as_str)
            {
                details.push(format!(
                    "return {} to its owner's hand",
                    self.card_name_for_instance(instance_id)
                ));
            }
            return Some(if details.is_empty() {
                "use the alternative cost".to_string()
            } else {
                details.join(" and ")
            });
        }

        if let Some(use_alternative) = decisions
            .get("useSacrificeAlternativeCost")
            .and_then(Value::as_bool)
        {
            if !use_alternative {
                return Some(mana_label());
            }
            return Some(
                decisions
                    .get("alternativeSacrifice")
                    .and_then(Value::as_str)
                    .map(|instance_id| {
                        format!("sacrifice {}", self.card_name_for_instance(instance_id))
                    })
                    .unwrap_or_else(|| "use the sacrifice alternative cost".to_string()),
            );
        }

        None
    }

    pub(in crate::engine) fn casting_additional_mana_costs(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
    ) -> Vec<String> {
        let mut costs = Vec::new();
        costs.extend(static_player_permissions::static_permission_mana_costs(
            decisions,
        ));
        for (rule_index, rule) in card.printed_rules().iter().enumerate() {
            if value_kind(rule) == Some("spellAbility") {
                self.collect_conditional_mana_costs(
                    &rule["declaration"]["additionalCosts"],
                    controller_id,
                    decisions,
                    &mut costs,
                );
            }
            if value_kind(rule) == Some("keywordAbility")
                && kicker_ability_supported(&rule["ability"])
            {
                costs.extend(casting_cost::kicker_mana_costs(&rule["ability"], decisions));
            }
            if value_kind(rule) == Some("keywordAbility")
                && escalate_ability_supported(&rule["ability"])
                && let Some(mana_cost) = rule["ability"]["cost"]["manaCost"].as_str()
            {
                costs.extend(std::iter::repeat_n(
                    mana_cost.to_string(),
                    escalate_payment_count(decisions),
                ));
            }
            if value_kind(rule) == Some("keywordAbility")
                && offspring_ability_supported(&rule["ability"])
                && decisions
                    .get(&offspring_decision_id(rule_index))
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                && let Some(mana_cost) = rule["ability"]["cost"]["manaCost"].as_str()
            {
                costs.push(mana_cost.to_string());
            }
        }
        for (instance_index, mana_cost) in self
            .replicate_costs(card, controller_id)
            .into_iter()
            .enumerate()
        {
            let count = decisions
                .get(&replicate_decision_id(instance_index))
                .and_then(Value::as_u64)
                .and_then(|count| usize::try_from(count).ok())
                .unwrap_or(0);
            costs.extend(std::iter::repeat_n(mana_cost, count));
        }
        costs.extend(keyword_programs::entwine_mana_costs(card, decisions));
        for (source, modifier) in self.battlefield_static_modifiers() {
            if value_kind(&modifier) != Some("additionalCastingCost")
                || modifier.get("spellTarget").is_some()
                || !self.event_player_reference_matches(
                    &modifier["players"],
                    &source,
                    controller_id,
                )
                || !Self::static_card_filter_matches(&source, card, &modifier["where"])
                || !self.spell_caster_turn_matches(&modifier, controller_id)
                || modifier.get("condition").is_some_and(|condition| {
                    !self.condition_value_with_source(
                        condition,
                        controller_id,
                        decisions,
                        Some(&source),
                    )
                })
            {
                continue;
            }
            // `for each EVENT` (CR 601.2f): one increase per recorded event,
            // read with the casting player as `castingPlayer`.
            let repetitions = match modifier.get("perEvent") {
                None => 1,
                Some(per_event) => self
                    .casting_event_history_count(
                        per_event,
                        controller_id,
                        &source.controller,
                        &source,
                    )
                    .and_then(|count| usize::try_from(count).ok())
                    .unwrap_or(0),
            };
            if value_kind(&modifier["cost"]) == Some("payMana")
                && let Some(mana_cost) = modifier["cost"]["manaCost"].as_str()
            {
                costs.extend(std::iter::repeat_n(mana_cost.to_string(), repetitions));
            }
        }
        let temporary_tax = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| value_kind(modifier) == Some("temporaryOpponentSpellCostIncrease"))
            .filter(|modifier| {
                modifier["playerId"].as_str() != Some(controller_id)
                    && modifier["expiresBeforeTurn"]
                        .as_u64()
                        .is_none_or(|turn| u64::from(self.state.turn_number) < turn)
                    && matches_card_filter(card, &modifier["where"])
            })
            .filter_map(|modifier| integer_value(&modifier["amount"]))
            .sum::<i32>()
            .max(0);
        if temporary_tax > 0 {
            costs.push(format!("{{{temporary_tax}}}"));
        }
        costs
    }

    pub(in crate::engine) fn casting_waterbend_amount(
        &self,
        card: &CardDefinition,
        decisions: &BTreeMap<String, Value>,
    ) -> i32 {
        let intrinsic = card
            .printed_rules()
            .iter()
            .enumerate()
            .filter(|(rule_index, rule)| {
                value_kind(rule) == Some("keywordAbility")
                    && waterbend_ability_supported(&rule["ability"])
                    && decisions
                        .get(&waterbend_decision_id(*rule_index))
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
            })
            .map(|(rule_index, rule)| {
                let cost = rule["ability"]["cost"]["manaCost"]
                    .as_str()
                    .unwrap_or_default();
                if cost.contains("{X}") {
                    decisions
                        .get(&format!("waterbendX:{rule_index}"))
                        .and_then(Value::as_i64)
                        .and_then(|value| i32::try_from(value).ok())
                        .unwrap_or(0)
                } else {
                    parse_mana_requirement(cost)
                        .map(|requirement| requirement.generic)
                        .unwrap_or(0)
                }
            })
            .sum::<i32>();
        intrinsic
            .saturating_add(
                decisions
                    .get("hamaWaterbendAmount")
                    .and_then(Value::as_i64)
                    .and_then(|value| i32::try_from(value).ok())
                    .unwrap_or(0),
            )
            .max(0)
    }

    pub(in crate::engine) fn apply_put_counter_cost(
        &mut self,
        action: &LegalAction,
        cost: &Value,
        target_id: &str,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let instance_id = action
            .targets
            .get(target_id)
            .and_then(|target| match target {
                TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                _ => None,
            })
            .ok_or_else(|| EngineError::new("counter cost target is missing"))?;
        let (player_index, card_index) = self
            .permanent_position(&instance_id)
            .ok_or_else(|| EngineError::new("counter cost target left the battlefield"))?;
        let permanent = &self.state.players[player_index].battlefield[card_index];
        if cost.get("controller").is_some() && permanent.controller != action.player_id {
            return Err(EngineError::new(
                "counter cost permanent is not controlled by the player",
            ));
        }
        if let Some(where_filter) = cost.get("where")
            && !where_filter.is_null()
            && !self.permanent_matches_effective_filter(permanent, where_filter)
        {
            return Err(EngineError::new(
                "counter cost permanent no longer matches its criteria",
            ));
        }
        let counter = cost["counter"]
            .as_str()
            .ok_or_else(|| EngineError::new("counter cost has no counter kind"))?;
        let announced = (value_kind(&cost["count"]) == Some("decisionResult"))
            .then(|| cost["count"]["decisionId"].as_str())
            .flatten()
            .and_then(|decision_id| action.decisions.get(decision_id))
            .and_then(Value::as_i64)
            .and_then(|value| i32::try_from(value).ok());
        // `blight X` with X announced as 0 puts no counter (CR 107.3a).
        if announced == Some(0) {
            return Ok(());
        }
        let count = integer_value(&cost["count"])
            .or(announced)
            .filter(|count| *count > 0)
            .ok_or_else(|| EngineError::new("counter cost has no positive count"))?;
        self.pay_counter_placement_cost(&instance_id, counter, count, &action.player_id, provider)?;
        Ok(())
    }

    pub(in crate::engine) fn remove_counter_cost_name(
        cost: &Value,
        decisions: &BTreeMap<String, Value>,
    ) -> Option<String> {
        cost["counter"].as_str().map(ToOwned::to_owned).or_else(|| {
            (value_kind(&cost["counter"]) == Some("decisionResult"))
                .then(|| cost["counter"]["decisionId"].as_str())
                .flatten()
                .and_then(|decision_id| decisions.get(decision_id))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
        })
    }

    pub(in crate::engine) fn remove_counter_cost_has_option(
        permanent: &CardInstance,
        cost: &Value,
    ) -> bool {
        let Some(count) = integer_value(&cost["count"]) else {
            return value_kind(&cost["count"]) == Some("decisionResult");
        };
        if count <= 0 {
            return false;
        }
        if let Some(counter) = cost["counter"].as_str() {
            return permanent.counters.get(counter).copied().unwrap_or(0) >= count;
        }
        value_kind(&cost["counter"]) == Some("decisionResult")
            && permanent
                .counters
                .values()
                .any(|available| *available >= count)
    }

    pub(in crate::engine) fn remove_counter_cost_is_payable(
        permanent: &CardInstance,
        cost: &Value,
        decisions: &BTreeMap<String, Value>,
    ) -> bool {
        let count = cost_payment::activated_cost_count(&cost["count"], decisions).unwrap_or(-1);
        count >= 0
            && Self::remove_counter_cost_name(cost, decisions).is_some_and(|counter| {
                permanent.counters.get(&counter).copied().unwrap_or(0) >= count
            })
    }

    pub(in crate::engine) fn casting_sacrifice_cost_targets(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
    ) -> Vec<String> {
        fn collect(
            engine: &GameEngine,
            costs: &Value,
            controller_id: &str,
            decisions: &BTreeMap<String, Value>,
            target_ids: &mut Vec<String>,
        ) {
            for cost in costs.as_array().into_iter().flatten() {
                match value_kind(cost) {
                    Some("sacrificePermanent") => {
                        if let Some(target_id) = cost["permanent"]["id"].as_str() {
                            target_ids.push(target_id.to_string());
                        }
                    }
                    Some("conditional") => {
                        let branch =
                            if engine.condition_value(&cost["condition"], controller_id, decisions)
                            {
                                &cost["then"]
                            } else {
                                &cost["else"]
                            };
                        collect(engine, branch, controller_id, decisions, target_ids);
                    }
                    _ => {}
                }
            }
        }

        let mut target_ids = Vec::new();
        for rule in card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("spellAbility"))
        {
            collect(
                self,
                &rule["declaration"]["additionalCosts"],
                controller_id,
                decisions,
                &mut target_ids,
            );
        }
        target_ids
    }

    /// Values requested by `bindPowerAs` / `bindToughnessAs` on the spell's
    /// sacrifice costs, read before the cost is paid.
    pub(in crate::engine) fn casting_sacrifice_cost_bindings(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
        targets: &BTreeMap<String, TargetRef>,
    ) -> Vec<(String, i32)> {
        let target_ids = self.casting_sacrifice_cost_targets(card, controller_id, decisions);
        let mut bound = Vec::new();
        for cost in card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("spellAbility"))
            .flat_map(|rule| rule["declaration"]["additionalCosts"].as_array())
            .flatten()
            .filter(|cost| value_kind(cost) == Some("sacrificePermanent"))
        {
            let Some(target_id) = cost["permanent"]["id"].as_str() else {
                continue;
            };
            if !target_ids.iter().any(|id| id == target_id) {
                continue;
            }
            let Some(TargetRef::Permanent { instance_id }) = targets.get(target_id) else {
                continue;
            };
            let Some((player_index, card_index)) = self.permanent_position(instance_id) else {
                continue;
            };
            let permanent = &self.state.players[player_index].battlefield[card_index];
            if let Some(binding) = cost["bindPowerAs"].as_str() {
                bound.push((binding.to_string(), self.current_power(permanent)));
            }
            if let Some(binding) = cost["bindToughnessAs"].as_str() {
                bound.push((binding.to_string(), self.current_toughness(permanent)));
            }
            bound.extend(numeric_quantities::cost_mana_value_binding(cost, permanent));
        }
        bound
    }

    pub(in crate::engine) fn apply_casting_sacrifice_costs(
        &mut self,
        action: &LegalAction,
        card: &CardDefinition,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        let target_ids =
            self.casting_sacrifice_cost_targets(card, &action.player_id, &action.decisions);
        for target_id in target_ids {
            let instance_id = action
                .targets
                .get(&target_id)
                .and_then(|target| match target {
                    TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                    _ => None,
                })
                .ok_or_else(|| EngineError::new("sacrifice cost target is missing"))?;
            let Some((player_index, card_index)) = self.permanent_position(&instance_id) else {
                return Err(EngineError::new(
                    "sacrifice cost permanent is no longer on the battlefield",
                ));
            };
            if self.state.players[player_index].battlefield[card_index].controller
                != action.player_id
            {
                return Err(EngineError::new(
                    "sacrifice cost permanent is not controlled by the caster",
                ));
            }
            self.move_permanent_to_graveyard_with(
                &instance_id,
                "sacrificed",
                replacement_pipeline::reborrow_chooser(&mut provider),
            )?;
        }
        self.apply_static_casting_sacrifice_choice(
            action,
            replacement_pipeline::reborrow_chooser(&mut provider),
        )?;
        if let Some(payments) = action
            .decisions
            .get("staticCastingCounterRemoval")
            .and_then(Value::as_array)
        {
            let required = action
                .decisions
                .get("staticCastingCounterRemovalRequired")
                .and_then(integer_value)
                .ok_or_else(|| {
                    EngineError::new("counter-removal casting cost is missing its required count")
                })?;
            let total = payments
                .iter()
                .filter_map(|payment| integer_value(&payment["count"]))
                .sum::<i32>();
            if total != required {
                return Err(EngineError::new(
                    "static casting permission has an invalid counter-removal payment",
                ));
            }
            for payment in payments {
                let instance_id = payment["cardInstanceId"]
                    .as_str()
                    .ok_or_else(|| EngineError::new("counter-removal permanent is missing"))?;
                let counter = payment["counter"]
                    .as_str()
                    .ok_or_else(|| EngineError::new("counter-removal counter is missing"))?;
                let count = integer_value(&payment["count"]).unwrap_or(0);
                let Some((player_index, card_index)) = self.permanent_position(instance_id) else {
                    return Err(EngineError::new(
                        "counter-removal creature is no longer on the battlefield",
                    ));
                };
                let permanent = &self.state.players[player_index].battlefield[card_index];
                if permanent.controller != action.player_id
                    || !self.permanent_is_creature(permanent)
                    || permanent.counters.get(counter).copied().unwrap_or(0) < count
                {
                    return Err(EngineError::new(
                        "counter-removal payment is no longer legal",
                    ));
                }
            }
            for payment in payments {
                let instance_id = payment["cardInstanceId"].as_str().unwrap_or_default();
                let counter = payment["counter"].as_str().unwrap_or_default();
                let count = integer_value(&payment["count"]).unwrap_or(0);
                let (player_index, card_index) = self
                    .permanent_position(instance_id)
                    .ok_or_else(|| EngineError::new("counter-removal creature disappeared"))?;
                let current = self.state.players[player_index].battlefield[card_index]
                    .counters
                    .get(counter)
                    .copied()
                    .unwrap_or(0);
                let remaining = current - count;
                if remaining == 0 {
                    self.state.players[player_index].battlefield[card_index]
                        .counters
                        .remove(counter);
                } else {
                    self.state.players[player_index].battlefield[card_index]
                        .counters
                        .insert(counter.to_string(), remaining);
                }
            }
        }
        Ok(())
    }

    pub(in crate::engine) fn casting_discard_cost_targets(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
    ) -> Vec<String> {
        fn collect(
            engine: &GameEngine,
            costs: &Value,
            controller_id: &str,
            decisions: &BTreeMap<String, Value>,
            target_ids: &mut Vec<String>,
        ) {
            for cost in costs.as_array().into_iter().flatten() {
                match value_kind(cost) {
                    Some("discardCard") => {
                        if let Some(target_id) = cost["card"]["id"].as_str() {
                            target_ids.push(target_id.to_string());
                        }
                    }
                    Some("conditional") => {
                        let branch =
                            if engine.condition_value(&cost["condition"], controller_id, decisions)
                            {
                                &cost["then"]
                            } else {
                                &cost["else"]
                            };
                        collect(engine, branch, controller_id, decisions, target_ids);
                    }
                    _ => {}
                }
            }
        }

        let mut target_ids = Vec::new();
        for rule in card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("spellAbility"))
        {
            collect(
                self,
                &rule["declaration"]["additionalCosts"],
                controller_id,
                decisions,
                &mut target_ids,
            );
        }
        target_ids
    }

    pub(in crate::engine) fn apply_casting_discard_costs(
        &mut self,
        action: &LegalAction,
        card: &CardDefinition,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        let target_ids =
            self.casting_discard_cost_targets(card, &action.player_id, &action.decisions);
        for target_id in target_ids {
            let instance_id = action
                .targets
                .get(&target_id)
                .and_then(|target| match target {
                    TargetRef::Card { instance_id } => Some(instance_id.clone()),
                    _ => None,
                })
                .ok_or_else(|| EngineError::new("discard cost card is missing"))?;
            let player_index = self.player_index(&action.player_id)?;
            let card_index = self.state.players[player_index]
                .hand
                .iter()
                .position(|candidate| candidate.instance_id == instance_id)
                .ok_or_else(|| EngineError::new("discard cost card is no longer in hand"))?;
            let (discarded, graveyard_destination) = self.take_hand_card_for_discard_with(
                player_index,
                card_index,
                replacement_pipeline::reborrow_chooser(&mut provider),
            )?;
            self.put_owned_card_into_prepared_graveyard(
                player_index,
                discarded,
                graveyard_destination,
            )?;
            self.record_event(
                "cardDiscarded",
                Some(action.player_id.clone()),
                Some(instance_id),
                json!({ "reason": "cost" }),
            );
            self.enqueue_card_discarded_triggers(&action.player_id);
        }
        Ok(())
    }

    fn casting_exile_cost_targets(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
    ) -> Vec<String> {
        fn collect(
            engine: &GameEngine,
            costs: &Value,
            controller_id: &str,
            decisions: &BTreeMap<String, Value>,
            target_ids: &mut Vec<String>,
        ) {
            for cost in costs.as_array().into_iter().flatten() {
                match value_kind(cost) {
                    Some("exileObject") => {
                        if let Some(target_id) = cost["object"]["id"].as_str() {
                            target_ids.push(target_id.to_string());
                        }
                    }
                    Some("conditional") => {
                        let branch =
                            if engine.condition_value(&cost["condition"], controller_id, decisions)
                            {
                                &cost["then"]
                            } else {
                                &cost["else"]
                            };
                        collect(engine, branch, controller_id, decisions, target_ids);
                    }
                    _ => {}
                }
            }
        }

        let mut target_ids = Vec::new();
        for rule in card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("spellAbility"))
        {
            collect(
                self,
                &rule["declaration"]["additionalCosts"],
                controller_id,
                decisions,
                &mut target_ids,
            );
        }
        target_ids
    }

    pub(in crate::engine) fn apply_casting_exile_costs(
        &mut self,
        action: &LegalAction,
        card: &CardDefinition,
    ) -> Result<(), EngineError> {
        for target_id in self.casting_exile_cost_targets(card, &action.player_id, &action.decisions)
        {
            match action.targets.get(&target_id) {
                Some(TargetRef::Permanent { instance_id }) => {
                    let instance_id = instance_id.clone();
                    let Some((player_index, card_index)) = self.permanent_position(&instance_id)
                    else {
                        return Err(EngineError::new(
                            "exile cost permanent is no longer on the battlefield",
                        ));
                    };
                    if self.state.players[player_index].battlefield[card_index].controller
                        != action.player_id
                    {
                        return Err(EngineError::new(
                            "exile cost permanent is not controlled by the caster",
                        ));
                    }
                    self.exile_permanent(&instance_id)?;
                }
                Some(TargetRef::Card { instance_id }) => {
                    let instance_id = instance_id.clone();
                    self.exile_chosen_card_as_cost(&action.player_id, &instance_id)?;
                }
                _ => return Err(EngineError::new("exile cost target is missing")),
            }
        }
        Ok(())
    }

    pub(in crate::engine) fn casting_put_counter_costs(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
    ) -> Vec<(String, Value)> {
        fn collect(
            engine: &GameEngine,
            costs: &Value,
            controller_id: &str,
            decisions: &BTreeMap<String, Value>,
            selected: &mut Vec<(String, Value)>,
        ) {
            for cost in costs.as_array().into_iter().flatten() {
                match value_kind(cost) {
                    Some("putCounters") => {
                        if let Some(target_id) = cost["permanent"]["id"].as_str() {
                            selected.push((target_id.to_string(), cost.clone()));
                        }
                    }
                    Some("conditional") => {
                        let branch =
                            if engine.condition_value(&cost["condition"], controller_id, decisions)
                            {
                                &cost["then"]
                            } else {
                                &cost["else"]
                            };
                        collect(engine, branch, controller_id, decisions, selected);
                    }
                    _ => {}
                }
            }
        }

        let mut selected = Vec::new();
        for rule in card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("spellAbility"))
        {
            collect(
                self,
                &rule["declaration"]["additionalCosts"],
                controller_id,
                decisions,
                &mut selected,
            );
        }
        selected
    }

    pub(in crate::engine) fn apply_casting_put_counter_costs(
        &mut self,
        action: &LegalAction,
        card: &CardDefinition,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        for (target_id, cost) in
            self.casting_put_counter_costs(card, &action.player_id, &action.decisions)
        {
            self.apply_put_counter_cost(action, &cost, &target_id, provider)?;
        }
        Ok(())
    }

    pub(in crate::engine) fn escalate_cost_target_ids(
        card: &CardDefinition,
        decisions: &BTreeMap<String, Value>,
    ) -> Vec<String> {
        let payment_count = escalate_payment_count(decisions);
        card.printed_rules()
            .iter()
            .enumerate()
            .filter(|(_, rule)| {
                value_kind(rule) == Some("keywordAbility")
                    && escalate_ability_supported(&rule["ability"])
                    && matches!(
                        value_kind(&rule["ability"]["cost"]),
                        Some("sacrificePermanent" | "discardCard")
                    )
            })
            .flat_map(|(rule_index, _)| {
                (0..payment_count)
                    .map(move |payment_index| format!("escalateCost:{rule_index}:{payment_index}"))
            })
            .collect()
    }

    pub(in crate::engine) fn apply_escalate_costs_with_provider(
        &mut self,
        action: &LegalAction,
        card: &CardDefinition,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let payment_count = escalate_payment_count(&action.decisions);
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
            for payment_index in 0..payment_count {
                self.apply_keyword_cost(
                    action,
                    cost,
                    &format!("escalateCost:{rule_index}:{payment_index}"),
                    provider,
                )?;
            }
        }
        Ok(())
    }

    pub(in crate::engine) fn apply_delve_cost(
        &mut self,
        action: &LegalAction,
        card: &CardDefinition,
        maximum: usize,
    ) -> Result<(), EngineError> {
        let selected = action
            .decisions
            .get("delveCards")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect::<Vec<_>>();
        if selected.is_empty() {
            return Ok(());
        }
        if !has_delve(card) {
            return Err(EngineError::new(
                "delve cards were selected for a spell without delve",
            ));
        }
        if selected.iter().collect::<BTreeSet<_>>().len() != selected.len() {
            return Err(EngineError::new("the same card cannot pay for delve twice"));
        }
        if selected.len() > maximum {
            return Err(EngineError::new(
                "delve cannot pay more than the spell's generic mana cost",
            ));
        }
        let player_index = self.player_index(&action.player_id)?;
        if !selected.iter().all(|instance_id| {
            self.state.players[player_index]
                .graveyard
                .iter()
                .any(|card| card.instance_id == *instance_id)
        }) {
            return Err(EngineError::new(
                "every delve payment card must still be in the caster's graveyard",
            ));
        }
        let mut exiled_ids = Vec::new();
        for instance_id in selected {
            let card_index = self.state.players[player_index]
                .graveyard
                .iter()
                .position(|card| card.instance_id == instance_id)
                .ok_or_else(|| EngineError::new("delve payment card left the graveyard"))?;
            let exiled = self.take_zone_card_for_movement(player_index, "graveyard", card_index)?;
            exiled_ids.push(exiled.instance_id.clone());
            self.put_owned_card_into_exile(player_index, exiled)?;
        }
        self.record_event(
            "cardsExiledForDelve",
            Some(action.player_id.clone()),
            action.card_instance_id.clone(),
            json!({ "cardIds": exiled_ids }),
        );
        self.enqueue_cards_left_graveyard_triggers(&action.player_id, &exiled_ids);
        Ok(())
    }
}

/// `fixedSetCost` (CR 601.2h): an additional cost paid with every payable
/// object when it is paid (`sacrifice all creatures you control`, `discard
/// your hand`, `exile all cards from your graveyard`). Nothing is announced
/// (CR 601.2b); an empty set pays it.
const FIXED_SET_COST: &str = "fixedSetCost";

/// The objects a cost recorded under `bindPaidObjectsAs` (`the total power
/// of the sacrificed creatures`, CR 608.2h) are written on the stack object
/// under that name, their last known information beside it.
const PAID_OBJECTS_FIELD: &str = "bindPaidObjectsAs";

/// The action/zone pairs a fixed-set cost pays here; anything else (a
/// revealed hand, a permanent exiled for a cost) is refused, not ignored.
pub(in crate::engine) fn fixed_set_cost_supported(cost: &Value) -> bool {
    value_kind(cost) == Some(FIXED_SET_COST)
        && matches!(
            (cost["action"].as_str(), cost["zone"].as_str()),
            (
                Some("sacrifice" | "tap" | "returnToOwnersHand"),
                Some("battlefield")
            ) | (Some("discard"), Some("hand"))
                | (Some("exile"), Some("hand" | "graveyard"))
        )
        && cost
            .get(PAID_OBJECTS_FIELD)
            .is_none_or(|binding| binding.as_str().is_some_and(|name| !name.is_empty()))
}

/// The printed value of a card characteristic outside the battlefield; a
/// missing or non-numeric value (`*`) is zero (CR 208.2a).
fn printed_number(value: Option<&str>) -> i64 {
    value
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(0)
}

impl GameEngine {
    /// The additional costs of `kind` the cast selected, the branches of
    /// its conditional costs included.
    fn selected_additional_costs_of_kind(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        decisions: &BTreeMap<String, Value>,
        kind: &str,
    ) -> Vec<Value> {
        fn collect(
            engine: &GameEngine,
            costs: &Value,
            controller_id: &str,
            decisions: &BTreeMap<String, Value>,
            kind: &str,
            selected: &mut Vec<Value>,
        ) {
            for cost in costs.as_array().into_iter().flatten() {
                match value_kind(cost) {
                    Some("conditional") => {
                        let branch =
                            if engine.condition_value(&cost["condition"], controller_id, decisions)
                            {
                                &cost["then"]
                            } else {
                                &cost["else"]
                            };
                        collect(engine, branch, controller_id, decisions, kind, selected);
                    }
                    Some(found) if found == kind => selected.push(cost.clone()),
                    _ => {}
                }
            }
        }
        let mut selected = Vec::new();
        for rule in card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("spellAbility"))
        {
            collect(
                self,
                &rule["declaration"]["additionalCosts"],
                controller_id,
                decisions,
                kind,
                &mut selected,
            );
        }
        selected
    }

    /// The last known information of each object (CR 608.2h), read before
    /// the cost moves it: current values of a permanent, printed values of
    /// a card in another zone. The format of `bound_object_lki_key`.
    fn cost_paid_objects_lki(&self, instance_ids: &[String]) -> Value {
        let mut records = serde_json::Map::new();
        for instance_id in instance_ids {
            let record = if let Some((player, index)) = self.permanent_position(instance_id) {
                let permanent = &self.state.players[player].battlefield[index];
                json!({
                    "power": self.current_power(permanent),
                    "toughness": self.current_toughness(permanent),
                    "manaValue": mana_value(&permanent.definition),
                    "controller": permanent.controller,
                    "owner": permanent.owner,
                })
            } else if let Some(card) = self.card_outside_battlefield(instance_id) {
                json!({
                    "power": printed_number(card.definition.power.as_deref()),
                    "toughness": printed_number(card.definition.toughness.as_deref()),
                    "manaValue": mana_value(&card.definition),
                    "owner": card.owner,
                })
            } else {
                continue;
            };
            records.insert(instance_id.clone(), record);
        }
        Value::Object(records)
    }

    /// Records the paid set of every recorded additional cost on the
    /// spell's decisions: the object ids under the cost's
    /// `bindPaidObjectsAs`, their last known information beside them.
    fn record_paid_object_set(
        &self,
        binding: &str,
        instance_ids: &[String],
        decisions: &mut BTreeMap<String, Value>,
    ) {
        decisions.insert(
            binding.to_owned(),
            Value::Array(instance_ids.iter().cloned().map(Value::String).collect()),
        );
        decisions.insert(
            effect_domains::bound_object_lki_key(binding),
            self.cost_paid_objects_lki(instance_ids),
        );
    }

    /// Before the costs are paid: the declared objects of each recorded
    /// chosen-objects additional cost (`sacrifice any number of
    /// creatures`), with their last known information, for the spell's
    /// effects (`the total power of the sacrificed creatures`, CR 608.2h).
    pub(in crate::engine) fn record_casting_chosen_cost_paid_sets(
        &self,
        card: &CardDefinition,
        action: &LegalAction,
        decisions: &mut BTreeMap<String, Value>,
    ) {
        for cost in self.selected_additional_costs_of_kind(
            card,
            &action.player_id,
            &action.decisions,
            "chosenObjectsCost",
        ) {
            let (Some(binding), Some(choice)) =
                (cost[PAID_OBJECTS_FIELD].as_str(), cost["choice"].as_str())
            else {
                continue;
            };
            let prefix = format!("{choice}:");
            let mut instance_ids = action
                .targets
                .iter()
                .filter(|(id, _)| id.as_str() == choice || id.starts_with(&prefix))
                .filter_map(|(_, target)| match target {
                    TargetRef::Permanent { instance_id } | TargetRef::Card { instance_id } => {
                        Some(instance_id.clone())
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            instance_ids.sort();
            instance_ids.dedup();
            self.record_paid_object_set(binding, &instance_ids, decisions);
        }
    }

    /// The objects a fixed-set cost pays with now (CR 601.2h): every
    /// permanent the caster controls, or every card in the caster's hand
    /// or graveyard, that matches the cost's `where`. The spell itself is
    /// on the stack already and never one of them (CR 601.2a). A tap cost
    /// pays only with untapped permanents.
    fn fixed_set_cost_objects(
        &self,
        cost: &Value,
        player_index: usize,
    ) -> Result<Vec<String>, EngineError> {
        let filter = cost.get("where").filter(|filter| !filter.is_null());
        let player = &self.state.players[player_index];
        let objects = match cost["zone"].as_str() {
            Some("battlefield") => self
                .state
                .players
                .iter()
                .flat_map(|owner| owner.battlefield.iter())
                .filter(|permanent| permanent.controller == player.id)
                .filter(|permanent| !permanent.flags.get("phasedOut").copied().unwrap_or(false))
                .filter(|permanent| cost["action"].as_str() != Some("tap") || !permanent.tapped)
                .filter(|permanent| {
                    filter.is_none_or(|filter| {
                        self.permanent_matches_effective_filter(permanent, filter)
                    })
                })
                .map(|permanent| permanent.instance_id.clone())
                .collect(),
            Some(zone @ ("hand" | "graveyard")) => {
                let cards = if zone == "hand" {
                    &player.hand
                } else {
                    &player.graveyard
                };
                cards
                    .iter()
                    .filter(|card| {
                        filter.is_none_or(|filter| matches_card_filter(&card.definition, filter))
                    })
                    .map(|card| card.instance_id.clone())
                    .collect()
            }
            _ => return Err(EngineError::new("a fixed-set cost has no payable zone")),
        };
        Ok(objects)
    }

    /// Pays every fixed-set additional cost of the spell just put on the
    /// stack (CR 601.2h): the set is evaluated now, its last known
    /// information is recorded on the stack object when the cost records
    /// its objects, then each object is sacrificed, tapped, returned,
    /// discarded or exiled.
    pub(in crate::engine) fn apply_casting_fixed_set_costs(
        &mut self,
        action: &LegalAction,
        card: &CardDefinition,
        stack_id: &str,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        let costs = self.selected_additional_costs_of_kind(
            card,
            &action.player_id,
            &action.decisions,
            FIXED_SET_COST,
        );
        let player_index = self.player_index(&action.player_id)?;
        for cost in &costs {
            if !fixed_set_cost_supported(cost) {
                return Err(EngineError::new(
                    "a fixed-set additional cost names an unsupported action or zone",
                ));
            }
            let objects = self.fixed_set_cost_objects(cost, player_index)?;
            if let Some(binding) = cost[PAID_OBJECTS_FIELD].as_str() {
                let mut recorded = BTreeMap::new();
                self.record_paid_object_set(binding, &objects, &mut recorded);
                let stack_object = self
                    .state
                    .stack
                    .iter_mut()
                    .find(|object| object.id == stack_id)
                    .ok_or_else(|| {
                        EngineError::new("the spell paying a fixed set left the stack")
                    })?;
                stack_object.decisions.extend(recorded);
            }
            for instance_id in &objects {
                match cost["action"].as_str().unwrap_or_default() {
                    "sacrifice" => self.move_permanent_to_graveyard_with(
                        instance_id,
                        "sacrificed",
                        replacement_pipeline::reborrow_chooser(&mut provider),
                    )?,
                    "tap" => {
                        if let Some(tapped) = self.tap_permanent(instance_id)? {
                            self.enqueue_permanent_tapped_triggers(&tapped);
                        }
                    }
                    "returnToOwnersHand" => self.return_permanent_to_hand(instance_id)?,
                    "discard" => self.discard_card_as_cost_with(
                        &action.player_id,
                        instance_id,
                        replacement_pipeline::reborrow_chooser(&mut provider),
                    )?,
                    _ => self.exile_chosen_card_as_cost(&action.player_id, instance_id)?,
                }
            }
        }
        Ok(())
    }
}
