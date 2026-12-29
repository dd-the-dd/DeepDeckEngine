//! Mechanical domain adapter. Existing mutation/validation bodies are preserved.
//! `None`/`Ok(false)` means not handled; `Some(false)` means recognized but invalid.
//! A handled early no-op still returns `Ok(true)`. The root owns transactions.
use super::super::*;

pub(super) fn supports_effect(effect: &Value) -> Option<bool> {
    Some(supports_known_effect(effect))
}

fn supports_known_effect(effect: &Value) -> bool {
    match value_kind(effect) {
        Some("conjureNamedCard") => {
            player_reference_supported(&effect["player"])
                && effect["name"].is_string()
                && matches!(effect["destination"].as_str(), Some("hand" | "battlefield"))
        }
        // The digital card creation (`conjure`, `draft`): new cards created
        // outside the game and bound for the move that brings them in.
        Some("conjureCards") => {
            effect["id"].is_string()
                && player_reference_supported(&effect["player"])
                && numeric_expression_supported(&effect["count"])
                && conjured_source_supported(&effect["source"])
        }
        Some("createTokens") => {
            // A written description states its power and toughness, or none
            // at all with at least one card type: a noncreature token, or a
            // creature defined by its own ability (CR 604.3).
            let written_without_statistics = effect["token"].get("power").is_none()
                && effect["token"].get("toughness").is_none()
                && value_kind(&effect["token"]).is_none()
                && effect["token"]["types"]
                    .as_array()
                    .is_some_and(|types| !types.is_empty() && types.iter().all(Value::is_string));
            let token_supported = (numeric_expression_supported(&effect["token"]["power"])
                && numeric_expression_supported(&effect["token"]["toughness"]))
                || written_without_statistics
                || (value_kind(&effect["token"]) == Some("namedToken")
                    && effect["token"]["name"].as_str().is_some_and(|name| {
                        named_token_rules(name).is_some()
                            || matches!(name, "Clue" | "Food" | "Treasure")
                    }));
            numeric_expression_supported(&effect["quantity"])
                && token_supported
                && effect
                    .get("controller")
                    .is_none_or(player_reference_supported)
                && effect["token"]["abilities"]
                    .as_array()
                    .is_none_or(|abilities| {
                        abilities.iter().all(|ability| {
                            rule_supported(ability)
                                || keyword_rule_supported(ability)
                                || keyword_kind_supported(ability)
                        })
                    })
                && effect["counters"].as_array().is_none_or(|counters| {
                    counters.iter().all(|counter| {
                        counter["counter"].is_string()
                            && numeric_expression_supported(&counter["count"])
                    })
                })
                && effect.get("tapped").is_none_or(Value::is_boolean)
                // CR 508.4: tokens put onto the battlefield attacking.
                && effect.get("attacking").is_none_or(Value::is_boolean)
                && effect.get("attackingDefender").is_none_or(|policy| {
                    effect["attacking"].as_bool() == Some(true)
                        && super::super::entering_attacking::entering_attack_supported(policy)
                })
                // CR 111.3, 303.4f: an Aura token entering attached to one
                // object (the source, a target, a bound or observed object).
                && effect.get("attachTo").is_none_or(|object| {
                    copied_object_supported(object) || object_expression_supported(object)
                })
                // CR 506.3e: the tokens enter blocking one attacking creature
                // (the block record's counterpart, a target, a bound object).
                && effect.get("blockingAttacker").is_none_or(|object| {
                    effect.get("attachTo").is_none()
                        && (copied_object_supported(object) || object_expression_supported(object))
                })
                // CR 205.4: supertypes named by the effect precede the types.
                && effect["token"].get("supertypes").is_none_or(|supertypes| {
                    supertypes.as_array().is_some_and(|supertypes| {
                        supertypes.iter().all(|supertype| {
                            matches!(supertype.as_str(), Some("Legendary" | "Snow" | "Basic"))
                        })
                    })
                })
                && effect
                    .get("exileWhenSourceLeaves")
                    .is_none_or(Value::is_boolean)
                // CR 508.1d: an attack requirement of each created token.
                && effect.get("combatRequirement").is_none_or(
                    super::super::combat_requirements::created_token_requirement_supported,
                )
                && effect.get("bind").is_none_or(Value::is_string)
                // CR 111.1: one creation of several written token bodies
                // joins the tokens it creates to the binding of the first.
                && effect.get("bindJoin").is_none_or(|join| {
                    join.as_bool() == Some(true) && effect["bind"].is_string()
                })
        }
        // CR 707.2, 611.2c: each object of a battlefield operand (the
        // source, a target, a bound or observed object, a collection)
        // becomes a copy of one object: the source, a target, or the
        // observed entering permanent.
        Some("becomeCopyOfPermanent") => {
            super::battlefield_object_operand_supported(&effect["object"])
                && copied_object_supported(&effect["copy"])
                && effect["retainResolvingAbility"].is_boolean()
                // CR 707.9b: the copiable-value exceptions of the copy.
                && effect.get("except").is_none_or(|exceptions| {
                    exceptions.as_array().is_some_and(|exceptions| {
                        exceptions
                            .iter()
                            .all(super::super::validation::copy_exception_supported)
                    })
                })
                && effect.get("duration").is_none_or(|duration| {
                    matches!(
                        value_kind(duration),
                        Some("untilEndOfCurrentTurn" | "whileSourceOnBattlefield")
                    )
                })
        }
        // CR 707.12: one copy of one card (`card`) or of each card of an
        // object set (`cards`), each created in exile, where the copied
        // cards are.
        Some("createCardCopy") => {
            (effect.get("card").is_some() != effect.get("cards").is_some())
                && effect.get("card").is_none_or(target_reference_supported)
                && effect.get("cards").is_none_or(object_expression_supported)
                && effect["fromZone"].as_str() == Some("exile")
                && player_reference_supported(&effect["player"])
                && effect["to"].as_str() == Some("exile")
                && effect["bind"].is_string()
        }
        Some("ceaseToExist") => {
            object_expression_supported(&effect["objects"])
                && effect["fromZone"].as_str() == Some("exile")
        }
        _ => false,
    }
}

