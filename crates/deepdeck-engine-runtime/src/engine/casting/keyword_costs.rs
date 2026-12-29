//! Keyword and alternative casting costs (flashback, conspire, optional and
//! alternative sacrifices).

use super::super::*;

/// The timing an alternative cost grants its spell (`timing` of the
/// `alternativeCost` ability): any time its caster could cast an instant.
const INSTANT_TIMING: &str = "instant";

/// The decision naming the creature a harmonize declaration taps.
pub(in crate::engine) const HARMONIZE_TAP_DECISION: &str = "harmonizeTap";

impl GameEngine {
    /// Whether a printed alternative cost of the card grants instant timing
    /// and its condition holds now (sneak during the declare blockers step of
    /// the caster's turn, CR 702.190a; offering at any time, CR 702.48a).
    pub(in crate::engine) fn alternative_cost_grants_instant_timing(
        &self,
        controller_id: &str,
        card: &CardDefinition,
    ) -> bool {
        card.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("keywordAbility")
                && alternative_cost_supported(&rule["ability"])
                && rule["ability"]["timing"].as_str() == Some(INSTANT_TIMING)
                && rule["ability"].get("condition").is_none_or(|condition| {
                    self.condition_value(condition, controller_id, &BTreeMap::new())
                })
        })
    }

    /// Whether a casting declaration pays an alternative cost that grants
    /// instant timing.
    pub(in crate::engine) fn declaration_uses_instant_timing_alternative(
        declaration: &CastingDeclaration,
    ) -> bool {
        declaration
            .decisions
            .get("useAlternativeCost")
            .and_then(Value::as_bool)
            == Some(true)
            && declaration
                .decisions
                .get("effectiveAlternativeCost")
                .is_some_and(|ability| ability["timing"].as_str() == Some(INSTANT_TIMING))
    }

    pub(in crate::engine) fn apply_keyword_cost(
        &mut self,
        action: &LegalAction,
        cost: &Value,
        target_id: &str,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        match value_kind(cost) {
            Some("compositeCost") => {
                for (index, part) in cost["costs"].as_array().into_iter().flatten().enumerate() {
                    self.apply_keyword_cost(
                        action,
                        part,
                        &format!("{target_id}{index}"),
                        provider,
                    )?;
                }
                Ok(())
            }
            Some("payMana") => Ok(()),
            Some("behold") => {
                let required = integer_value(&cost["count"])
                    .and_then(|count| usize::try_from(count).ok())
                    .ok_or_else(|| EngineError::new("behold count is invalid"))?;
                let selected = action
                    .decisions
                    .get(target_id)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>();
                if selected.len() != required
                    || selected.iter().collect::<BTreeSet<_>>().len() != required
                {
                    return Err(EngineError::new(
                        "behold requires the exact number of distinct cards",
                    ));
                }
                let player_index = self.player_index(&action.player_id)?;
                for instance_id in selected {
                    let battlefield_match = self.state.players[player_index]
                        .battlefield
                        .iter()
                        .any(|card| {
                            card.instance_id == instance_id
                                && card.controller == action.player_id
                                && matches_card_filter_with_decisions(
                                    &card.definition,
                                    &cost["where"],
                                    &action.decisions,
                                )
                        });
                    let hand_match = self.state.players[player_index].hand.iter().any(|card| {
                        card.instance_id == instance_id
                            && matches_card_filter_with_decisions(
                                &card.definition,
                                &cost["where"],
                                &action.decisions,
                            )
                    });
                    if !battlefield_match && !hand_match {
                        return Err(EngineError::new("a selected card can no longer be beheld"));
                    }
                    if hand_match {
                        self.record_event(
                            "cardRevealed",
                            Some(action.player_id.clone()),
                            Some(instance_id.clone()),
                            json!({ "reason": "behold" }),
                        );
                    }
                    self.record_event(
                        "cardBeheld",
                        Some(action.player_id.clone()),
                        Some(instance_id),
                        json!({ "reason": "cost" }),
                    );
                }
                Ok(())
            }
            Some("payLife") => {
                let amount = self
                    .numeric_expression(&cost["amount"], &action.player_id)
                    .ok_or_else(|| EngineError::new("keyword life cost is not numeric"))?;
                let player_index = self.player_index(&action.player_id)?;
                if !self.can_pay_life_for(
                    &action.player_id,
                    amount,
                    life::LifePaymentUse::CastSpell,
                ) {
                    return Err(EngineError::new("keyword life cost is no longer payable"));
                }
                self.pay_life(
                    player_index,
                    amount,
                    action.card_instance_id.as_deref(),
                    "keywordCost",
                );
                Ok(())
            }
            Some("tap") if cost.get("where").is_some() => {
                let instance_id = action
                    .targets
                    .get(target_id)
                    .and_then(|target| match target {
                        TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                        _ => None,
                    })
                    .ok_or_else(|| EngineError::new("keyword tap cost target is missing"))?;
                let (player_index, card_index) = self
                    .permanent_position(&instance_id)
                    .ok_or_else(|| EngineError::new("keyword tap cost left the battlefield"))?;
                let permanent = &self.state.players[player_index].battlefield[card_index];
                if permanent.controller != action.player_id
                    || permanent.tapped
                    || !self.permanent_matches_effective_filter(permanent, &cost["where"])
                {
                    return Err(EngineError::new(
                        "permanent cannot pay the keyword tap cost",
                    ));
                }
                let tapped = self
                    .tap_permanent(&instance_id)?
                    .ok_or_else(|| EngineError::new("keyword tap cost could not be paid"))?;
                self.enqueue_permanent_tapped_triggers(&tapped);
                Ok(())
            }
            Some("sacrificePermanent") => {
                let instance_id = action
                    .targets
                    .get(target_id)
                    .and_then(|target| match target {
                        TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                        _ => None,
                    })
                    .ok_or_else(|| EngineError::new("keyword sacrifice cost target is missing"))?;
                let (player_index, card_index) = self
                    .permanent_position(&instance_id)
                    .ok_or_else(|| EngineError::new("keyword sacrifice left the battlefield"))?;
                let permanent = &self.state.players[player_index].battlefield[card_index];
                if permanent.controller != action.player_id
                    || !self.permanent_matches_effective_filter(permanent, &cost["where"])
                {
                    return Err(EngineError::new(
                        "permanent cannot pay the keyword sacrifice cost",
                    ));
                }
                self.move_permanent_to_graveyard_with(
                    &instance_id,
                    "sacrificed",
                    Some(&mut *provider),
                )
            }
            Some("putCounters") => self.apply_put_counter_cost(action, cost, target_id, provider),
            Some("putCountersOnSource") => {
                let instance_id = action
                    .card_instance_id
                    .as_deref()
                    .ok_or_else(|| EngineError::new("counter cost source is missing"))?;
                let counter = cost["counter"]
                    .as_str()
                    .ok_or_else(|| EngineError::new("counter cost has no counter kind"))?;
                let count = integer_value(&cost["count"])
                    .filter(|count| *count > 0)
                    .ok_or_else(|| EngineError::new("counter cost has no positive count"))?;
                self.pay_counter_placement_cost(
                    instance_id,
                    counter,
                    count,
                    &action.player_id,
                    provider,
                )?;
                Ok(())
            }
            Some("returnPermanentToOwnersHand") => {
                let instance_id = action
                    .targets
                    .get(target_id)
                    .and_then(|target| match target {
                        TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                        _ => None,
                    })
                    .ok_or_else(|| EngineError::new("keyword return cost target is missing"))?;
                let (player_index, card_index) = self
                    .permanent_position(&instance_id)
                    .ok_or_else(|| EngineError::new("keyword return cost left the battlefield"))?;
                let permanent = &self.state.players[player_index].battlefield[card_index];
                if permanent.controller != action.player_id
                    || !self.permanent_matches_effective_filter(permanent, &cost["where"])
                    || self.static_modifier_applies_to("cantBeBeamedUp", permanent)
                {
                    return Err(EngineError::new(
                        "permanent cannot pay the keyword return cost",
                    ));
                }
                self.return_permanent_to_hand(&instance_id)
            }
            Some("discardCard") => {
                let instance_id = action
                    .targets
                    .get(target_id)
                    .and_then(|target| match target {
                        TargetRef::Card { instance_id } => Some(instance_id.clone()),
                        _ => None,
                    })
                    .ok_or_else(|| EngineError::new("keyword discard cost target is missing"))?;
                let player_index = self.player_index(&action.player_id)?;
                let card_index = self.state.players[player_index]
                    .hand
                    .iter()
                    .position(|candidate| {
                        candidate.instance_id == instance_id
                            && matches_card_filter(&candidate.definition, &cost["where"])
                    })
                    .ok_or_else(|| EngineError::new("keyword discard is no longer payable"))?;
                let (discarded, graveyard_destination) = self.take_hand_card_for_discard_with(
                    player_index,
                    card_index,
                    Some(&mut *provider as &mut dyn DecisionProvider),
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
                Ok(())
            }
            // `Discard X cards` (CR 107.3, 601.2h): the declared selection
            // of exactly the announced X distinct cards of the caster's hand.
            Some("discardChosenCards") => {
                let required = action
                    .decisions
                    .get("xValue")
                    .and_then(Value::as_i64)
                    .and_then(|count| usize::try_from(count).ok())
                    .ok_or_else(|| EngineError::new("keyword discard needs the announced X"))?;
                let selected = action
                    .decisions
                    .get(target_id)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>();
                if selected.len() != required
                    || selected.iter().collect::<BTreeSet<_>>().len() != required
                {
                    return Err(EngineError::new(
                        "keyword discard requires exactly X distinct cards",
                    ));
                }
                let player_index = self.player_index(&action.player_id)?;
                for instance_id in &selected {
                    let card_index = self.state.players[player_index]
                        .hand
                        .iter()
                        .position(|candidate| {
                            &candidate.instance_id == instance_id
                                && matches_card_filter_with_decisions(
                                    &candidate.definition,
                                    &cost["where"],
                                    &action.decisions,
                                )
                        })
                        .ok_or_else(|| EngineError::new("keyword discard is no longer payable"))?;
                    let (discarded, graveyard_destination) = self.take_hand_card_for_discard_with(
                        player_index,
                        card_index,
                        Some(&mut *provider as &mut dyn DecisionProvider),
                    )?;
                    self.put_owned_card_into_prepared_graveyard(
                        player_index,
                        discarded,
                        graveyard_destination,
                    )?;
                    self.record_event(
                        "cardDiscarded",
                        Some(action.player_id.clone()),
                        Some(instance_id.clone()),
                        json!({ "reason": "cost" }),
                    );
                }
                if !selected.is_empty() {
                    self.enqueue_card_discarded_triggers(&action.player_id);
                }
                Ok(())
            }
            _ => Err(EngineError::new("unsupported keyword cost")),
        }
    }

    /// Harmonize (CR 702.180a-b): each declaration casts the card from the
    /// graveyard without tapping a creature, or taps one untapped creature
    /// the caster controls, whose power reduces the total cost by that much
    /// generic mana. A creature without power reduces nothing and is no
    /// candidate.
    pub(in crate::engine) fn expand_harmonize_declarations(
        &self,
        controller_id: &str,
        assignments: Vec<CastingDeclaration>,
    ) -> Vec<CastingDeclaration> {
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
            .map(|permanent| (permanent.instance_id.clone(), self.current_power(permanent)))
            .filter(|(_, power)| *power > 0)
            .collect::<Vec<_>>();
        let mut expanded = Vec::new();
        for assignment in assignments {
            expanded.push(assignment.clone());
            for (instance_id, power) in &candidates {
                if expanded.len() >= MAX_DECLARATION_OPTIONS {
                    break;
                }
                let mut tapped = assignment.clone();
                tapped.decisions.insert(
                    HARMONIZE_TAP_DECISION.to_string(),
                    Value::String(instance_id.clone()),
                );
                keyword_programs::add_declared_generic_reduction(&mut tapped.decisions, *power);
                expanded.push(tapped);
            }
        }
        expanded
    }

    /// Taps the creature a harmonize declaration chose as the total cost is
    /// paid (CR 702.180b); it must still be an untapped creature the caster
    /// controls.
    fn pay_harmonize_tap(&mut self, action: &LegalAction) -> Result<(), EngineError> {
        let Some(instance_id) = action
            .decisions
            .get(HARMONIZE_TAP_DECISION)
            .and_then(Value::as_str)
        else {
            return Ok(());
        };
        let (player_index, card_index) = self
            .permanent_position(instance_id)
            .ok_or_else(|| EngineError::new("the harmonize creature left the battlefield"))?;
        let permanent = &self.state.players[player_index].battlefield[card_index];
        if permanent.controller != action.player_id
            || permanent.tapped
            || !self.permanent_is_creature(permanent)
        {
            return Err(EngineError::new(
                "the creature cannot be tapped for the harmonize cost",
            ));
        }
        let tapped = self
            .tap_permanent(instance_id)?
            .ok_or_else(|| EngineError::new("the harmonize creature could not be tapped"))?;
        self.enqueue_permanent_tapped_triggers(&tapped);
        Ok(())
    }

    pub(in crate::engine) fn apply_flashback_cost(
        &mut self,
        action: &LegalAction,
        card: &CardDefinition,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        if action
            .decisions
            .get("useFlashback")
            .and_then(Value::as_bool)
            != Some(true)
        {
            return Ok(());
        }
        let cost = action
            .decisions
            .get("effectiveFlashbackCost")
            .cloned()
            .or_else(|| flashback_cost(card).cloned())
            .ok_or_else(|| EngineError::new("flashback cost is missing"))?;
        self.apply_keyword_cost(action, &cost, "flashbackCost", provider)?;
        self.pay_harmonize_tap(action)
    }

    pub(in crate::engine) fn apply_optional_casting_sacrifices(
        &mut self,
        action: &LegalAction,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<usize, EngineError> {
        let instance_ids = action
            .decisions
            .get("castingSacrifices")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect::<Vec<_>>();
        if instance_ids.iter().collect::<BTreeSet<_>>().len() != instance_ids.len() {
            return Err(EngineError::new(
                "the same creature cannot be sacrificed twice",
            ));
        }
        for instance_id in &instance_ids {
            let Some((player_index, card_index)) = self.permanent_position(instance_id) else {
                return Err(EngineError::new(
                    "casting sacrifice is no longer on the battlefield",
                ));
            };
            let permanent = &self.state.players[player_index].battlefield[card_index];
            if permanent.controller != action.player_id || !self.permanent_is_creature(permanent) {
                return Err(EngineError::new(
                    "casting sacrifice must be a creature controlled by the caster",
                ));
            }
        }
        for instance_id in &instance_ids {
            self.move_permanent_to_graveyard_with(
                instance_id,
                "sacrificed",
                replacement_pipeline::reborrow_chooser(&mut provider),
            )?;
        }
        Ok(instance_ids.len())
    }

    pub(in crate::engine) fn apply_alternative_sacrifice_cost(
        &mut self,
        action: &LegalAction,
        card: &CardDefinition,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        if action
            .decisions
            .get("useSacrificeAlternativeCost")
            .and_then(Value::as_bool)
            != Some(true)
        {
            return Ok(());
        }
        let instance_id = action
            .decisions
            .get("alternativeSacrifice")
            .and_then(Value::as_str)
            .ok_or_else(|| EngineError::new("alternative sacrifice has no permanent"))?;
        let where_filter = card
            .printed_rules()
            .iter()
            .find_map(|rule| {
                (value_kind(rule) == Some("keywordAbility")
                    && sacrifice_creature_alternative_cost_supported(&rule["ability"]))
                .then_some(&rule["ability"]["where"])
            })
            .ok_or_else(|| EngineError::new("alternative sacrifice rule is missing"))?;
        let Some((player_index, card_index)) = self.permanent_position(instance_id) else {
            return Err(EngineError::new(
                "alternative sacrifice permanent left the battlefield",
            ));
        };
        let permanent = &self.state.players[player_index].battlefield[card_index];
        if permanent.controller != action.player_id
            || !self.permanent_matches_effective_filter(permanent, where_filter)
        {
            return Err(EngineError::new(
                "permanent cannot pay the alternative sacrifice cost",
            ));
        }
        self.move_permanent_to_graveyard_with(
            instance_id,
            "sacrificed",
            replacement_pipeline::reborrow_chooser(&mut provider),
        )
    }

    pub(in crate::engine) fn apply_nonmana_alternative_cost(
        &mut self,
        action: &LegalAction,
        card: &CardDefinition,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        if action
            .decisions
            .get("useAlternativeCost")
            .and_then(Value::as_bool)
            != Some(true)
        {
            return Ok(());
        }
        let ability = self
            .selected_alternative_cost(card, &action.decisions)
            .ok_or_else(|| EngineError::new("alternative cost rule is missing"))?;
        let costs = ability["costs"]
            .as_array()
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        let life_payment = costs
            .iter()
            .filter(|cost| value_kind(cost) == Some("payLife"))
            .filter_map(|cost| integer_value(&cost["amount"]))
            .sum::<i32>();
        let player_index = self.player_index(&action.player_id)?;
        if !self.can_pay_life_for(
            &action.player_id,
            life_payment,
            life::LifePaymentUse::CastSpell,
        ) {
            return Err(EngineError::new("not enough life for the alternative cost"));
        }
        self.pay_life(
            player_index,
            life_payment,
            action.card_instance_id.as_deref(),
            "alternativeCost",
        );
        let mut paid_object = None;
        if let Some(exile_cost) = costs
            .iter()
            .find(|cost| value_kind(cost) == Some("exileCard"))
        {
            let instance_ids = casting_cost::alternative_exile_ids(&action.decisions)
                .into_iter()
                .map(ToOwned::to_owned)
                .collect::<Vec<_>>();
            if instance_ids.is_empty() {
                return Err(EngineError::new("alternative exile card is missing"));
            }
            if Some(instance_ids.len()) != casting_cost::alternative_exile_count(exile_cost)
                || instance_ids.iter().collect::<BTreeSet<_>>().len() != instance_ids.len()
            {
                return Err(EngineError::new(
                    "the alternative cost exiles exactly its number of distinct cards",
                ));
            }
            for instance_id in &instance_ids {
                let card_index = self.state.players[player_index]
                    .hand
                    .iter()
                    .position(|candidate| {
                        candidate.instance_id == *instance_id
                            && matches_card_filter(&candidate.definition, &exile_cost["where"])
                    })
                    .ok_or_else(|| EngineError::new("alternative exile card is no longer legal"))?;
                // CR 107.3: the exiled card's mana value is the X the
                // declaration announced.
                if exile_cost["declaresX"].as_str() == Some("manaValue")
                    && action.decisions.get("xValue").and_then(Value::as_i64)
                        != Some(i64::from(mana_value(
                            &self.state.players[player_index].hand[card_index].definition,
                        )))
                {
                    return Err(EngineError::new(
                        "the exiled card's mana value must be the declared X",
                    ));
                }
                let mut exiled =
                    self.take_zone_card_for_movement(player_index, "hand", card_index)?;
                let owner_index = self.player_index(&exiled.owner)?;
                exiled.controller = exiled.owner.clone();
                self.put_owned_card_into_exile(owner_index, exiled)?;
            }
            paid_object = instance_ids.first().cloned();
        }
        if let Some(return_cost) = costs
            .iter()
            .find(|cost| value_kind(cost) == Some("returnPermanentToOwnersHand"))
        {
            let instance_id = action
                .decisions
                .get("alternativeReturnPermanent")
                .and_then(Value::as_str)
                .ok_or_else(|| EngineError::new("alternative returned permanent is missing"))?;
            let Some((permanent_player, permanent_index)) = self.permanent_position(instance_id)
            else {
                return Err(EngineError::new("alternative returned permanent left play"));
            };
            let permanent = &self.state.players[permanent_player].battlefield[permanent_index];
            if permanent.controller != action.player_id
                || !self.permanent_matches_effective_filter(permanent, &return_cost["where"])
            {
                return Err(EngineError::new(
                    "permanent cannot pay the alternative return cost",
                ));
            }
            self.return_permanent_to_hand(instance_id)?;
            paid_object = Some(instance_id.to_string());
        }
        if let Some(paid) = self.apply_alternative_object_payments(
            action,
            &ability,
            replacement_pipeline::reborrow_chooser(&mut provider),
        )? {
            paid_object = Some(paid);
        }
        self.record_event(
            "alternativeCostPaid",
            Some(action.player_id.clone()),
            paid_object,
            json!({ "lifePaid": life_payment }),
        );
        Ok(())
    }

    pub(in crate::engine) fn apply_casting_land_sacrifices(
        &mut self,
        action: &LegalAction,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        let instance_ids = action
            .decisions
            .get("castingLandSacrifices")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect::<Vec<_>>();
        if instance_ids.is_empty() {
            return Ok(());
        }
        if instance_ids.iter().collect::<BTreeSet<_>>().len() != instance_ids.len() {
            return Err(EngineError::new("the same land cannot be sacrificed twice"));
        }
        let controlled_land_count = self
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|permanent| {
                permanent.controller == action.player_id && is_land(&permanent.definition)
            })
            .count();
        let required = controlled_land_count.div_ceil(2);
        if instance_ids.len() != required {
            return Err(EngineError::new(format!(
                "casting cost requires sacrificing {required} lands"
            )));
        }
        for instance_id in &instance_ids {
            let Some((player_index, card_index)) = self.permanent_position(instance_id) else {
                return Err(EngineError::new(
                    "casting land sacrifice is no longer on the battlefield",
                ));
            };
            let permanent = &self.state.players[player_index].battlefield[card_index];
            if permanent.controller != action.player_id || !is_land(&permanent.definition) {
                return Err(EngineError::new(
                    "casting land sacrifice must be a land controlled by the caster",
                ));
            }
        }
        for instance_id in instance_ids {
            self.move_permanent_to_graveyard_with(
                &instance_id,
                "sacrificed",
                replacement_pipeline::reborrow_chooser(&mut provider),
            )?;
        }
        Ok(())
    }

    pub(in crate::engine) fn apply_conspire_costs(
        &mut self,
        action: &LegalAction,
        spell: &CardDefinition,
    ) -> Result<usize, EngineError> {
        let spell_colors = card_color_symbols(spell);
        let selections = action
            .decisions
            .iter()
            .filter(|(decision_id, _)| decision_id.starts_with("conspireCreatures:"))
            .filter_map(|(_, value)| value.as_array())
            .filter(|values| !values.is_empty())
            .map(|values| {
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let all_ids = selections.iter().flatten().cloned().collect::<Vec<_>>();
        if all_ids.iter().collect::<BTreeSet<_>>().len() != all_ids.len() {
            return Err(EngineError::new(
                "a creature cannot pay more than one conspire cost",
            ));
        }
        for selection in &selections {
            if selection.len() != 2 {
                return Err(EngineError::new(
                    "a paid conspire cost requires two creatures",
                ));
            }
            for instance_id in selection {
                let Some((player_index, card_index)) = self.permanent_position(instance_id) else {
                    return Err(EngineError::new(
                        "a conspire creature is no longer on the battlefield",
                    ));
                };
                let permanent = &self.state.players[player_index].battlefield[card_index];
                if permanent.controller != action.player_id
                    || permanent.tapped
                    || !self.permanent_is_creature(permanent)
                    || card_color_symbols(&permanent.definition).is_disjoint(&spell_colors)
                {
                    return Err(EngineError::new(
                        "a selected creature cannot pay the conspire cost",
                    ));
                }
            }
        }
        for instance_id in all_ids {
            if let Some(source) = self.tap_permanent(&instance_id)? {
                self.enqueue_permanent_tapped_triggers(&source);
            }
        }
        Ok(selections.len())
    }
}
