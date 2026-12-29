//! Applying activated abilities and special actions of permanents.

use super::super::super::*;

impl GameEngine {
    /// Unlocks a door of a Room.
    pub(super) fn apply_room_door_unlock(
        &mut self,
        action: &LegalAction,
        provider: &mut dyn DecisionProvider,
        player_index: usize,
        door_index: usize,
    ) -> Result<(), EngineError> {
        let instance_id = action
            .card_instance_id
            .as_deref()
            .ok_or_else(|| EngineError::new("room unlock has no source"))?;
        let Some((source_player, source_index)) = self.permanent_position(instance_id) else {
            return Err(EngineError::new("room is no longer on the battlefield"));
        };
        let source = &self.state.players[source_player].battlefield[source_index];
        if source.controller != action.player_id
            || !is_room_definition(&source.definition)
            || source
                .flags
                .get(&format!("roomDoor{door_index}Unlocked"))
                .copied()
                .unwrap_or(false)
        {
            return Err(EngineError::new(
                "the selected room door cannot be unlocked",
            ));
        }
        let tapped_sources = self.apply_payment(player_index, action, Some(&mut *provider))?;
        let Some((source_player, source_index)) = self.permanent_position(instance_id) else {
            return Err(EngineError::new(
                "room left the battlefield while paying to unlock it",
            ));
        };
        self.state.players[source_player].battlefield[source_index]
            .flags
            .insert(format!("roomDoor{door_index}Unlocked"), true);
        let source = self.state.players[source_player].battlefield[source_index].clone();
        for tapped_source in tapped_sources {
            self.enqueue_permanent_tapped_triggers(&tapped_source);
        }
        self.record_event(
            "doorUnlocked",
            Some(action.player_id.clone()),
            Some(instance_id.to_string()),
            json!({ "doorIndex": door_index }),
        );
        self.enqueue_door_unlocked_triggers(&source, door_index);
        self.check_state_based_actions_with_provider(Some(provider))?;
        Ok(())
    }

    /// Activates an ability granted by a Splinter Twin aura.
    pub(super) fn apply_splinter_twin_activation(
        &mut self,
        action: &LegalAction,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let instance_id = action
            .card_instance_id
            .as_deref()
            .ok_or_else(|| EngineError::new("Splinter Twin action has no source"))?;
        let Some((controller_index, card_index)) = self.permanent_position(instance_id) else {
            return Err(EngineError::new(
                "Splinter Twin source is not on the battlefield",
            ));
        };
        let source = self.state.players[controller_index].battlefield[card_index].clone();
        if source.controller != action.player_id || source.tapped || source.summoning_sick {
            return Err(EngineError::new("illegal Splinter Twin activation"));
        }
        let Some(tapped_source) = self.tap_permanent(instance_id)? else {
            return Err(EngineError::new("Splinter Twin source could not be tapped"));
        };
        self.stack_sequence += 1;
        let stack_id = format!("stack:{}", self.stack_sequence);
        self.state.stack.push(StackObject {
            id: stack_id.clone(),
            controller: action.player_id.clone(),
            card: source.clone(),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: Some("activatedAbility".to_string()),
            ability_rule: Some(json!({
                "kind": "activatedAbility",
                "source": { "kind": "self" },
                "costs": [{ "kind": "tap", "object": { "kind": "self" } }],
                "effects": [{
                    "kind": "createTokens",
                    "quantity": { "kind": "integer", "value": 1 },
                    "token": {
                        "kind": "copyOf",
                        "object": { "kind": "abilitySource" },
                        "except": [{ "kind": "grantKeyword", "keyword": "haste" }],
                    },
                    "exileAtNextEndStep": true,
                }],
            })),
            decisions: action.decisions.clone(),
            targets: BTreeMap::new(),
        });
        self.enqueue_permanent_tapped_triggers(&tapped_source);
        self.drain_linked_exile_returns(provider)?;
        self.record_event(
            "activatedAbilityPutOnStack",
            Some(action.player_id.clone()),
            Some(source.instance_id.clone()),
            json!({
                "cardName": source.definition.name,
                "objectKind": "activatedAbility",
                "stackId": stack_id,
            }),
        );
        self.enqueue_nonmana_ability_activated_triggers(&action.player_id, &stack_id);
        Ok(())
    }