/// What a `conjureCards` creation creates: a card of the catalog by its
/// exact name, a duplicate of each object of a collection, or a card of a
/// spellbook selected at random or chosen among offered cards.
fn conjured_source_supported(source: &Value) -> bool {
    match value_kind(source) {
        Some("namedCard") => source["name"]
            .as_str()
            .is_some_and(|name| !name.trim().is_empty()),
        Some("duplicate") => object_expression_supported(&source["objects"]),
        Some("spellbook") => {
            let book_supported = match value_kind(&source["book"]) {
                Some("self") => true,
                Some("named") => source["book"]["name"]
                    .as_str()
                    .is_some_and(|name| !name.trim().is_empty()),
                _ => false,
            };
            let selection_supported = match value_kind(&source["selection"]) {
                Some("random") => true,
                Some("choice") => source["selection"]
                    .get("offered")
                    .is_none_or(|offered| offered.as_u64().is_some_and(|offered| offered > 0)),
                _ => false,
            };
            book_supported && selection_supported
        }
        _ => false,
    }
}

/// The one object a copy effect copies (CR 707.2).
fn copied_object_supported(copy: &Value) -> bool {
    // `triggeringCard`: the card the event's object became (`becomes a copy
    // of that card` after a creature card was put into a graveyard).
    matches!(
        value_kind(copy),
        Some("self" | "abilitySource" | "triggeringCard")
    ) || target_reference_supported(copy)
        // `the sacrificed creature`: its paying cost's record (CR 608.2h).
        || super::super::object_condition::cost_paid_permanent_reference(copy)
        || entry_observation::observed_object_reference_supported(copy)
}

