//! Mechanical domain adapter. Existing mutation/validation bodies are preserved.
//! `None`/`Ok(false)` means not handled; `Some(false)` means recognized but invalid.
//! A handled early no-op still returns `Ok(true)`. The root owns transactions.
use super::super::card_zone_transition::{ObjectTransitionReason, ObjectZone};
use super::super::*;

pub(super) fn node_requires_checkpoint(value: &Value) -> bool {
    matches!(
        value_kind(value),
        Some(
            "movePermanentsToOwnersLibraries"
                | "returnPermanentsToOwnersHands"
                | "returnToOwnersHand"
                | "putPermanentOnOwnerLibrary"
                | "blinkPermanent"
                | "blinkPermanents"
                | "putAbilitySourceOnOwnersLibrary"
                | "putPermanentOnBottomOwnersLibrary"
        )
    )
}

pub(super) fn supports_effect(effect: &Value) -> Option<bool> {
    Some(supports_known_effect(effect))
}

/// The objects a return effect names. The resolution prepares the filter of a
/// battlefield query, so it may read a relation of the candidate (`all
/// artifacts target player owns`, CR 108.3).
fn returned_collection_supported(object: &Value) -> bool {
    if object_collection_expression_supported(object) {
        return true;
    }
    let mut query = object.clone();
    let Some(filter) = query
        .as_object_mut()
        .filter(|query| query.get("kind").and_then(Value::as_str) == Some("eachPermanent"))
        .and_then(|query| query.remove("where"))
    else {
        return false;
    };
    object_collection_expression_supported(&query)
        && object_relation_eval::filter_supported_with_relations(
            &filter,
            permanent_filter_supported,
        )
}

fn supports_known_effect(effect: &Value) -> bool {
    match value_kind(effect) {
        Some("movePermanentsToOwnersLibraries") => {
            card_filter_supported(&effect["where"])
                && matches!(effect["position"].as_str(), Some("top" | "bottom"))
        }

        Some("returnPermanentsToOwnersHands") => card_filter_supported(&effect["where"]),
        Some("returnToOwnersHand") => {
            (matches!(
                value_kind(&effect["object"]),
                Some("self" | "abilitySource")
            ) || target_reference_supported(&effect["object"])
                || returned_collection_supported(&effect["object"])
                || target_reference_supported(&effect["permanent"]))
                && effect.get("bind").is_none_or(Value::is_string)
        }
        Some("putPermanentOnOwnerLibrary")
            if effect["position"].as_str() == Some("controllerChoice") =>
        {
            (target_reference_supported(&effect["permanent"])
                || matches!(
                    value_kind(&effect["permanent"]),
                    Some("self" | "abilitySource")
                ))
                && effect.get("cardsAbove").is_none()
                && effect["positionChoices"].as_array().is_some_and(|choices| {
                    choices.len() >= 2 && choices.iter().all(library_position_choice_supported)
                })
        }
        Some("putPermanentOnOwnerLibrary") => {
            (target_reference_supported(&effect["permanent"])
                || matches!(
                    value_kind(&effect["permanent"]),
                    Some("self" | "abilitySource")
                ))
                && matches!(
                    effect["position"].as_str(),
                    Some(
                        "top" | "bottom" | "ownerChoiceTopOrBottom" | "controllerChoiceTopOrBottom"
                    )
                )
                // CR 401.2: `ORDINAL from the top` keeps N cards above it.
                && effect.get("cardsAbove").is_none_or(|above| {
                    effect["position"].as_str() == Some("top") && numeric_expression_supported(above)
                })
        }
        Some("blinkPermanent") => {
            target_reference_supported(&effect["permanent"])
                && effect
                    .get("controller")
                    .is_none_or(player_reference_supported)
                && effect.get("tapped").is_none_or(Value::is_boolean)
        }
        Some("blinkPermanents") => {
            object_expression_supported(&effect["objects"])
                && numeric_expression_supported(&effect["repeat"])
        }
        Some("putAbilitySourceOnOwnersLibrary") => true,
        Some("putPermanentOnBottomOwnersLibrary") => target_reference_supported(&effect["object"]),
        _ => false,
    }
}