    /// Turns a face-down permanent face up.
    pub(super) fn apply_turn_face_up(
        &mut self,
        action: &LegalAction,
        provider: &mut dyn DecisionProvider,
        player_index: usize,
    ) -> Result<(), EngineError> {
        let instance_id = action
            .card_instance_id
            .as_deref()
            .ok_or_else(|| EngineError::new("turn-face-up action has no source"))?;
        let Some((controller_index, card_index)) = self.permanent_position(instance_id) else {
            return Err(EngineError::new(
                "face-down creature is not on the battlefield",
            ));
        };
        if self.state.players[controller_index].battlefield[card_index].controller
            != action.player_id
            || self.state.players[controller_index].battlefield[card_index]
                .flags
                .get("faceDown")
                != Some(&true)
            || self
                .face_up_prohibited(&self.state.players[controller_index].battlefield[card_index])
        {
            return Err(EngineError::new("illegal turn-face-up action"));
        }
        // CR 702.37e: a nonmana morph cost is paid instead of mana.
        let face_up_cost = self.state.players[controller_index].battlefield[card_index]
            .printed_definition
            .as_deref()
            .and_then(Self::face_up_cost_program);
        let tapped_sources = match face_up_cost {
            Some(cost) => {
                let permanent =
                    self.state.players[controller_index].battlefield[card_index].clone();
                self.pay_face_up_cost_program(&permanent, &cost, provider)?;
                Vec::new()
            }
            None => self.apply_payment(player_index, action, Some(&mut *provider))?,
        };
        // Paying the cost may have moved other permanents.
        let Some((controller_index, card_index)) = self.permanent_position(instance_id) else {
            return Err(EngineError::new(
                "face-down creature left the battlefield while its cost was paid",
            ));
        };
        let turned_face_up = {
            let permanent = &mut self.state.players[controller_index].battlefield[card_index];
            let printed = permanent
                .printed_definition
                .clone()
                .ok_or_else(|| EngineError::new("face-down creature has no front face"))?;
            let megamorph = morph_ability(&printed).is_some_and(|ability| {
                ability["putCounterWhenTurnedFaceUp"].as_bool() == Some(true)
            });
            permanent.definition = printed;
            permanent.flags.remove("faceDown");
            if megamorph {
                *permanent.counters.entry("+1/+1".to_string()).or_default() += 1;
            }
            permanent.clone()
        };
        for source in tapped_sources {
            self.enqueue_permanent_tapped_triggers(&source);
        }
        self.record_event(
            "permanentTurnedFaceUp",
            Some(action.player_id.clone()),
            Some(instance_id.to_string()),
            json!({}),
        );
        self.enqueue_turned_face_up_triggers(&turned_face_up);
        self.check_state_based_actions_with_provider(Some(provider))?;
        Ok(())
    }