impl GameEngine {
    /// The instance the copied-object reference names: the source (its
    /// last-known information when it left, CR 608.2h), a target, or the
    /// observed entering permanent.
    fn copied_object_id(
        &self,
        copy: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Result<Option<String>, EngineError> {
        Ok(match value_kind(copy) {
            Some("self" | "abilitySource") => Some(stack_object.card.instance_id.clone()),
            Some("observedEventObject") => {
                self.resolve_observed_event_permanent(copy, stack_object)?
            }
            // The card the event's object became in a public zone (CR 400.7),
            // while it is still there as that object.
            Some("triggeringCard") => self.event_card_ids(stack_object).into_iter().next(),
            _ => {
                self.resolve_target(copy, stack_object, bindings)
                    .and_then(|target| match target {
                        TargetRef::Permanent { instance_id } | TargetRef::Card { instance_id } => {
                            Some(instance_id)
                        }
                        TargetRef::Player { .. } | TargetRef::StackObject { .. } => None,
                    })
            }
        })
    }

    /// The copiable values of the copied object (CR 707.2): a card this
    /// source exiled as it last existed, a permanent on the battlefield, or
    /// the source as it last existed.
    fn copied_definition(
        &self,
        copy_id: &str,
        stack_object: &StackObject,
    ) -> Option<CardDefinition> {
        self.state
            .rule_modifiers
            .iter()
            .find(|modifier| {
                value_kind(modifier) == Some("exiledWithSource")
                    && modifier["sourceCardInstanceId"].as_str()
                        == Some(stack_object.card.instance_id.as_str())
                    && modifier["cardInstanceId"].as_str() == Some(copy_id)
            })
            .and_then(|modifier| {
                serde_json::from_value::<CardDefinition>(modifier["lastKnownDefinition"].clone())
                    .ok()
            })
            .or_else(|| {
                let (player_index, card_index) = self.permanent_position(copy_id)?;
                Some(Self::copiable_values(
                    &self.state.players[player_index].battlefield[card_index],
                ))
            })
            .or_else(|| {
                (stack_object.card.instance_id == copy_id)
                    .then(|| Self::copiable_values(&stack_object.card))
            })
            // CR 707.2: a card in any other zone is copied by its copiable
            // values (`becomes a copy of that card` over a graveyard, hand,
            // library or exile card), the same values a duplicate reads.
            .or_else(|| {
                self.card_outside_battlefield(copy_id)
                    .map(Self::copiable_values)
            })
    }

    /// One battlefield object becomes a copy of `copied_definition`.
    fn become_copy(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        object_id: String,
        copy_id: &str,
        copied_definition: &CardDefinition,
    ) {
        let source_id = stack_object.card.instance_id.clone();
        let Some((object_player_index, object_card_index)) = self.permanent_position(&object_id)
        else {
            return;
        };
        let original_definition = self.state.players[object_player_index].battlefield
            [object_card_index]
            .definition
            .clone();
        let original_printed_definition = self.state.players[object_player_index].battlefield
            [object_card_index]
            .printed_definition
            .clone();
        let retained_rule = effect["retainResolvingAbility"]
            .as_bool()
            .unwrap_or(false)
            .then(|| stack_object.ability_rule.clone())
            .flatten()
            .or_else(|| {
                original_definition
                    .printed_rules()
                    .iter()
                    .find(|rule| {
                        value_kind(rule) == Some("activatedAbility")
                            && rule["effects"].as_array().is_some_and(|effects| {
                                effects.iter().any(|effect| {
                                    value_kind(effect) == Some("becomeCopyOfPermanent")
                                })
                            })
                    })
                    .cloned()
            });
        let mut definition = copied_definition.clone();
        definition.is_commander = original_definition.is_commander;
        definition.is_game_piece = original_definition.is_game_piece;
        definition.is_sideboard = original_definition.is_sideboard;
        definition.is_token = original_definition.is_token;
        if let Some(rule) = retained_rule
            && !definition.printed_rules().contains(&rule)
        {
            definition.printed_rules_mut().push(rule);
        }
        let temporary = value_kind(&effect["duration"]) == Some("untilEndOfCurrentTurn");
        if temporary {
            self.state.players[object_player_index].battlefield[object_card_index]
                .printed_definition = Some(original_definition.clone());
            self.state.players[object_player_index].battlefield[object_card_index]
                .flags
                .insert("temporaryCopyUntilEndOfTurn".to_string(), true);
            self.state.rule_modifiers.retain(|modifier| {
                value_kind(modifier) != Some("temporaryCopyUntilEndOfTurn")
                    || modifier["cardInstanceId"].as_str() != Some(object_id.as_str())
            });
            self.state.rule_modifiers.push(json!({
                "kind": "temporaryCopyUntilEndOfTurn",
                "cardInstanceId": object_id.clone(),
                "originalDefinition": original_definition.clone(),
                "expiresAfterTurn": self.state.turn_number,
            }));
        }
        if value_kind(&effect["duration"]) == Some("whileSourceOnBattlefield") {
            self.state.players[object_player_index].battlefield[object_card_index]
                .printed_definition = Some(original_definition.clone());
            self.state.rule_modifiers.retain(|modifier| {
                value_kind(modifier) != Some("copyWhileSourceOnBattlefield")
                    || modifier["targetCardInstanceId"].as_str() != Some(object_id.as_str())
            });
            self.state.rule_modifiers.push(json!({
                "kind": "copyWhileSourceOnBattlefield",
                "sourceCardInstanceId": source_id,
                "targetCardInstanceId": object_id.clone(),
                "originalDefinition": original_definition,
                "originalPrintedDefinition": original_printed_definition,
            }));
        }
        self.state.players[object_player_index].battlefield[object_card_index].definition =
            definition.into();
        self.record_event(
            "permanentBecameCopy",
            Some(stack_object.controller.clone()),
            Some(object_id),
            json!({ "copiedPermanentId": copy_id, "retainedResolvingAbility": effect["retainResolvingAbility"] }),
        );
    }

    pub(super) fn execute_tokens_copies_domain(
        &mut self,
        effect: &Value,
        _next_effect: Option<&Value>,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<bool, EngineError> {
        self.execute_tokens_copies_domain_known(effect, stack_object, bindings, decisions, provider)
            .map(|()| true)
    }

    fn execute_tokens_copies_domain_known(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        match value_kind(effect) {
            Some("createCardCopy") => {
                // The copied cards, in effect order; only a card still in
                // exile is copied (CR 400.7, 707.12).
                let copied_ids = if effect.get("cards").is_some() {
                    self.resolve_runtime_object_ids(
                        &effect["cards"],
                        stack_object,
                        bindings,
                        decisions,
                    )
                    .unwrap_or_default()
                } else {
                    match self.resolve_target(&effect["card"], stack_object, bindings) {
                        Some(TargetRef::Card { instance_id }) => vec![instance_id],
                        _ => Vec::new(),
                    }
                };
                let originals = copied_ids
                    .iter()
                    .filter_map(|instance_id| {
                        self.state
                            .players
                            .iter()
                            .flat_map(|player| player.exile.iter())
                            .find(|card| &card.instance_id == instance_id)
                            .cloned()
                    })
                    .collect::<Vec<_>>();
                let Some(player_id) =
                    self.resolve_player(&effect["player"], stack_object, bindings)
                else {
                    return Ok(());
                };
                let player_index = self.player_index(&player_id)?;
                let mut copy_ids = Vec::with_capacity(originals.len());
                for original in originals {
                    self.copy_sequence += 1;
                    let copy_id =
                        format!("copy:card:{}:{}", original.instance_id, self.copy_sequence);
                    let mut copy = CardInstance {
                        instance_id: copy_id.clone(),
                        definition: original.definition,
                        printed_definition: None,
                        owner: player_id.clone(),
                        controller: player_id.clone(),
                        tapped: false,
                        summoning_sick: false,
                        damage_marked: 0,
                        power_modifier: 0,
                        toughness_modifier: 0,
                        counters: BTreeMap::new(),
                        flags: BTreeMap::from([("isSpellCopy".to_string(), true)]),
                        battle_protector: None,
                        attached_to: None,
                    };
                    self.admit_new_card_carrier(&mut copy)?;
                    self.state.players[player_index].exile.push(copy);
                    self.record_event(
                        "cardCopyCreated",
                        Some(player_id.clone()),
                        Some(copy_id.clone()),
                        json!({
                            "copiedCardInstanceId": original.instance_id,
                            "sourceCardInstanceId": stack_object.card.instance_id,
                            "zone": "exile",
                        }),
                    );
                    copy_ids.push(copy_id);
                }
                if let Some(binding_id) = effect["bind"].as_str() {
                    bindings.insert(binding_id.to_string(), RuntimeBinding::Objects(copy_ids));
                }
            }
            Some("ceaseToExist") => {
                let copy_ids = self
                    .resolve_runtime_object_ids(
                        &effect["objects"],
                        stack_object,
                        bindings,
                        decisions,
                    )
                    .unwrap_or_default();
                for copy_id in copy_ids {
                    let player_index = self.state.players.iter().position(|player| {
                        player
                            .exile
                            .iter()
                            .any(|card| card.instance_id == copy_id && is_spell_copy(card))
                    });
                    if let Some(player_index) = player_index {
                        self.remove_ephemeral_copy_from_exile(
                            player_index,
                            &copy_id,
                            &stack_object.card.instance_id,
                        );
                    }
                }
            }
            Some("conjureCards") => {
                self.conjure_cards(effect, stack_object, bindings, decisions, provider)?;
            }
            Some("conjureNamedCard") => {
                let Some(player_id) =
                    self.resolve_player(&effect["player"], stack_object, bindings)
                else {
                    return Ok(());
                };
                let Some(name) = effect["name"].as_str() else {
                    return Ok(());
                };
                let Some(definition) = self
                    .card_source
                    .compile_named_card_definition(name)
                    .map_err(EngineError::new)?
                else {
                    return Err(EngineError::new(format!(
                        "conjured card is absent from the catalog: {name}"
                    )));
                };
                self.copy_sequence += 1;
                let instance_id = format!(
                    "{}:conjured:{}:{}",
                    player_id, self.copy_sequence, definition.id
                );
                let mut card = CardInstance {
                    instance_id: instance_id.clone(),
                    printed_definition: None,
                    definition: definition.into(),
                    owner: player_id.clone(),
                    controller: player_id.clone(),
                    tapped: false,
                    summoning_sick: true,
                    damage_marked: 0,
                    power_modifier: 0,
                    toughness_modifier: 0,
                    counters: BTreeMap::new(),
                    flags: BTreeMap::from([("conjured".to_string(), true)]),
                    battle_protector: None,
                    attached_to: None,
                };
                let player_index = self.player_index(&player_id)?;
                match effect["destination"].as_str() {
                    Some("battlefield") => {
                        self.apply_enter_replacements(&mut card, provider)?;
                        self.admit_new_card_carrier(&mut card)?;
                        let trigger_source = card.clone();
                        self.state.players[player_index].battlefield.push(card);
                        self.enqueue_enter_battlefield_triggers(&trigger_source);
                    }
                    Some("library") => {
                        card.summoning_sick = false;
                        self.admit_new_card_carrier(&mut card)?;
                        self.state.players[player_index].library.push(card);
                    }
                    _ => {
                        card.summoning_sick = false;
                        self.admit_new_card_carrier(&mut card)?;
                        self.state.players[player_index].hand.push(card);
                    }
                }
                self.record_event(
                    "cardConjured",
                    Some(player_id),
                    Some(instance_id),
                    json!({ "name": name, "destination": effect["destination"] }),
                );
                self.enqueue_conjured_triggers(&stack_object.controller);
            }
            Some("becomeCopyOfPermanent") => {
                // The permanent a sacrifice cost paid with, by its copiable
                // values as it last existed (CR 608.2h, 707.2).
                let recorded = super::super::object_condition::cost_paid_permanent_last_known(
                    &effect["copy"],
                    stack_object,
                )?;
                let (copy_id, mut copied_definition) = if let Some(card) = recorded {
                    (card.instance_id.clone(), Self::copiable_values(&card))
                } else {
                    let Some(copy_id) =
                        self.copied_object_id(&effect["copy"], stack_object, bindings)?
                    else {
                        return Ok(());
                    };
                    let Some(copied_definition) = self.copied_definition(&copy_id, stack_object)
                    else {
                        return Ok(());
                    };
                    (copy_id, copied_definition)
                };
                // CR 707.9b: the exceptions are part of the copied values.
                for exception in effect["except"].as_array().into_iter().flatten() {
                    self.apply_copy_exception(
                        &mut copied_definition,
                        exception,
                        stack_object,
                        bindings,
                        decisions,
                    )?;
                }
                // CR 611.2c: the affected set is locked in at resolution. An
                // object that would copy itself keeps its copiable values.
                for object_id in self.battlefield_operand_ids(
                    &effect["object"],
                    stack_object,
                    bindings,
                    decisions,
                )? {
                    if object_id == copy_id {
                        continue;
                    }
                    self.become_copy(
                        effect,
                        stack_object,
                        object_id,
                        &copy_id,
                        &copied_definition,
                    );
                }
            }
            Some("createTokens") => {
                let created_ids = self.create_tokens_with_provider(
                    effect,
                    stack_object,
                    bindings,
                    decisions,
                    provider,
                )?;
                if effect["exileWhenSourceLeaves"].as_bool() == Some(true) {
                    for token_id in &created_ids {
                        self.state.rule_modifiers.push(json!({
                            "kind": "exileTokenWhenSourceLeaves",
                            "sourceCardInstanceId": stack_object.card.instance_id,
                            "tokenId": token_id,
                        }));
                    }
                }
                if let Some(requirement) = effect.get("combatRequirement") {
                    self.install_created_token_requirement(
                        requirement,
                        &created_ids,
                        stack_object,
                        bindings,
                    )?;
                }
                if let Some(binding) = effect["bind"].as_str() {
                    let mut bound = match bindings.get(binding) {
                        Some(RuntimeBinding::Objects(earlier))
                            if effect["bindJoin"].as_bool() == Some(true) =>
                        {
                            earlier.clone()
                        }
                        _ => Vec::new(),
                    };
                    bound.extend(created_ids);
                    bindings.insert(binding.to_string(), RuntimeBinding::Objects(bound));
                }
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

impl GameEngine {
    /// `conjureCards` (Alchemy `conjure`, `draft`): creates new cards outside
    /// the game, owned by the acting player, and binds them under the
    /// effect's decision id for the move that brings them in (CR 400.11:
    /// they are no game objects until then). They are cards, never tokens.
    /// A named card comes from the card definition source; a duplicate keeps
    /// the copiable values of its object (CR 707.2) and nothing else (no
    /// counters, no status); a spellbook card is selected at random or
    /// chosen by the acting player among the offered cards of the spellbook
    /// only. An absent catalog card or spellbook is an explicit error.
    fn conjure_cards(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let decision_id = effect["id"]
            .as_str()
            .ok_or_else(|| EngineError::new("conjured cards need a binding id"))?
            .to_string();
        // A player who left the game conjures nothing (CR 800.4a).
        let Some(player_id) = self.resolve_player(&effect["player"], stack_object, bindings) else {
            decisions.insert(decision_id, Value::Array(Vec::new()));
            return Ok(());
        };
        let count = self
            .checked_runtime_numeric_expression(
                &effect["count"],
                stack_object,
                bindings,
                decisions,
                "conjureCards.count",
            )?
            .max(0) as usize;
        let source = &effect["source"];
        let mut definitions = Vec::new();
        match value_kind(source) {
            Some("namedCard") => {
                let name = source["name"].as_str().unwrap_or_default();
                let definition = self.conjured_named_definition(name)?;
                definitions.extend((0..count).map(|_| definition.clone()));
            }
            Some("duplicate") => {
                let objects = self
                    .resolve_runtime_object_ids_for_effect(
                        &source["objects"],
                        stack_object,
                        bindings,
                        decisions,
                    )?
                    .unwrap_or_default();
                for object_id in objects {
                    // An object that no longer exists anywhere is not
                    // duplicated (CR 608.2b).
                    let Some(definition) = self.duplicated_definition(&object_id, stack_object)
                    else {
                        continue;
                    };
                    definitions.extend((0..count).map(|_| definition.clone()));
                }
            }
            Some("spellbook") => {
                let names = self.spellbook_names(source, stack_object)?;
                for _ in 0..count {
                    let name = match value_kind(&source["selection"]) {
                        Some("random") => match self.impose_random_selection(
                            provider,
                            &player_id,
                            "randomSpellbookCard",
                            &names,
                            1,
                            crate::engine::chance::ChanceIdentity::Value,
                        )? {
                            Some(imposed) => imposed.into_iter().next(),
                            None => names.choose(&mut self.rng).cloned(),
                        },
                        _ => {
                            let mut offered = names.clone();
                            if let Some(limit) = source["selection"]["offered"].as_u64() {
                                // The offered cards are distinct cards of the
                                // spellbook, revealed at random.
                                offered.shuffle(&mut self.rng);
                                offered.truncate(limit as usize);
                            }
                            self.choose_spellbook_card(
                                &decision_id,
                                &player_id,
                                stack_object,
                                offered,
                                provider,
                            )?
                        }
                    };
                    let Some(name) = name else {
                        break;
                    };
                    definitions.push(self.conjured_named_definition(&name)?);
                }
            }
            _ => return Err(EngineError::new("unsupported conjured card source")),
        }
        let player_index = self.player_index(&player_id)?;
        let mut created = Vec::with_capacity(definitions.len());
        for definition in definitions {
            self.copy_sequence += 1;
            let instance_id = format!(
                "{}:conjured:{}:{}",
                player_id, self.copy_sequence, definition.id
            );
            let name = definition.name.clone();
            self.state.players[player_index]
                .sideboard
                .push(CardInstance {
                    instance_id: instance_id.clone(),
                    printed_definition: None,
                    definition: definition.into(),
                    owner: player_id.clone(),
                    controller: player_id.clone(),
                    tapped: false,
                    summoning_sick: false,
                    damage_marked: 0,
                    power_modifier: 0,
                    toughness_modifier: 0,
                    counters: BTreeMap::new(),
                    flags: BTreeMap::from([("conjured".to_string(), true)]),
                    battle_protector: None,
                    attached_to: None,
                });
            self.record_event(
                "cardConjured",
                Some(player_id.clone()),
                Some(instance_id.clone()),
                json!({ "name": name, "zone": "outsideGame" }),
            );
            created.push(Value::String(instance_id));
        }
        let conjured = created.len();
        decisions.insert(decision_id, Value::Array(created));
        for _ in 0..conjured {
            self.enqueue_conjured_triggers(&player_id);
        }
        Ok(())
    }

    /// The catalog card a conjure names, compiled by the card definition
    /// source; an unknown name is an explicit error, never a placeholder.
    fn conjured_named_definition(&self, name: &str) -> Result<CardDefinition, EngineError> {
        self.card_source
            .compile_named_card_definition(name)
            .map_err(EngineError::new)?
            .ok_or_else(|| {
                EngineError::new(format!("conjured card is absent from the catalog: {name}"))
            })
    }

    /// The copiable values of the object a duplicate copies (CR 707.2),
    /// wherever it is: a permanent, a card in another zone, or a spell. The
    /// duplicate is a card even when the object is a token (a conjured card
    /// is never a token), and keeps nothing but the copiable values.
    fn duplicated_definition(
        &self,
        object_id: &str,
        stack_object: &StackObject,
    ) -> Option<CardDefinition> {
        let card = self
            .permanent_position(object_id)
            .map(|(player_index, card_index)| {
                &self.state.players[player_index].battlefield[card_index]
            })
            .or_else(|| self.card_outside_battlefield(object_id))
            .or_else(|| {
                self.state
                    .stack
                    .iter()
                    .map(|object| &object.card)
                    .find(|card| card.instance_id == object_id)
            })
            .or_else(|| {
                (stack_object.card.instance_id == object_id).then_some(&stack_object.card)
            })?;
        let mut definition = Self::copiable_values(card);
        definition.is_token = false;
        definition.is_game_piece = false;
        definition.is_sideboard = false;
        Some(definition)
    }

    /// The card names of the spellbook a creation reads: the spellbook of the
    /// ability's own card, or a spellbook named by itself. An absent
    /// spellbook is an explicit error.
    fn spellbook_names(
        &self,
        source: &Value,
        stack_object: &StackObject,
    ) -> Result<Vec<String>, EngineError> {
        let book = match value_kind(&source["book"]) {
            Some("self") => stack_object.card.definition.name.clone(),
            _ => source["book"]["name"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        };
        self.card_source
            .spellbook_card_names(&book)
            .map_err(EngineError::new)?
            .filter(|names| !names.is_empty())
            .ok_or_else(|| {
                EngineError::new(format!(
                    "the spellbook of {book} is absent from the card catalog"
                ))
            })
    }

    /// The acting player chooses one of the offered spellbook cards (a
    /// draft offers three at random; `of your choice` offers them all). The
    /// choice is validated against the offered names: no other card can be
    /// conjured this way.
    fn choose_spellbook_card(
        &mut self,
        decision_id: &str,
        player_id: &str,
        source: &StackObject,
        offered: Vec<String>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<Option<String>, EngineError> {
        if offered.is_empty() {
            return Ok(None);
        }
        let choice_id = format!("{decision_id}{}", decisions::OFFERED_ONLY);
        let options = offered
            .iter()
            .enumerate()
            .map(|(index, name)| LegalAction {
                id: format!("resolve:{}:{choice_id}:{index}", source.id),
                kind: ActionKind::ChooseResolution,
                player_id: player_id.to_string(),
                label: format!("Choose {name}"),
                card_instance_id: Some(source.card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(
                    choice_id.clone(),
                    Value::Array(vec![Value::String(name.clone())]),
                )]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let request = EngineDecisionRequest {
            decided_by_player_id: None,
            id: format!("resolution:{}:{choice_id}", source.id),
            kind: DecisionKind::ResolutionChoice,
            player_id: player_id.to_string(),
            source_card: Some(source.card.clone()),
            source_card_instance_id: Some(source.card.instance_id.clone()),
            choice: Some(DecisionChoice::CardNameSelection {
                decision_id: choice_id.clone(),
                suggestions: offered.clone(),
                prompt: "Choose one of the offered spellbook cards.".to_string(),
            }),
            options,
        };
        let selected =
            provider.choose_card_name(&self.state, &self.state.addressed_request(&request))?;
        let selected = selected.trim();
        let name = offered
            .iter()
            .find(|name| name.as_str() == selected)
            .cloned()
            .ok_or_else(|| {
                EngineError::new(format!(
                    "{selected} is not one of the offered spellbook cards"
                ))
            })?;
        self.record_event(
            "resolutionChoiceMade",
            Some(player_id.to_string()),
            Some(source.card.instance_id.clone()),
            json!({
                "decisionId": choice_id,
                "offered": offered,
                "selected": [name.clone()],
                "stackId": source.id,
            }),
        );
        Ok(Some(name))
    }
}

#[cfg(test)]
#[path = "tokens_copies_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "conjure_tests.rs"]
mod conjure_tests;