/// One position a chosen library destination offers: the top (optionally
/// beneath N cards, CR 401.2) or the bottom.
fn library_position_choice_supported(choice: &Value) -> bool {
    match choice["position"].as_str() {
        Some("top") => choice
            .get("cardsAbove")
            .is_none_or(numeric_expression_supported),
        Some("bottom") => choice.get("cardsAbove").is_none(),
        _ => false,
    }
}

/// The option label of one offered library position, unique by its index.
fn library_position_choice_label(index: usize, choice: &Value) -> String {
    let position = choice["position"].as_str().unwrap_or("top");
    match choice
        .get("cardsAbove")
        .and_then(|above| above["value"].as_i64())
    {
        Some(above) => format!("{}: {position} beneath {above} card(s)", index + 1),
        None => format!("{}: {position}", index + 1),
    }
}

impl GameEngine {
    pub(super) fn execute_permanent_movement_domain(
        &mut self,
        effect: &Value,
        _next_effect: Option<&Value>,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<bool, EngineError> {
        self.execute_permanent_movement_domain_known(
            effect,
            stack_object,
            bindings,
            decisions,
            provider,
        )
        .map(|()| true)
    }

    fn execute_permanent_movement_domain_known(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        match value_kind(effect) {
            Some("blinkPermanent") => {
                let Some(TargetRef::Permanent { instance_id }) =
                    self.resolve_target(&effect["permanent"], stack_object, bindings)
                else {
                    return Ok(());
                };
                let Some((player_index, card_index)) = self.permanent_position(&instance_id) else {
                    return Ok(());
                };
                let owner_id = self.state.players[player_index].battlefield[card_index]
                    .owner
                    .clone();
                let return_controller = effect
                    .get("controller")
                    .and_then(|player| self.resolve_player(player, stack_object, bindings))
                    .unwrap_or_else(|| owner_id.clone());
                self.exile_permanent(&instance_id)?;
                let owner_index = self.player_index(&owner_id)?;
                let constraint = ("exile".to_string(), owner_index);
                let Some(source) =
                    self.prepare_card_movement_source(&instance_id, Some(&constraint))?
                else {
                    return Ok(());
                };
                let entry_policy = self.capture_zone_entry_policy();
                let definition = &self
                    .card_outside_battlefield(&instance_id)
                    .ok_or_else(|| EngineError::new("blink return source disappeared"))?
                    .definition;
                if entry_policy.admission(definition, "exile").is_prohibited() {
                    return Ok(());
                }
                let replace_with_exile =
                    entry_policy.destination_replacement(definition) == Some("exile");
                let mut card = self.take_prepared_movement_card(source)?;
                if replace_with_exile {
                    card.card.controller = card.card.owner.clone();
                    self.commit_movement_identity(
                        &mut card,
                        &ObjectZone::Exile,
                        ObjectTransitionReason::Reexile,
                    )?;
                    self.state.players[owner_index].exile.push(card.card);
                    return Ok(());
                }
                card.controller = return_controller.clone();
                card.summoning_sick = true;
                card.tapped = effect["tapped"].as_bool().unwrap_or(false);
                let Some(mut card) =
                    self.apply_enter_replacements_to_moving_card(card, provider)?
                else {
                    // Its owner's graveyard replaced the return.
                    return Ok(());
                };
                self.commit_movement_identity(
                    &mut card,
                    &ObjectZone::Battlefield,
                    ObjectTransitionReason::Move,
                )?;
                let trigger_source = card.card.clone();
                let controller_index = self.player_index(&return_controller)?;
                self.state.players[controller_index]
                    .battlefield
                    .push(card.card);
                self.record_event(
                    "permanentBlinked",
                    Some(return_controller),
                    Some(instance_id),
                    json!({}),
                );
                self.enqueue_enter_battlefield_triggers(&trigger_source);
            }
            Some("blinkPermanents") => {
                let instance_ids = self
                    .resolve_runtime_object_ids(
                        &effect["objects"],
                        stack_object,
                        bindings,
                        decisions,
                    )
                    .unwrap_or_default();
                let repeat = self
                    .runtime_numeric_expression(
                        &effect["repeat"],
                        stack_object,
                        bindings,
                        decisions,
                    )
                    .unwrap_or(1)
                    .max(0);
                for _ in 0..repeat {
                    let mut exiled = Vec::new();
                    for instance_id in &instance_ids {
                        let Some((player_index, card_index)) = self.permanent_position(instance_id)
                        else {
                            continue;
                        };
                        let owner_id = self.state.players[player_index].battlefield[card_index]
                            .owner
                            .clone();
                        self.exile_permanent(instance_id)?;
                        exiled.push((instance_id.clone(), owner_id));
                    }
                    for (instance_id, owner_id) in exiled {
                        let owner_index = self.player_index(&owner_id)?;
                        let constraint = ("exile".to_string(), owner_index);
                        let Some(source) =
                            self.prepare_card_movement_source(&instance_id, Some(&constraint))?
                        else {
                            continue;
                        };
                        let entry_policy = self.capture_zone_entry_policy();
                        let definition = &self
                            .card_outside_battlefield(&instance_id)
                            .ok_or_else(|| EngineError::new("blink return source disappeared"))?
                            .definition;
                        if entry_policy.admission(definition, "exile").is_prohibited() {
                            continue;
                        }
                        let replace_with_exile =
                            entry_policy.destination_replacement(definition) == Some("exile");
                        let mut card = self.take_prepared_movement_card(source)?;
                        if replace_with_exile {
                            card.card.controller = card.card.owner.clone();
                            self.commit_movement_identity(
                                &mut card,
                                &ObjectZone::Exile,
                                ObjectTransitionReason::Reexile,
                            )?;
                            self.state.players[owner_index].exile.push(card.card);
                            continue;
                        }
                        card.controller = owner_id.clone();
                        card.summoning_sick = true;
                        let Some(mut card) =
                            self.apply_enter_replacements_to_moving_card(card, provider)?
                        else {
                            // Its owner's graveyard replaced the return.
                            continue;
                        };
                        self.commit_movement_identity(
                            &mut card,
                            &ObjectZone::Battlefield,
                            ObjectTransitionReason::Move,
                        )?;
                        let trigger_source = card.card.clone();
                        self.state.players[owner_index].battlefield.push(card.card);
                        self.record_event(
                            "permanentBlinked",
                            Some(owner_id),
                            Some(instance_id),
                            json!({}),
                        );
                        self.enqueue_enter_battlefield_triggers(&trigger_source);
                    }
                }
            }
            Some("returnToOwnersHand") => {
                if returned_collection_supported(&effect["object"]) {
                    let mut returned = Vec::new();
                    // Targets that became illegal are not affected, but the
                    // remaining legal targets still are (CR 608.2b).
                    for instance_id in self
                        .resolve_runtime_object_ids_for_effect(
                            &effect["object"],
                            stack_object,
                            bindings,
                            decisions,
                        )?
                        .unwrap_or_default()
                    {
                        self.return_permanent_to_hand(&instance_id)?;
                        if self.card_zone_owner_id(&instance_id, "hand").is_some() {
                            returned.push(instance_id);
                        }
                    }
                    if let Some(binding) = effect["bind"].as_str() {
                        bindings.insert(binding.to_string(), RuntimeBinding::Objects(returned));
                    }
                    return Ok(());
                }
                if matches!(
                    value_kind(&effect["object"]),
                    Some("self" | "abilitySource")
                ) {
                    self.return_permanent_to_hand(&stack_object.card.instance_id)?;
                    return Ok(());
                }
                if let Some(target) = self
                    .resolve_target(&effect["object"], stack_object, bindings)
                    .or_else(|| self.resolve_target(&effect["permanent"], stack_object, bindings))
                {
                    match target {
                        TargetRef::Permanent { instance_id } => {
                            self.return_permanent_to_hand(&instance_id)?;
                        }
                        TargetRef::StackObject { stack_id } => {
                            self.return_stack_object_to_hand(&stack_id)?;
                        }
                        TargetRef::Player { .. } | TargetRef::Card { .. } => {}
                    }
                }
            }
            Some("putPermanentOnOwnerLibrary") => {
                // `choose target creature spell. Its owner puts it on ...`:
                // the declared object is a spell on the stack (CR 400.3).
                let mut stack_target = None;
                let instance_id = match value_kind(&effect["permanent"]) {
                    // The ability's source permanent (`put this creature on
                    // top of its owner's library`).
                    Some("self" | "abilitySource") => stack_object.card.instance_id.clone(),
                    _ => match self.resolve_target(&effect["permanent"], stack_object, bindings) {
                        Some(TargetRef::Permanent { instance_id }) => instance_id,
                        Some(TargetRef::StackObject { stack_id }) => {
                            let Some(spell) = self.state.stack.iter().find(|object| {
                                object.id == stack_id && stack_object_is_spell(object)
                            }) else {
                                return Ok(());
                            };
                            let instance_id = spell.card.instance_id.clone();
                            stack_target = Some((stack_id, spell.card.owner.clone()));
                            instance_id
                        }
                        _ => return Ok(()),
                    },
                };
                // CR 608.2n: the resolving spell itself (`put NAME into its
                // owner's library seventh from the top`) is on the stack, not
                // the battlefield; the move replaces its finishing-step move
                // to the graveyard. A copy ceases to exist (CR 707.10a).
                let resolving_spell = matches!(
                    value_kind(&effect["permanent"]),
                    Some("self" | "abilitySource")
                ) && stack_object_is_spell(stack_object)
                    && self.permanent_position(&instance_id).is_none();
                let owner_id = if resolving_spell {
                    if is_spell_copy(&stack_object.card) {
                        return Ok(());
                    }
                    stack_object.card.owner.clone()
                } else if let Some((_, owner)) = &stack_target {
                    owner.clone()
                } else {
                    let Some((player_index, card_index)) = self.permanent_position(&instance_id)
                    else {
                        return Ok(());
                    };
                    self.state.players[player_index].battlefield[card_index]
                        .owner
                        .clone()
                };
                // `its owner puts it on their choice of ...` is the owner's
                // choice; `on your choice of ...` is the controller's
                // (CR 608.2d).
                let chooser = match effect["position"].as_str() {
                    Some("ownerChoiceTopOrBottom") => Some(owner_id.clone()),
                    Some("controllerChoiceTopOrBottom") => Some(stack_object.controller.clone()),
                    _ => None,
                };
                let mut cards_above = effect.get("cardsAbove").cloned();
                let position = if effect["position"].as_str() == Some("controllerChoice") {
                    // `second from the top or on the bottom` (CR 608.2d): the
                    // instruction's controller (its performer, when another
                    // player performs it) picks one written position; each
                    // keeps its own cards above it.
                    let choices = effect["positionChoices"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                    let labels = choices
                        .iter()
                        .enumerate()
                        .map(|(index, choice)| library_position_choice_label(index, choice))
                        .collect::<Vec<_>>();
                    let chosen = self.choose_resolution_option(
                        stack_object,
                        provider,
                        &stack_object.controller,
                        labels.clone(),
                        "Choose where to put the permanent in its owner's library.",
                    )?;
                    let index = chosen
                        .and_then(|chosen| labels.iter().position(|label| *label == chosen))
                        .unwrap_or(0);
                    let Some(choice) = choices.get(index) else {
                        return Ok(());
                    };
                    cards_above = choice.get("cardsAbove").cloned();
                    choice["position"].as_str().unwrap_or("top").to_string()
                } else if let Some(chooser) = chooser {
                    self.choose_resolution_option(
                        stack_object,
                        provider,
                        &chooser,
                        vec!["top".to_string(), "bottom".to_string()],
                        "Choose where to put the permanent in your library.",
                    )?
                    .unwrap_or_else(|| "top".to_string())
                } else {
                    effect["position"].as_str().unwrap_or("top").to_string()
                };
                if resolving_spell {
                    // The finishing step puts the card at this position from
                    // the top (1 is the top); the bottom is past every card.
                    let from_top = if position == "bottom" {
                        u64::MAX
                    } else {
                        let above = match cards_above.as_ref() {
                            Some(above) => self
                                .runtime_numeric_expression(
                                    above,
                                    stack_object,
                                    bindings,
                                    decisions,
                                )
                                .unwrap_or(0)
                                .max(0),
                            None => 0,
                        };
                        u64::try_from(above).unwrap_or(0).saturating_add(1)
                    };
                    decisions.insert(
                        "resolutionLibraryPositionFromTop".to_string(),
                        json!(from_top),
                    );
                    return Ok(());
                }
                let owner_index = self.player_index(&owner_id)?;
                match &stack_target {
                    Some((stack_id, _)) => {
                        self.put_stack_object_on_owner_library(stack_id, &position)?;
                    }
                    None => self.put_permanent_on_owner_library(&instance_id, &position)?,
                }
                // `ORDINAL from the top`: the card put on top is moved below
                // that many cards (CR 401.2). A replacement that sent it
                // elsewhere leaves nothing to move.
                if let Some(above) = cards_above.as_ref() {
                    let above = self
                        .runtime_numeric_expression(above, stack_object, bindings, decisions)
                        .unwrap_or(0)
                        .max(0);
                    let top_is_moved = self.state.players[owner_index]
                        .library
                        .last()
                        .is_some_and(|card| card.instance_id == instance_id);
                    if top_is_moved && above > 0 {
                        self.place_library_card_beneath_top(
                            owner_index,
                            &instance_id,
                            usize::try_from(above).unwrap_or(0),
                        );
                    }
                }
            }
            Some("movePermanentsToOwnersLibraries") => {
                let ids = self
                    .state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|card| matches_permanent_filter(card, &effect["where"]))
                    .map(|card| card.instance_id.clone())
                    .collect::<Vec<_>>();
                for instance_id in ids {
                    let position = effect["position"].as_str().unwrap_or("bottom");
                    self.put_permanent_on_owner_library(&instance_id, position)?;
                }
            }

            Some("returnPermanentsToOwnersHands") => {
                let ids = self
                    .state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|permanent| matches_permanent_filter(permanent, &effect["where"]))
                    .map(|permanent| permanent.instance_id.clone())
                    .collect::<Vec<_>>();
                for instance_id in ids {
                    self.return_permanent_to_hand(&instance_id)?;
                }
            }
            Some("putAbilitySourceOnOwnersLibrary") => {
                let instance_id = stack_object.card.instance_id.clone();
                if self.permanent_position(&instance_id).is_none() {
                    return Ok(());
                }
                self.put_permanent_on_owner_library(&instance_id, "top")?;
                self.record_event(
                    "abilitySourcePutOnLibrary",
                    Some(stack_object.controller.clone()),
                    Some(instance_id),
                    json!({ "position": "top" }),
                );
            }
            Some("putPermanentOnBottomOwnersLibrary") => {
                let Some(TargetRef::Permanent { instance_id }) =
                    self.resolve_target(&effect["object"], stack_object, bindings)
                else {
                    return Ok(());
                };
                if self.permanent_position(&instance_id).is_none() {
                    return Ok(());
                }
                self.put_permanent_on_owner_library(&instance_id, "bottom")?;
            }
            _ => {
                return Err(EngineError::new(format!(
                    "unsupported effect reached execution: {}",
                    value_kind(effect).unwrap_or("missingKind")
                )));
            }
        }
        Ok(())
    }
}