    /// Activates an equip ability.
    pub(super) fn apply_equip(
        &mut self,
        action: &LegalAction,
        provider: &mut dyn DecisionProvider,
        player_index: usize,
    ) -> Result<(), EngineError> {
        let instance_id = action
            .card_instance_id
            .as_deref()
            .ok_or_else(|| EngineError::new("equip has no source"))?;
        let rule_index = action
            .decisions
            .get("abilityRuleIndex")
            .and_then(Value::as_u64)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| EngineError::new("equip has no rule index"))?;
        let Some((controller_index, card_index)) = self.permanent_position(instance_id) else {
            return Err(EngineError::new("equipment is not on the battlefield"));
        };
        if self.state.players[controller_index].battlefield[card_index].controller
            != action.player_id
        {
            return Err(EngineError::new("player does not control equipment"));
        }
        let source = self.state.players[controller_index].battlefield[card_index].clone();
        // A granted equip ability (CR 613.1f) is named by its rule, which
        // must still be one the source is granted when it is activated.
        let granted_rule = action.decisions.get("grantedEquipRule").cloned();
        let rule = match &granted_rule {
            Some(granted) => self
                .effective_rules(&source)
                .granted()
                .iter()
                .find(|rule| *rule == granted)
                .cloned(),
            None => source.definition.printed_rules().get(rule_index).cloned(),
        };
        let ability = rule
            .filter(|rule| {
                value_kind(rule) == Some("keywordAbility")
                    && equip_ability_supported(&rule["ability"])
            })
            .map(|rule| rule["ability"].clone())
            .ok_or_else(|| EngineError::new("equip rule is not executable"))?;
        let tapped_sources = self.apply_payment(player_index, action, Some(&mut *provider))?;
        if let Some(sacrifice_id) = action
            .decisions
            .get("equipSacrifice")
            .and_then(Value::as_str)
        {
            let cost = &ability["costs"][0];
            let Some((sacrifice_player, sacrifice_index)) = self.permanent_position(sacrifice_id)
            else {
                return Err(EngineError::new(
                    "equip sacrifice is no longer on the battlefield",
                ));
            };
            let sacrifice = &self.state.players[sacrifice_player].battlefield[sacrifice_index];
            if sacrifice.controller != action.player_id
                || !self.permanent_state_matches(sacrifice, &cost["where"])
            {
                return Err(EngineError::new("illegal equip sacrifice"));
            }
            self.move_permanent_to_graveyard_with(
                sacrifice_id,
                "sacrificed",
                Some(&mut *provider),
            )?;
        }
        // The keyword-cost payments after the mana cost: life, and chosen
        // permanents or cards declared with the activation (CR 601.2h). A
        // lone sacrifice was paid by its dedicated decision above.
        let equip_costs = ability["costs"].as_array().cloned().unwrap_or_default();
        let legacy_sacrifice =
            equip_costs.len() == 1 && value_kind(&equip_costs[0]) == Some("sacrificePermanent");
        let keyword_parts = if legacy_sacrifice {
            Vec::new()
        } else {
            equip_costs
                .iter()
                .filter(|cost| value_kind(cost) != Some("payMana"))
                .cloned()
                .collect::<Vec<_>>()
        };
        if !keyword_parts.is_empty() {
            let keyword_cost = json!({ "kind": "compositeCost", "costs": keyword_parts });
            self.apply_keyword_cost(action, &keyword_cost, "equipCost", provider)?;
        }
        self.stack_sequence += 1;
        let stack_id = format!("stack:{}", self.stack_sequence);
        let equip_rule = json!({
            "kind": "activatedAbility",
            "source": { "kind": "self" },
            "costs": [{ "kind": "payMana", "manaCost": "{0}" }],
            "effects": [{
                "kind": "attachPermanent",
                "attachment": { "kind": "abilitySource" },
                "to": { "kind": "chosenTarget", "id": "equipTarget" },
            }],
        });
        self.state.stack.push(StackObject {
            id: stack_id.clone(),
            controller: action.player_id.clone(),
            card: source.clone(),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: Some("activatedAbility".to_string()),
            ability_rule: Some(equip_rule),
            decisions: action.decisions.clone(),
            // The chosen cost objects were paid and are not targets.
            targets: action
                .targets
                .iter()
                .filter(|(id, _)| id.as_str() == "equipTarget")
                .map(|(id, target)| (id.clone(), target.clone()))
                .collect(),
        });
        for source in tapped_sources {
            self.enqueue_permanent_tapped_triggers(&source);
        }
        self.record_event(
            "equipAbilityPutOnStack",
            Some(action.player_id.clone()),
            Some(source.instance_id.clone()),
            json!({
                "cardName": source.definition.name,
                "objectKind": "activatedAbility",
                "stackId": stack_id,
            }),
        );
        self.check_state_based_actions_with_provider(Some(provider))?;
        Ok(())
    }

    /// The counters of one kind on a permanent now; none once it has left.
    fn counters_on_permanent(&self, instance_id: &str, counter: &str) -> i32 {
        self.permanent_position(instance_id)
            .and_then(|(player, index)| {
                let permanent = &self.state.players[player].battlefield[index];
                permanent.counters.get(counter).copied()
            })
            .unwrap_or(0)
    }

    /// Activates an activated ability of a permanent on the battlefield.
    pub(super) fn apply_permanent_activated_ability(
        &mut self,
        action: &LegalAction,
        provider: &mut dyn DecisionProvider,
        player_index: usize,
    ) -> Result<(), EngineError> {
        let instance_id = action
            .card_instance_id
            .as_deref()
            .ok_or_else(|| EngineError::new("activated ability has no source"))?;
        let rule_index = action
            .decisions
            .get("abilityRuleIndex")
            .and_then(Value::as_u64)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or_else(|| EngineError::new("activated ability has no rule index"))?;
        let Some((controller_index, card_index)) = self.permanent_position(instance_id) else {
            return Err(EngineError::new(
                "activated ability source is not on the battlefield",
            ));
        };
        if self.state.players[controller_index].battlefield[card_index].controller
            != action.player_id
            && !activated_rule_execution::any_player_may_activate(
                &self.state.players[controller_index].battlefield[card_index],
                action,
                rule_index,
            )
        {
            return Err(EngineError::new(
                "player does not control activated ability source",
            ));
        }
        let source = self.state.players[controller_index].battlefield[card_index].clone();
        let rule = if let Some(granted_rule) = action.decisions.get("grantedAbilityRule") {
            if !activated_rule_supported(granted_rule)
                || !self
                    .granted_activated_abilities(&source)
                    .iter()
                    .any(|current| current == granted_rule)
            {
                return Err(EngineError::new(
                    "granted activated ability is no longer available",
                ));
            }
            granted_rule.clone()
        } else {
            source
                .definition
                .printed_rules()
                .get(rule_index)
                .filter(|rule| activated_rule_supported(rule))
                .cloned()
                .ok_or_else(|| EngineError::new("activated ability rule is not executable"))?
        };
        if !activated_rule_usable_from_zone(&rule, "battlefield") {
            return Err(EngineError::new(
                "activated ability cannot be activated from the battlefield",
            ));
        }
        let cost_trigger_start = self.state.stack.len();
        let prepared_cost_payment = self.prepare_activated_cost_payment(action, &rule)?;
        self.validate_total_power_tap_costs(action, &rule, instance_id)?;
        let mut tapped_sources = self.apply_payment(player_index, action, Some(&mut *provider))?;
        // The payment may have moved permanents, the source included: from
        // here on it is found again by its id, never by an earlier position.
        // A source that is gone has no uses left to count.
        let activation_limit = &rule["activationLimit"];
        let paid_source = self.permanent_position(instance_id);
        if let Some((controller_index, card_index)) = paid_source
            && let Some(prefix) =
                activation_limit_use_prefix(activation_limit, self.state.turn_number, rule_index)
        {
            let use_count = activation_limit_use_count(
                &self.state.players[controller_index].battlefield[card_index],
                activation_limit,
                self.state.turn_number,
                rule_index,
            );
            self.state.players[controller_index].battlefield[card_index]
                .flags
                .insert(format!("{prefix}{}", use_count + 1), true);
        } else if let Some((controller_index, card_index)) = paid_source
            && let Some(flag) =
                activation_limit_flag(activation_limit, self.state.turn_number, rule_index)
        {
            // CR 606.3: a use beyond the first records the next extra use.
            let permanent = &self.state.players[controller_index].battlefield[card_index];
            let flag = if permanent.flags.get(&flag) == Some(&true) {
                self.next_additional_activation_flag(permanent, &rule, &flag)
                    .unwrap_or(flag)
            } else {
                flag
            };
            self.state.players[controller_index].battlefield[card_index]
                .flags
                .insert(flag, true);
        }
        if action
            .decisions
            .get("tapSource")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            if let Some(source) = self.tap_permanent(instance_id)? {
                tapped_sources.push(source);
            }
        }
        // CR 107.6: pay `{Q}` by untapping the source. A stun counter
        // replaces the untap (CR 122.1d), so then the cost is not paid.
        if rule["costs"].as_array().into_iter().flatten().any(|cost| {
            value_kind(cost) == Some("untap")
                && matches!(value_kind(&cost["object"]), Some("self" | "abilitySource"))
        }) {
            let payable = self
                .permanent_position(instance_id)
                .map(|(player, index)| {
                    let permanent = &self.state.players[player].battlefield[index];
                    !self.permanent_cannot_pay_untap_symbol(permanent)
                })
                .unwrap_or(false);
            if !payable
                || self.attempt_untap_permanent(instance_id)
                    != untap_attempt::UntapAttemptOutcome::Untapped
            {
                return Err(EngineError::new(
                    "activated ability untap cost cannot be paid",
                ));
            }
        }
        let loyalty_change = action
            .decisions
            .get("loyaltyChange")
            .and_then(Value::as_i64)
            .and_then(|value| i32::try_from(value).ok())
            .unwrap_or(0);
        if loyalty_change > 0 {
            self.pay_counter_placement_cost(
                instance_id,
                "loyalty",
                loyalty_change,
                &action.player_id,
                provider,
            )?;
        } else if loyalty_change < 0 {
            let current = self.counters_on_permanent(instance_id, "loyalty");
            if current.saturating_add(loyalty_change) < 0 {
                return Err(EngineError::new(
                    "player cannot pay activated ability loyalty cost",
                ));
            }
            self.remove_counters_from_permanent(
                instance_id,
                "loyalty",
                loyalty_change.saturating_neg(),
                "cost",
            );
        }
        self.pay_activated_counter_costs(action, &rule, provider)?;

        for cost in rule["costs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|cost| value_kind(cost) == Some("removeCounters"))
        {
            let counter = Self::remove_counter_cost_name(cost, &action.decisions)
                .ok_or_else(|| EngineError::new("activated ability counter cost has no choice"))?;
            let count = cost_payment::activated_cost_count(&cost["count"], &action.decisions)
                .ok_or_else(|| EngineError::new("activated ability counter cost has no count"))?;
            let available = self.counters_on_permanent(instance_id, &counter);
            if available < count {
                return Err(EngineError::new(
                    "activated ability counter cost cannot be paid",
                ));
            }
            if let Some((controller_index, card_index)) = self.permanent_position(instance_id) {
                self.state.players[controller_index].battlefield[card_index]
                    .counters
                    .insert(counter, available - count);
            }
        }
        if rule["costs"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|cost| value_kind(cost) == Some("removeCountersFromControlledPermanents"))
        {
            let payments = action.decisions["activatedCounterRemoval"]
                .as_array()
                .ok_or_else(|| EngineError::new("activated counter-removal cost is missing"))?
                .clone();
            let distribution_cost = rule["costs"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|cost| value_kind(cost) == Some("removeCountersFromControlledPermanents"))
                .cloned()
                .unwrap_or(Value::Null);
            let required = integer_value(&distribution_cost["count"]).unwrap_or(0);
            let total = payments
                .iter()
                .filter_map(|payment| integer_value(&payment["count"]))
                .sum::<i32>();
            if total != required {
                return Err(EngineError::new(
                    "activated counter-removal count is invalid",
                ));
            }
            for payment in &payments {
                let instance_id = payment["cardInstanceId"]
                    .as_str()
                    .ok_or_else(|| EngineError::new("counter-removal permanent is missing"))?;
                let counter = payment["counter"].as_str().unwrap_or_default();
                let count = integer_value(&payment["count"]).unwrap_or(0);
                let Some((payment_player, payment_index)) = self.permanent_position(instance_id)
                else {
                    return Err(EngineError::new("counter-removal permanent left play"));
                };
                let candidate = &mut self.state.players[payment_player].battlefield[payment_index];
                if candidate.controller != action.player_id
                    || candidate.counters.get(counter).copied().unwrap_or(0) < count
                    || distribution_cost["counter"]
                        .as_str()
                        .is_some_and(|named| named != counter)
                    || (value_kind(&distribution_cost["permanent"]) == Some("self")
                        && action.card_instance_id.as_deref() != Some(instance_id))
                    || (distribution_cost["excludeSource"].as_bool() == Some(true)
                        && action.card_instance_id.as_deref() == Some(instance_id))
                {
                    return Err(EngineError::new(
                        "activated counter-removal cost cannot be paid",
                    ));
                }
                *candidate.counters.entry(counter.to_string()).or_default() -= count;
            }
        }
        if let Some(minimum) = rule["costs"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|cost| value_kind(cost) == Some("exileHistoricManaValue"))
            .and_then(|cost| integer_value(&cost["minimum"]))
        {
            let selected = action.decisions["historicExileCost"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect::<Vec<_>>();
            let total = selected
                .iter()
                .filter_map(|instance_id| {
                    self.state.players[player_index]
                        .graveyard
                        .iter()
                        .find(|card| card.instance_id == *instance_id)
                })
                .filter(|card| {
                    matches_card_filter(&card.definition, &json!({ "kind": "historic" }))
                })
                .map(|card| mana_value(&card.definition))
                .sum::<i32>();
            if total < minimum || selected.is_empty() {
                return Err(EngineError::new(
                    "historic exile activation cost is no longer payable",
                ));
            }
            for instance_id in selected {
                let Some(card_index) = self.state.players[player_index]
                    .graveyard
                    .iter()
                    .position(|card| card.instance_id == instance_id)
                else {
                    return Err(EngineError::new(
                        "historic exile cost card left the graveyard",
                    ));
                };
                let card =
                    self.take_zone_card_for_movement(player_index, "graveyard", card_index)?;
                self.put_owned_card_into_exile(player_index, card)?;
            }
        }
        self.apply_keyword_action_activation_costs(action, &rule, Some(&mut *provider))?;
        self.apply_activated_move_costs(action, &rule)?;
        for cost in rule["costs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|cost| value_kind(cost) == Some("exileGraveyardCard"))
        {
            let target_id = cost["card"]["id"]
                .as_str()
                .ok_or_else(|| EngineError::new("graveyard exile cost has no target"))?;
            let instance_id = action
                .targets
                .get(target_id)
                .and_then(|target| match target {
                    TargetRef::Card { instance_id } => Some(instance_id.clone()),
                    _ => None,
                })
                .ok_or_else(|| EngineError::new("graveyard exile cost target is missing"))?;
            let card_index = self.state.players[player_index]
                .graveyard
                .iter()
                .position(|card| card.instance_id == instance_id)
                .ok_or_else(|| EngineError::new("graveyard exile cost card left the graveyard"))?;
            let card = self.take_zone_card_for_movement(player_index, "graveyard", card_index)?;
            self.put_owned_card_into_exile(player_index, card)?;
            self.enqueue_cards_left_graveyard_triggers(
                &action.player_id,
                std::slice::from_ref(&instance_id),
            );
        }
        for cost in rule["costs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|cost| value_kind(cost) == Some("exileTopMatchingGraveyardCard"))
        {
            let card_index = self.state.players[player_index]
                .graveyard
                .iter()
                .rposition(|card| matches_card_filter(&card.definition, &cost["where"]))
                .ok_or_else(|| {
                    EngineError::new("top matching graveyard-card cost is no longer payable")
                })?;
            let card = self.take_zone_card_for_movement(player_index, "graveyard", card_index)?;
            let instance_id = card.instance_id.clone();
            self.put_owned_card_into_exile(player_index, card)?;
            self.enqueue_cards_left_graveyard_triggers(
                &action.player_id,
                std::slice::from_ref(&instance_id),
            );
        }
        self.stack_sequence += 1;
        let stack_id = format!("stack:{}", self.stack_sequence);
        let mut stack_decisions = action.decisions.clone();
        self.record_cost_paid_objects(&rule["costs"], &action.targets, &mut stack_decisions);
        for stored in source
            .definition
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("storedDecisionValue"))
        {
            if let (Some(decision_id), Some(value)) =
                (stored["decisionId"].as_str(), stored.get("value"))
            {
                stack_decisions
                    .entry(decision_id.to_string())
                    .or_insert_with(|| value.clone());
            }
        }
        for cost in rule["costs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|cost| {
                value_kind(cost) == Some("tap")
                    && value_kind(&cost["object"]) == Some("chosenTarget")
            })
        {
            let target_id = cost["object"]["id"]
                .as_str()
                .ok_or_else(|| EngineError::new("tap cost has no target id"))?;
            let instance_id = action
                .targets
                .get(target_id)
                .and_then(|target| match target {
                    TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                    _ => None,
                })
                .ok_or_else(|| EngineError::new("tap cost permanent is missing"))?;
            let Some((target_player, target_index)) = self.permanent_position(&instance_id) else {
                return Err(EngineError::new(
                    "tap cost permanent is no longer on the battlefield",
                ));
            };
            let target = &self.state.players[target_player].battlefield[target_index];
            if target.controller != action.player_id || target.tapped {
                return Err(EngineError::new(
                    "activated ability tap cost cannot be paid",
                ));
            }
            if let Some(binding) = cost["bindPowerAs"].as_str() {
                // CR 702.184a: a station's tapped creature contributes its
                // power as the keyword action reads it.
                stack_decisions.insert(
                    binding.to_string(),
                    Value::from(self.keyword_cost_power(&rule, target)),
                );
            }
            stack_decisions.insert(
                format!("{target_id}InstanceId"),
                Value::String(instance_id.clone()),
            );
            if let Some(tapped_source) = self.tap_permanent(&instance_id)? {
                tapped_sources.push(tapped_source);
            }
        }
        tapped_sources.extend(self.pay_total_power_tap_costs(action, &rule)?);
        for cost in rule["costs"].as_array().into_iter().flatten() {
            let power_binding = cost["bindPowerAs"].as_str();
            let toughness_binding = cost["bindToughnessAs"].as_str();
            if power_binding.is_none()
                && toughness_binding.is_none()
                && cost.get("bindManaValueAs").is_none()
            {
                continue;
            }
            let Some(target_id) = chosen_object_costs::departing_cost_permanent_id(cost) else {
                continue;
            };
            let Some(TargetRef::Permanent { instance_id }) = action.targets.get(target_id) else {
                continue;
            };
            if let Some((target_player, target_index)) = self.permanent_position(instance_id) {
                let permanent = &self.state.players[target_player].battlefield[target_index];
                if let Some(binding) = power_binding {
                    stack_decisions.insert(
                        binding.to_string(),
                        Value::from(self.current_power(permanent)),
                    );
                }
                if let Some(binding) = toughness_binding {
                    stack_decisions.insert(
                        binding.to_string(),
                        Value::from(self.current_toughness(permanent)),
                    );
                }
                stack_decisions.extend(
                    numeric_quantities::cost_mana_value_binding(cost, permanent)
                        .map(|(binding, value)| (binding, Value::from(value))),
                );
            }
        }
        stack_decisions.extend(attacking_entry::cost_attack_references(
            &rule,
            &action.targets,
        ));
        let stack_targets = Self::activated_effect_targets(&rule, &action.targets);
        let stack_targets = self.settle_activation_choosers(
            provider,
            &rule,
            &source,
            &action.player_id,
            &stack_id,
            stack_targets,
        )?;
        let pending_activation = StackObject {
            id: stack_id.clone(),
            controller: action.player_id.clone(),
            card: source.clone(),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: Some("activatedAbility".to_string()),
            ability_rule: Some(rule.clone()),
            decisions: stack_decisions,
            targets: stack_targets.clone(),
        };
        let (committed_cost_payment, pending_activation) =
            self.with_pending_activation_source(pending_activation, |engine| {
                engine.commit_activated_cost_payment(&prepared_cost_payment, Some(&mut *provider))
            })?;
        let pending_counter_cost_triggers = self.state.stack.split_off(cost_trigger_start);
        self.state.stack.push(pending_activation);
        self.record_mode_choice(&rule, &source, &action.player_id, &action.decisions);
        self.record_random_discard_cost_object(&rule);
        self.apply_activated_exile_source_costs(action, &rule)?;
        self.apply_activated_exile_object_costs(action, &rule)?;
        self.apply_activated_discard_costs(action, &rule, Some(&mut *provider))?;
        self.apply_activated_return_costs(action, &rule)?;
        self.apply_activated_chosen_object_costs(action, &rule, Some(&mut *provider))?;
        self.state.stack.extend(pending_counter_cost_triggers);
        self.publish_activated_cost_payment(committed_cost_payment);
        for source in tapped_sources {
            self.enqueue_permanent_tapped_triggers(&source);
        }
        self.drain_linked_exile_returns(provider)?;
        let mut activation_detail = json!({
            "cardName": source.definition.name,
            "objectKind": "activatedAbility",
            "stackId": stack_id,
            "abilityDigest": resolution_records::ability_digest(&rule),
            "loyalty": rule["costs"].as_array().is_some_and(|costs| {
                costs.iter().any(|cost| value_kind(cost) == Some("payLoyalty"))
            }),
        });
        // CR 602.2b: the targets and modes announced with the ability are public.
        resolution_records::add_announced_choices(
            &mut activation_detail,
            &stack_targets,
            &action.decisions,
        );
        // CR 702.122b, 702.171c: the creatures that crewed or saddled it.
        if let Some(record) = self.keyword_cost_tapped_record(action, &rule) {
            activation_detail["keywordCostTapped"] = record;
        }
        self.record_event(
            "activatedAbilityPutOnStack",
            Some(action.player_id.clone()),
            Some(source.instance_id.clone()),
            activation_detail,
        );
        self.enqueue_nonmana_ability_activated_triggers(&action.player_id, &stack_id);
        if rule["costs"].as_array().is_some_and(|costs| {
            costs
                .iter()
                .any(|cost| value_kind(cost) == Some("payWaterbend"))
        }) {
            self.mark_bending_performed(
                &action.player_id,
                "waterbend",
                Some(source.instance_id.clone()),
            );
        }
        self.publish_committed_crime(&stack_id, &stack_targets);
        self.enqueue_targeting_triggers(&stack_id, &stack_targets)?;
        self.check_state_based_actions_with_provider(Some(provider))?;
        Ok(())
    }
}
