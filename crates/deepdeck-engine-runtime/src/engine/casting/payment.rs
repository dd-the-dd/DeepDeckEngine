//! Validating and applying a chosen action's payment: splice, escape,
//! impending, convoke, improvise and teamwork.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn hand_position(
        &self,
        player_index: usize,
        instance_id: &str,
    ) -> Result<usize, EngineError> {
        self.state.hand_position(player_index, instance_id)
    }

    pub(in crate::engine) fn take_action_source_card(
        &mut self,
        player_index: usize,
        action: &LegalAction,
    ) -> Result<(CardInstance, card_zone_transition::CardMovementSource), EngineError> {
        let instance_id = action
            .card_instance_id
            .as_deref()
            .ok_or_else(|| EngineError::new("card action has no source card"))?;
        let source_zone = action
            .decisions
            .get("castSourceZone")
            .and_then(Value::as_str)
            .unwrap_or("hand");
        let movement_source = self
            .prepare_card_movement_source(instance_id, None)?
            .filter(|source| source.zone.name() == source_zone)
            .ok_or_else(|| EngineError::new("card action source identity/zone is unavailable"))?;
        let card = match source_zone {
            "hand" => {
                let mut found = None;
                for candidate in &mut self.state.players {
                    if let Some(card_index) = candidate
                        .hand
                        .iter()
                        .position(|card| card.instance_id == instance_id)
                    {
                        found = Some(candidate.hand.remove(card_index));
                        break;
                    }
                }
                found.ok_or_else(|| {
                    EngineError::new(format!(
                        "card is not in declared source zone {source_zone}: {instance_id}"
                    ))
                })?
            }
            "exile" | "graveyard" => {
                let mut found = None;
                for candidate in &mut self.state.players {
                    let zone = if source_zone == "exile" {
                        &mut candidate.exile
                    } else {
                        &mut candidate.graveyard
                    };
                    if let Some(card_index) =
                        zone.iter().position(|card| card.instance_id == instance_id)
                    {
                        found = Some(zone.remove(card_index));
                        break;
                    }
                }
                found.ok_or_else(|| {
                    EngineError::new(format!(
                        "card is not in declared source zone {source_zone}: {instance_id}"
                    ))
                })?
            }
            "commandZone" => {
                let zone = &mut self.state.players[player_index].command_zone;
                let card_index = zone
                    .iter()
                    .position(|card| card.instance_id == instance_id)
                    .ok_or_else(|| {
                        EngineError::new(format!(
                            "card is not in declared source zone {source_zone}: {instance_id}"
                        ))
                    })?;
                zone.remove(card_index)
            }
            // CR 400.11a: a card its player owns outside the game, played
            // through a zone permission, which this play uses up.
            "outsideGame" => {
                let permission = self
                    .card_outside_battlefield(instance_id)
                    .and_then(|card| self.zone_play_permission_index(&action.player_id, card));
                let Some(permission) = permission else {
                    return Err(EngineError::new(
                        "no permission admits the card from outside the game",
                    ));
                };
                self.use_zone_play_permission(permission);
                let zone = &mut self.state.players[player_index].sideboard;
                let card_index = zone
                    .iter()
                    .position(|card| card.instance_id == instance_id)
                    .ok_or_else(|| {
                        EngineError::new(format!(
                            "card is not in declared source zone {source_zone}: {instance_id}"
                        ))
                    })?;
                zone.remove(card_index)
            }
            "library" => {
                let zone = &mut self.state.players[player_index].library;
                let card_index = zone
                    .iter()
                    .position(|card| card.instance_id == instance_id)
                    .ok_or_else(|| {
                        EngineError::new(format!(
                            "card is not in declared source zone {source_zone}: {instance_id}"
                        ))
                    })?;
                if card_index + 1 != zone.len()
                    && !resolution_casting::observed_library_position_admitted(&action.decisions)
                {
                    return Err(EngineError::new("only the top library card can be played"));
                }
                zone.remove(card_index)
            }
            _ => {
                return Err(EngineError::new(format!(
                    "unsupported card action source zone: {source_zone}"
                )));
            }
        };
        self.state
            .permissions
            .retain(|permission| permission["cardInstanceId"].as_str() != Some(instance_id));
        Ok((card, movement_source))
    }

    pub(in crate::engine) fn validate_splice_selection(
        &self,
        action: &LegalAction,
        receiving_spell: &CardDefinition,
    ) -> Result<Vec<Value>, EngineError> {
        let selected_values = match action.decisions.get("splicedCards") {
            Some(value) => value
                .as_array()
                .ok_or_else(|| EngineError::new("splicedCards must be an array"))?,
            None => {
                if action.decisions.contains_key("spliceManaCosts") {
                    return Err(EngineError::new(
                        "splice mana costs were declared without a spliced card",
                    ));
                }
                return Ok(Vec::new());
            }
        };
        let selected_ids = selected_values
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .ok_or_else(|| EngineError::new("a spliced card id is invalid"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if selected_ids.iter().collect::<BTreeSet<_>>().len() != selected_ids.len() {
            return Err(EngineError::new(
                "the same card cannot be spliced onto a spell more than once",
            ));
        }
        if action
            .card_instance_id
            .as_deref()
            .is_some_and(|casting_id| {
                selected_ids
                    .iter()
                    .any(|selected_id| *selected_id == casting_id)
            })
        {
            return Err(EngineError::new(
                "the spell being cast cannot also provide a splice ability",
            ));
        }

        let player_index = self.player_index(&action.player_id)?;
        let mut expected_mana_costs = Vec::new();
        let mut spliced_rules = Vec::new();
        for instance_id in selected_ids {
            let splice_card = self.state.players[player_index]
                .hand
                .iter()
                .find(|card| card.instance_id == instance_id)
                .ok_or_else(|| EngineError::new("a spliced card is no longer in hand"))?;
            let ability = splice_ability(&splice_card.definition)
                .ok_or_else(|| EngineError::new("the selected card does not have splice"))?;
            if !matches_card_filter(receiving_spell, &ability["onto"]) {
                return Err(EngineError::new(
                    "the selected splice ability does not match the receiving spell",
                ));
            }
            let rules = scoped_splice_spell_rules(splice_card);
            if rules.is_empty()
                || !rules.iter().all(|rule| {
                    spell_rule_supported(&crate::engine::action_result_readers::bind_rule(rule))
                })
            {
                return Err(EngineError::new(
                    "the selected splice effects are not executable",
                ));
            }
            spliced_rules.extend(rules);
            if let Some(mana_cost) = ability["cost"]["manaCost"].as_str() {
                expected_mana_costs.push(mana_cost.to_string());
            }
        }
        let declared_mana_costs = action
            .decisions
            .get("spliceManaCosts")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|value| {
                value
                    .as_str()
                    .map(ToOwned::to_owned)
                    .ok_or_else(|| EngineError::new("a splice mana cost is invalid"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if declared_mana_costs != expected_mana_costs {
            return Err(EngineError::new(
                "the declared splice mana costs do not match the selected cards",
            ));
        }
        Ok(spliced_rules)
    }

    pub(in crate::engine) fn validate_escape_selection(
        &self,
        action: &LegalAction,
        escaping_card: &CardDefinition,
    ) -> Result<(), EngineError> {
        let uses_escape = action
            .decisions
            .get("useEscape")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let Some(ability) = escape_ability(escaping_card) else {
            if uses_escape || action.decisions.contains_key("escapeExileCards") {
                return Err(EngineError::new(
                    "escape was declared for a card without a supported escape ability",
                ));
            }
            return Ok(());
        };
        let exile_cost = &ability["costs"][1];
        let decision_id = exile_cost["decisionId"]
            .as_str()
            .ok_or_else(|| EngineError::new("escape exile decision id is missing"))?;
        if !uses_escape {
            if action.decisions.contains_key(decision_id)
                || action
                    .decisions
                    .contains_key(&payment_count_key(decision_id))
                || action
                    .decisions
                    .contains_key(&payment_deferred_key(decision_id))
            {
                return Err(EngineError::new(
                    "escape cards were selected without using escape",
                ));
            }
            return Ok(());
        }
        if action
            .decisions
            .get("castSourceZone")
            .and_then(Value::as_str)
            != Some("graveyard")
        {
            return Err(EngineError::new(
                "escape can cast its card only from its controller's graveyard",
            ));
        }
        let selected = action
            .decisions
            .get(decision_id)
            .and_then(Value::as_array)
            .ok_or_else(|| EngineError::new("escape graveyard selection is missing"))?;
        let selected_ids = selected
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .ok_or_else(|| EngineError::new("an escape card id is invalid"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if selected_ids.iter().collect::<BTreeSet<_>>().len() != selected_ids.len() {
            return Err(EngineError::new(
                "the same graveyard card cannot pay an escape cost twice",
            ));
        }
        if action.card_instance_id.as_deref().is_some_and(|source_id| {
            selected_ids
                .iter()
                .any(|selected_id| *selected_id == source_id)
        }) {
            return Err(EngineError::new(
                "the escaping card cannot exile itself to pay its escape cost",
            ));
        }
        let player_index = self.player_index(&action.player_id)?;
        let selected_cards = selected_ids
            .iter()
            .map(|instance_id| {
                self.state.players[player_index]
                    .graveyard
                    .iter()
                    .find(|card| {
                        card.instance_id == *instance_id
                            && matches_card_filter(&card.definition, &exile_cost["where"])
                    })
                    .ok_or_else(|| {
                        EngineError::new(
                            "every escape payment card must remain in the caster's graveyard",
                        )
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        if !keyword_programs::escape_selection_satisfies(
            exile_cost,
            selected_cards.iter().map(|card| &*card.definition),
        ) {
            return Err(EngineError::new(
                "the selected escape cards do not pay the escape exile cost",
            ));
        }
        Ok(())
    }

    pub(in crate::engine) fn validate_impending_cast(
        &self,
        action: &LegalAction,
        card: &CardDefinition,
    ) -> Result<(), EngineError> {
        if action
            .decisions
            .get("useImpending")
            .and_then(Value::as_bool)
            != Some(true)
        {
            return Ok(());
        }
        if impending_ability(card).is_none() {
            return Err(EngineError::new(
                "impending was declared for a card without impending",
            ));
        }
        if action
            .decisions
            .get("castSourceZone")
            .and_then(Value::as_str)
            != Some("hand")
        {
            return Err(EngineError::new(
                "impending can be chosen only while casting its card from hand",
            ));
        }
        Ok(())
    }

    pub(in crate::engine) fn splice_cost_target_ids(&self, action: &LegalAction) -> Vec<String> {
        let Ok(player_index) = self.player_index(&action.player_id) else {
            return Vec::new();
        };
        action
            .decisions
            .get("splicedCards")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|instance_id| {
                let card = self.state.players[player_index]
                    .hand
                    .iter()
                    .find(|card| card.instance_id == instance_id)?;
                let cost = &splice_ability(&card.definition)?["cost"];
                matches!(
                    value_kind(cost),
                    Some("sacrificePermanent" | "discardCard" | "tap")
                )
                .then(|| format!("spliceCost:{instance_id}"))
            })
            .collect()
    }

    pub(in crate::engine) fn apply_splice_costs(
        &mut self,
        action: &LegalAction,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let player_index = self.player_index(&action.player_id)?;
        let selected_ids = action
            .decisions
            .get("splicedCards")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect::<Vec<_>>();
        let costs = selected_ids
            .iter()
            .map(|instance_id| {
                let card = self.state.players[player_index]
                    .hand
                    .iter()
                    .find(|card| card.instance_id == *instance_id)
                    .ok_or_else(|| EngineError::new("a spliced card is no longer in hand"))?;
                let ability = splice_ability(&card.definition)
                    .ok_or_else(|| EngineError::new("the selected card no longer has splice"))?;
                Ok((instance_id.clone(), ability["cost"].clone()))
            })
            .collect::<Result<Vec<_>, EngineError>>()?;
        for (instance_id, cost) in costs {
            self.apply_keyword_cost(
                action,
                &cost,
                &format!("spliceCost:{instance_id}"),
                provider,
            )?;
        }
        Ok(())
    }

    pub(in crate::engine) fn apply_escape_costs(
        &mut self,
        action: &LegalAction,
        escaping_card: &CardDefinition,
    ) -> Result<(), EngineError> {
        if action.decisions.get("useEscape").and_then(Value::as_bool) != Some(true) {
            return Ok(());
        }
        let ability = escape_ability(escaping_card)
            .ok_or_else(|| EngineError::new("escape cost is missing"))?;
        let decision_id = ability["costs"][1]["decisionId"]
            .as_str()
            .ok_or_else(|| EngineError::new("escape exile decision id is missing"))?;
        let selected_ids = action.decisions[decision_id]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect::<Vec<_>>();
        let player_index = self.player_index(&action.player_id)?;
        let mut exiled_ids = Vec::with_capacity(selected_ids.len());
        for instance_id in selected_ids {
            let card_index = self.state.players[player_index]
                .graveyard
                .iter()
                .position(|card| card.instance_id == instance_id)
                .ok_or_else(|| EngineError::new("escape payment card left the graveyard"))?;
            let exiled = self.take_zone_card_for_movement(player_index, "graveyard", card_index)?;
            exiled_ids.push(exiled.instance_id.clone());
            self.put_owned_card_into_exile(player_index, exiled)?;
        }
        self.record_event(
            "cardsExiledForEscape",
            Some(action.player_id.clone()),
            action.card_instance_id.clone(),
            json!({ "cardIds": exiled_ids }),
        );
        self.enqueue_cards_left_graveyard_triggers(&action.player_id, &exiled_ids);
        Ok(())
    }

    pub(in crate::engine) fn apply_payment(
        &mut self,
        player_index: usize,
        action: &LegalAction,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<Vec<CardInstance>, EngineError> {
        if mana_postcost_ordered::is_ordered_payment(&action.decisions) {
            return self.apply_ordered_mana_payment(player_index, action, provider);
        }

        let mut pool_indices = action
            .decisions
            .get("manaPoolPayment")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|value| {
                value
                    .as_u64()
                    .and_then(|index| usize::try_from(index).ok())
                    .ok_or_else(|| EngineError::new("mana-pool payment has an invalid index"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        pool_indices.sort_unstable();
        if pool_indices
            .windows(2)
            .any(|indices| indices[0] == indices[1])
            || pool_indices
                .last()
                .is_some_and(|index| *index >= self.state.players[player_index].mana_pool.len())
        {
            return Err(EngineError::new(
                "mana-pool payment does not reference distinct available mana",
            ));
        }
        self.publish_pool_mana_provenance(player_index, action, &pool_indices);
        for pool_index in pool_indices.into_iter().rev() {
            self.state.players[player_index]
                .mana_pool
                .remove(pool_index);
        }
        let mut tapped_sources = Vec::new();
        let assist_player_id = action
            .decisions
            .get("assistPlayerId")
            .and_then(Value::as_str);
        // Convoke and improvise tap permanents as a cost of the spell, not as
        // a {T} cost of the permanent's own ability, so summoning sickness
        // does not apply (CR 302.6, 702.51a, 702.126a).
        let spell_tap_sources = ["convokeSources", "improviseSources"]
            .into_iter()
            .filter_map(|key| action.decisions.get(key).and_then(Value::as_array))
            .flatten()
            .filter_map(Value::as_str)
            .collect::<BTreeSet<_>>();
        for source_id in &action.payment_sources {
            let Some((source_player, source_index)) = self.permanent_position(source_id) else {
                return Err(EngineError::new(format!(
                    "mana source is not on the battlefield: {source_id}"
                )));
            };
            let source = &self.state.players[source_player].battlefield[source_index];
            if source.controller != action.player_id
                && assist_player_id != Some(source.controller.as_str())
            {
                return Err(EngineError::new(format!(
                    "mana source is not controlled by the caster or assisting player: {source_id}"
                )));
            }
            let cannot_tap = if spell_tap_sources.contains(source_id.as_str()) {
                source.tapped
            } else {
                self.permanent_cannot_pay_tap_symbol(source)
            };
            if cannot_tap {
                return Err(EngineError::new(format!(
                    "mana source cannot pay its tap symbol: {source_id}"
                )));
            }
            if let Some(source) = self.tap_permanent(source_id)? {
                tapped_sources.push(source);
            }
        }
        let activations = action
            .decisions
            .get("manaPayment")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for activation in activations {
            let life_paid = integer_value(&activation["lifePaid"]).unwrap_or(0);
            if value_kind(&activation) == Some("manaPaymentMetadata") {
                continue;
            }
            if value_kind(&activation) == Some("phyrexianManaPayment") {
                if self.state.players[player_index].life < life_paid {
                    return Err(EngineError::new(format!(
                        "{} cannot pay {life_paid} life for Phyrexian mana",
                        self.state.players[player_index].id
                    )));
                }
                self.pay_life(
                    player_index,
                    life_paid,
                    action.card_instance_id.as_deref(),
                    "phyrexianMana",
                );
                self.record_event(
                    "lifePaid",
                    Some(self.state.players[player_index].id.clone()),
                    action.card_instance_id.clone(),
                    json!({ "amount": life_paid, "reason": "phyrexianMana" }),
                );
                continue;
            }
            if self.state.players[player_index].life < life_paid {
                return Err(EngineError::new(format!(
                    "{} cannot pay {life_paid} life for a mana ability",
                    self.state.players[player_index].id
                )));
            }
            let source_id = activation["sourceId"].as_str().map(ToOwned::to_owned);
            self.pay_life(player_index, life_paid, source_id.as_deref(), "manaAbility");
            let source = source_id
                .as_ref()
                .and_then(|source_id| self.permanent_position(source_id))
                .map(|(source_player, source_index)| {
                    self.state.players[source_player].battlefield[source_index].clone()
                });
            let mana_player_id = source
                .as_ref()
                .map(|source| source.controller.clone())
                .unwrap_or_else(|| self.state.players[player_index].id.clone());
            self.record_event(
                "manaAbilityActivated",
                Some(mana_player_id),
                source_id.clone(),
                activation.clone(),
            );
            if activation["sacrificesSource"].as_bool() == Some(true)
                && let Some(source_id) = &source_id
                && self.permanent_position(source_id).is_some()
            {
                self.move_permanent_to_graveyard_with(
                    source_id,
                    "sacrificed",
                    replacement_pipeline::reborrow_chooser(&mut provider),
                )?;
            }
            if let Some(source) = source {
                let mana = activation["mana"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>();
                self.publish_produced_mana_provenance(action, &source, mana.len());
                let rule = activation["ruleIndex"]
                    .as_u64()
                    .and_then(|index| usize::try_from(index).ok())
                    .and_then(|index| source.definition.printed_rules().get(index))
                    .or_else(|| activation["grantedManaProgram"].get("program"));
                self.publish_produced_spent_trigger(action, &source, rule);
                let tapped = rule.is_none_or(rule_taps_its_source);
                self.enqueue_mana_ability_activated_triggers(&source, &mana, tapped);
            }
        }
        Ok(tapped_sources)
    }

    /// The cast origin a cast action declares (CR 601.2a): its declared
    /// source zone and the owner of the card still in that zone.
    pub(in crate::engine) fn action_cast_origin<'a>(
        &'a self,
        action: &'a LegalAction,
    ) -> Option<SpellCastOrigin<'a>> {
        let card = action
            .card_instance_id
            .as_deref()
            .and_then(|id| self.card_outside_battlefield(id))?;
        Some(SpellCastOrigin {
            zone: action
                .decisions
                .get("castSourceZone")
                .and_then(Value::as_str)
                .unwrap_or("hand"),
            owner: &card.owner,
        })
    }

    pub(in crate::engine) fn validate_convoke_payment(
        &self,
        action: &LegalAction,
        card: &CardDefinition,
    ) -> Result<(), EngineError> {
        let requested_count = action
            .decisions
            .get("convokeCount")
            .and_then(Value::as_u64)
            .and_then(|count| usize::try_from(count).ok())
            .unwrap_or(0);
        let sources = action
            .decisions
            .get("convokeSources")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>();
        if requested_count == 0 && sources.is_empty() {
            return Ok(());
        }
        if !self.card_has_convoke(card, &action.player_id, self.action_cast_origin(action)) {
            return Err(EngineError::new("the spell does not have convoke"));
        }
        if sources.len() != requested_count
            || sources.iter().collect::<BTreeSet<_>>().len() != sources.len()
        {
            return Err(EngineError::new(
                "convoke must use the declared number of distinct creatures",
            ));
        }
        for source_id in sources {
            let Some((player_index, card_index)) = self.permanent_position(source_id) else {
                return Err(EngineError::new(
                    "a convoke creature is no longer on the battlefield",
                ));
            };
            let permanent = &self.state.players[player_index].battlefield[card_index];
            if permanent.controller != action.player_id
                || permanent.tapped
                || !self.permanent_is_creature(permanent)
                || !action
                    .payment_sources
                    .iter()
                    .any(|source| source == source_id)
            {
                return Err(EngineError::new(
                    "a selected creature can no longer pay the convoke cost",
                ));
            }
        }
        Ok(())
    }

    pub(in crate::engine) fn validate_improvise_payment(
        &self,
        action: &LegalAction,
        card: &CardDefinition,
    ) -> Result<(), EngineError> {
        let requested_count = action
            .decisions
            .get("improviseCount")
            .and_then(Value::as_u64)
            .and_then(|count| usize::try_from(count).ok())
            .unwrap_or(0);
        let sources = action
            .decisions
            .get("improviseSources")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>();
        if requested_count == 0 && sources.is_empty() {
            return Ok(());
        }
        if !self.card_has_improvise(card, &action.player_id, self.action_cast_origin(action)) {
            return Err(EngineError::new("the spell does not have improvise"));
        }
        if sources.len() != requested_count
            || sources.iter().collect::<BTreeSet<_>>().len() != sources.len()
        {
            return Err(EngineError::new(
                "improvise must use the declared number of distinct artifacts",
            ));
        }
        let generic_cost = self
            .checked_casting_mana_costs(
                card,
                &action.player_id,
                &action.decisions,
                action
                    .card_instance_id
                    .as_deref()
                    .and_then(|id| self.card_outside_battlefield(id)),
            )?
            .iter()
            .map(|cost| mana_cost_generic_amount(cost).max(0) as usize)
            .sum::<usize>();
        if requested_count > generic_cost {
            return Err(EngineError::new(
                "improvise cannot pay more than the spell's generic mana cost",
            ));
        }
        for source_id in sources {
            let Some((player_index, card_index)) = self.permanent_position(source_id) else {
                return Err(EngineError::new(
                    "an improvise artifact is no longer on the battlefield",
                ));
            };
            let permanent = &self.state.players[player_index].battlefield[card_index];
            if permanent.controller != action.player_id
                || permanent.tapped
                || !has_card_type(&permanent.definition, "Artifact")
                || !action
                    .payment_sources
                    .iter()
                    .any(|source| source == source_id)
            {
                return Err(EngineError::new(
                    "a selected artifact can no longer pay the improvise cost",
                ));
            }
        }
        Ok(())
    }

    pub(in crate::engine) fn validate_teamwork_payment(
        &self,
        action: &LegalAction,
        card: &CardDefinition,
    ) -> Result<(), EngineError> {
        let mut all_sources = BTreeSet::new();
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
            let sources = action
                .decisions
                .get(&teamwork_decision_id(rule_index))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>();
            if sources.is_empty() {
                continue;
            }
            let mut total_power = 0;
            for source_id in sources {
                if !all_sources.insert(source_id) {
                    return Err(EngineError::new(
                        "a creature cannot pay more than one teamwork cost",
                    ));
                }
                let Some((player_index, card_index)) = self.permanent_position(source_id) else {
                    return Err(EngineError::new(
                        "a teamwork creature is no longer on the battlefield",
                    ));
                };
                let permanent = &self.state.players[player_index].battlefield[card_index];
                if permanent.controller != action.player_id
                    || permanent.tapped
                    || !self.permanent_is_creature(permanent)
                    || action
                        .payment_sources
                        .iter()
                        .any(|payment_source| payment_source == source_id)
                {
                    return Err(EngineError::new(
                        "a selected creature can no longer pay the teamwork cost",
                    ));
                }
                total_power += self.current_power(permanent);
            }
            let minimum_power = integer_value(&ability["minimumPower"]).unwrap_or(0).max(0);
            if total_power < minimum_power {
                return Err(EngineError::new(format!(
                    "teamwork requires total power {minimum_power} or greater"
                )));
            }
        }
        Ok(())
    }

    pub(in crate::engine) fn apply_teamwork_costs(
        &mut self,
        action: &LegalAction,
        card: &CardDefinition,
    ) -> Result<Vec<CardInstance>, EngineError> {
        let source_ids = card
            .printed_rules()
            .iter()
            .enumerate()
            .filter(|(_, rule)| {
                value_kind(rule) == Some("keywordAbility")
                    && teamwork_ability_supported(&rule["ability"])
            })
            .flat_map(|(rule_index, _)| {
                action
                    .decisions
                    .get(&teamwork_decision_id(rule_index))
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
            })
            .collect::<Vec<_>>();
        let mut tapped_sources = Vec::new();
        for source_id in source_ids {
            if let Some(mut source) = self.tap_permanent(&source_id)? {
                source.flags.insert("paidTeamworkCost".to_string(), true);
                tapped_sources.push(source);
            }
        }
        Ok(tapped_sources)
    }

    pub(in crate::engine) fn tap_permanent(
        &mut self,
        instance_id: &str,
    ) -> Result<Option<CardInstance>, EngineError> {
        let Some((player_index, card_index)) = self.permanent_position(instance_id) else {
            return Err(EngineError::new(format!(
                "permanent is not on the battlefield: {instance_id}"
            )));
        };
        if self.state.players[player_index].battlefield[card_index].tapped {
            return Ok(None);
        }
        self.state.players[player_index].battlefield[card_index].tapped = true;
        let source = self.state.players[player_index].battlefield[card_index].clone();
        self.record_event(
            "permanentTapped",
            Some(source.controller.clone()),
            Some(source.instance_id.clone()),
            json!({}),
        );
        Ok(Some(source))
    }
}
