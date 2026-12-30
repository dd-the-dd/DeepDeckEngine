//! Applying replacement operations.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn apply_replacement_operations(
        &mut self,
        card: &mut CardInstance,
        operations: &Value,
        decisions: &BTreeMap<String, Value>,
        mut provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<(), EngineError> {
        // A counted entry action records how many objects it affected for
        // the operations after it (`for each creature sacrificed this way`).
        let mut recorded = decisions.clone();
        let decisions = &mut recorded;
        for operation in operations.as_array().into_iter().flatten() {
            match value_kind(operation) {
                Some("discardEntryChoices" | "revealEntryChoices" | "sacrificeEntryChoices") => {
                    let count = self.apply_entry_counted_action(
                        card,
                        operation,
                        decisions,
                        replacement_pipeline::reborrow_chooser(&mut provider),
                    )?;
                    let result = operation["result"].as_str().unwrap_or_default();
                    decisions.insert(result.to_string(), json!(count));
                }
                Some("setEnteringState") => {
                    card.tapped = operation["tapped"].as_bool().unwrap_or(false);
                }
                Some("setEnteringFlag") => {
                    if let Some(flag) = operation["flag"].as_str() {
                        card.flags.insert(flag.to_string(), true);
                    }
                }
                Some("setBasicLandType") => {
                    let decision_id = operation["decisionId"].as_str().unwrap_or("basicLandType");
                    let chosen_type = decisions
                        .get(decision_id)
                        .and_then(Value::as_str)
                        .ok_or_else(|| EngineError::new("basic land type choice is missing"))?;
                    let card_types = card
                        .definition
                        .type_line
                        .split(" - ")
                        .next()
                        .unwrap_or("Land");
                    card.definition.type_line = format!("{card_types} - {chosen_type}");
                }
                Some("setPrepared") => {
                    card.flags.insert(
                        "prepared".to_string(),
                        operation["value"].as_bool().unwrap_or(true),
                    );
                }
                Some("putEnteringCounters") => {
                    let counter = operation["counter"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string();
                    let count = integer_value(&operation["count"])
                        .or_else(|| {
                            (value_kind(&operation["count"]) == Some("decisionResult"))
                                .then(|| {
                                    operation["count"]["decisionId"]
                                        .as_str()
                                        .and_then(|decision_id| decisions.get(decision_id))
                                        .and_then(Value::as_i64)
                                        .and_then(|value| i32::try_from(value).ok())
                                })
                                .flatten()
                        })
                        .or_else(|| {
                            self.numeric_expression_with_source_and_decisions(
                                &stored_choice_binding::bind_made_choices(
                                    &operation["count"],
                                    decisions,
                                ),
                                &card.controller,
                                Some(card),
                                decisions,
                            )
                        })
                        .unwrap_or(0)
                        .max(0);
                    let count = count;
                    if !counter.is_empty() && count > 0 {
                        *card.counters.entry(counter).or_default() += count;
                    }
                }
                Some("storeDecision") => {
                    let decision_id = operation["decisionId"]
                        .as_str()
                        .unwrap_or("chosenCreatureType");
                    let chosen_value = decisions
                        .get(decision_id)
                        .and_then(|value| {
                            value.as_str().or_else(|| {
                                value
                                    .as_array()
                                    .and_then(|values| values.first())
                                    .and_then(Value::as_str)
                            })
                        })
                        .ok_or_else(|| EngineError::new("stored replacement choice is missing"))?
                        .to_string();
                    card.definition.printed_rules_mut().retain(|rule| {
                        value_kind(rule) != Some("storedDecisionValue")
                            || rule["decisionId"].as_str() != Some(decision_id)
                    });
                    card.definition.printed_rules_mut().push(json!({
                        "kind": "storedDecisionValue",
                        "decisionId": decision_id,
                        "value": chosen_value,
                    }));
                    // CR 614.12, 607.2: an as-enters choice is public; log it
                    // so every player sees what the permanent named.
                    let (event_kind, mut detail) = if decision_id == "chosenCardName" {
                        ("cardNameChosen", json!({ "name": chosen_value }))
                    } else {
                        ("entryChoiceMade", json!({}))
                    };
                    detail["decisionId"] = json!(decision_id);
                    detail["value"] = json!(chosen_value);
                    detail["sourceName"] = json!(card.definition.name);
                    self.record_event(
                        event_kind,
                        Some(card.controller.clone()),
                        Some(card.instance_id.clone()),
                        detail,
                    );
                    stored_choice_binding::bind_stored_choice(
                        &mut card.definition,
                        decision_id,
                        &chosen_value,
                    );
                    let gains_chosen_subtype =
                        card.definition.printed_rules().iter().any(|rule| {
                            value_kind(rule) == Some("staticAbility")
                                && rule["modifiers"].as_array().into_iter().flatten().any(
                                    |modifier| value_kind(modifier) == Some("addChosenSubtype"),
                                )
                        });
                    if gains_chosen_subtype
                        && !type_line_contains(&card.definition.type_line, &chosen_value)
                    {
                        if card.definition.type_line.contains(" - ") {
                            card.definition.type_line =
                                format!("{} {chosen_value}", card.definition.type_line);
                        } else {
                            card.definition.type_line =
                                format!("{} - {chosen_value}", card.definition.type_line);
                        }
                    }
                }
                Some("discardChosenCardOrReplaceEntry") => {
                    let decision_id = operation["decisionId"].as_str().unwrap_or("entryDiscard");
                    let selected = decisions
                        .get(decision_id)
                        .and_then(Value::as_array)
                        .and_then(|cards| cards.first())
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned);
                    if let Some(instance_id) = selected {
                        let player_index = self.player_index(&card.controller)?;
                        if let Some(card_index) = self.state.players[player_index]
                            .hand
                            .iter()
                            .position(|candidate| candidate.instance_id == instance_id)
                        {
                            let (discarded, graveyard_destination) = self
                                .take_hand_card_for_discard_with(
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
                                Some(card.controller.clone()),
                                Some(instance_id),
                                json!({ "reason": "entryReplacement" }),
                            );
                            self.enqueue_card_discarded_triggers(&card.controller);
                        } else {
                            card.flags.insert("enterGraveyardInstead".to_string(), true);
                        }
                    } else {
                        card.flags.insert("enterGraveyardInstead".to_string(), true);
                    }
                }
                // CR 614.1c, 614.12: the entering object goes to its
                // owner's graveyard instead; the entry path moves it.
                Some("replaceEntryDestination") => {
                    card.flags.insert("enterGraveyardInstead".to_string(), true);
                }
                Some("putEnteringCountersForChosenType") => {
                    let decision_id = operation["decisionId"]
                        .as_str()
                        .unwrap_or("chosenCreatureType");
                    let chosen_type = decisions
                        .get(decision_id)
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let count = self
                        .state
                        .players
                        .iter()
                        .flat_map(|player| player.battlefield.iter())
                        .filter(|permanent| {
                            permanent.controller == card.controller
                                && self.permanent_is_creature(permanent)
                                && (self.permanent_has_changeling(permanent)
                                    || type_line_contains(
                                        &permanent.definition.type_line,
                                        chosen_type,
                                    ))
                        })
                        .count() as i32;
                    let counter = operation["counter"].as_str().unwrap_or("fellowship");
                    let count = count;
                    if count > 0 {
                        *card.counters.entry(counter.to_string()).or_default() += count;
                    }
                }
                Some("grantEnteringKeywords") => {
                    entering_keywords::grant_entering_keywords(card, operation);
                }
                Some("grantEnteringAbilities") => {
                    entering_keywords::grant_entering_abilities(card, operation);
                }
                Some("applyRiotChoice") => {
                    let decision_id = operation["decisionId"].as_str().unwrap_or("riotChoice");
                    self.apply_riot_entry_choice(card, decisions.get(decision_id))?;
                }
                Some("copyEnteringGraveyardCard") => {
                    let decision_id = operation["decisionId"]
                        .as_str()
                        .unwrap_or("graveyardEntryCopy");
                    let Some(instance_id) = decisions
                        .get(decision_id)
                        .and_then(Value::as_array)
                        .and_then(|values| values.first())
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                    else {
                        continue;
                    };
                    let Some((graveyard_index, card_index)) = self
                        .state
                        .players
                        .iter()
                        .enumerate()
                        .find_map(|(player_index, player)| {
                            player
                                .graveyard
                                .iter()
                                .position(|candidate| candidate.instance_id == instance_id)
                                .map(|card_index| (player_index, card_index))
                        })
                    else {
                        continue;
                    };
                    let copied_card =
                        self.state.players[graveyard_index].graveyard[card_index].clone();
                    card.printed_definition = Some(card.definition.clone());
                    card.definition = Self::copiable_values(&copied_card).into();
                    card.definition.name = operation["name"]
                        .as_str()
                        .unwrap_or(&card.definition.name)
                        .to_string();
                    // CR 707.9b: only a stated base power and toughness
                    // replaces the copied card's own.
                    if operation.get("basePower").is_some()
                        || operation.get("baseToughness").is_some()
                    {
                        Self::remove_copied_power_toughness_definitions(&mut card.definition);
                        card.definition.power =
                            integer_value(&operation["basePower"]).map(|value| value.to_string());
                        card.definition.toughness = integer_value(&operation["baseToughness"])
                            .map(|value| value.to_string());
                    }
                    for keyword in operation["grantKeywords"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                    {
                        card.definition.printed_rules_mut().push(json!({
                            "kind": "keywordAbility",
                            "source": { "kind": "self" },
                            "ability": { "kind": keyword },
                        }));
                    }
                    if operation["tapped"].as_bool() == Some(true) {
                        card.tapped = true;
                    }
                    let added_types = operation["addTypes"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .filter(|card_type| {
                            !type_line_contains(&card.definition.type_line, card_type)
                        })
                        .collect::<Vec<_>>();
                    if !added_types.is_empty() {
                        let separator = if card.definition.type_line.contains(" - ") {
                            " "
                        } else {
                            " - "
                        };
                        card.definition.type_line = format!(
                            "{}{separator}{}",
                            card.definition.type_line,
                            added_types.join(" ")
                        );
                    }
                    if operation["exileChosenCard"].as_bool() == Some(true) {
                        let graveyard_owner_id = self.state.players[graveyard_index].id.clone();
                        let mut exiled = self.take_zone_card_for_movement(
                            graveyard_index,
                            "graveyard",
                            card_index,
                        )?;
                        exiled.flags.remove("faceDown");
                        let owner_id = exiled.owner.clone();
                        let owner_index = self.player_index(&owner_id)?;
                        self.put_owned_card_into_exile(owner_index, exiled)?;
                        self.enqueue_cards_left_graveyard_triggers(
                            &graveyard_owner_id,
                            std::slice::from_ref(&instance_id),
                        );
                        self.record_event(
                            "cardExiled",
                            Some(card.controller.clone()),
                            Some(instance_id),
                            json!({ "reason": "entryCopyReflexiveTrigger" }),
                        );
                    }
                }
                Some("copyEnteringPermanent") => {
                    let decision_id = operation["decisionId"].as_str().unwrap_or("entryCopy");
                    let Some(instance_id) = decisions
                        .get(decision_id)
                        .and_then(Value::as_array)
                        .and_then(|values| values.first())
                        .and_then(Value::as_str)
                    else {
                        continue;
                    };
                    let Some((player_index, card_index)) = self.permanent_position(instance_id)
                    else {
                        continue;
                    };
                    let copied = self.state.players[player_index].battlefield[card_index].clone();
                    card.printed_definition = Some(card.definition.clone());
                    card.definition = Self::copiable_values(&copied).into();
                    if operation["removeLegendary"].as_bool() == Some(true) {
                        card.definition.type_line = card
                            .definition
                            .type_line
                            .strip_prefix("Legendary ")
                            .unwrap_or(&card.definition.type_line)
                            .to_string();
                    }
                    if operation["copyCounters"].as_bool() == Some(true) {
                        for (counter, amount) in copied.counters {
                            *card.counters.entry(counter).or_default() += amount;
                        }
                    }
                    for keyword in operation["grantKeywords"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                    {
                        card.definition.printed_rules_mut().push(json!({
                            "kind": "keywordAbility",
                            "source": { "kind": "self" },
                            "ability": { "kind": keyword },
                        }));
                    }
                    // CR 707.9b: the stated exceptions are part of the
                    // copy's copiable values, the same modification list a
                    // token or stack copy applies; a later copy of this
                    // permanent copies them too.
                    if let Some(exceptions) = operation["except"].as_array() {
                        let source = Self::entering_replacement_source(card, decision_id);
                        for exception in exceptions {
                            self.apply_copy_exception(
                                &mut card.definition,
                                exception,
                                &source,
                                &BTreeMap::new(),
                                decisions,
                            )?;
                        }
                    }
                    // CR 614.12: the counters are put on the copy as it
                    // enters, by the characteristics the copy has.
                    for entry in operation["counters"].as_array().into_iter().flatten() {
                        if entry
                            .get("where")
                            .is_some_and(|filter| !matches_card_filter(&card.definition, filter))
                        {
                            continue;
                        }
                        let count = self
                            .numeric_expression_with_source_and_decisions(
                                &entry["count"],
                                &card.controller,
                                Some(card),
                                decisions,
                            )
                            .unwrap_or(0)
                            .max(0);
                        let counter = entry["counter"].as_str().unwrap_or_default().to_string();
                        if counter == "loyalty" {
                            // CR 306.5b: additional to the copy's own loyalty.
                            Self::put_starting_loyalty(card, decisions);
                        }
                        if !counter.is_empty() && count > 0 {
                            *card.counters.entry(counter).or_default() += count;
                        }
                    }
                    card.tapped = operation["tapped"].as_bool().unwrap_or(false);
                }
                Some("copyEnteringEquipment") => {
                    if let Some(definition) = self
                        .state
                        .players
                        .iter()
                        .flat_map(|player| player.battlefield.iter())
                        .find(|permanent| {
                            permanent.instance_id != card.instance_id
                                && type_line_contains(&permanent.definition.type_line, "Equipment")
                        })
                        .map(Self::copiable_values)
                    {
                        card.printed_definition = Some(card.definition.clone());
                        card.definition = definition.into();
                        card.definition.is_token = false;
                        card.flags.insert("copiedEquipment".to_string(), true);
                    }
                }
                // CR 603.12: `When you do`, the reflexive ability an optional
                // entry choice creates (`entering/reflexive.rs`).
                Some("createReflexiveTrigger") => {
                    self.create_entry_reflexive_trigger(card, operation, decisions)?;
                }
                Some("conditional") => {
                    // The entering object is the source its own condition
                    // reads (`castChoiceMade { spell: self }`).
                    let branch = if self.condition_value_with_source(
                        &operation["condition"],
                        &card.controller,
                        decisions,
                        Some(&*card),
                    ) {
                        &operation["then"]
                    } else {
                        &operation["else"]
                    };
                    self.apply_replacement_operations(
                        card,
                        branch,
                        decisions,
                        replacement_pipeline::reborrow_chooser(&mut provider),
                    )?;
                }
                _ => {
                    return Err(EngineError::new(format!(
                        "unsupported replacement operation reached execution: {}",
                        value_kind(operation).unwrap_or("missingKind")
                    )));
                }
            }
        }
        Ok(())
    }
}
