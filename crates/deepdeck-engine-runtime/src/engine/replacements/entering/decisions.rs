//! Decisions an entry replacement asks for before it applies.

use super::super::super::*;

impl GameEngine {
    /// The one `permanentsEnterAsCopy` source an entering object copies
    /// (CR 616.1c, 707.9). Several applicable sources are a choice of the
    /// affected object's controller (CR 616.1): each source is one option.
    pub(super) fn choose_entry_copy_source(
        &mut self,
        card: &CardInstance,
        provider: &mut dyn DecisionProvider,
        mut sources: Vec<CardInstance>,
    ) -> Result<Option<CardInstance>, EngineError> {
        if sources.len() <= 1 {
            return Ok(sources.pop());
        }
        let options = sources
            .iter()
            .enumerate()
            .map(|(index, source)| LegalAction {
                id: format!("choose:enterAsCopy:{index}"),
                kind: ActionKind::ChooseResolution,
                player_id: card.controller.clone(),
                label: format!("Enter as a copy using {}", source.definition.name),
                card_instance_id: Some(source.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::new(),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("replacement:{}:enterAsCopy", card.instance_id),
                kind: DecisionKind::ReplacementChoice,
                player_id: card.controller.clone(),
                source_card: Some(card.clone()),
                source_card_instance_id: Some(card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        let chosen = choice
            .card_instance_id
            .ok_or_else(|| EngineError::new("an entry copy choice names its source"))?;
        sources
            .into_iter()
            .find(|source| source.instance_id == chosen)
            .map(Some)
            .ok_or_else(|| EngineError::new("the chosen entry copy source applies"))
    }

    /// Asks whether to behold, and which card.
    pub(super) fn choose_behold_entry_decision(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        decision: &Value,
        decision_id: &str,
        decisions: &mut BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let player_index = self.player_index(&card.controller)?;
        let candidates = self.state.players[player_index]
            .battlefield
            .iter()
            .chain(self.state.players[player_index].hand.iter())
            .filter(|candidate| matches_card_filter(&candidate.definition, &decision["where"]))
            .map(|candidate| candidate.instance_id.clone())
            .collect::<Vec<_>>();
        let options = std::iter::once(None)
            .chain(candidates.into_iter().map(Some))
            .enumerate()
            .map(|(index, instance_id)| LegalAction {
                id: format!("choose:{decision_id}:{index}"),
                kind: if instance_id.is_some() {
                    ActionKind::ChooseResolution
                } else {
                    ActionKind::DeclinePayment
                },
                player_id: card.controller.clone(),
                label: instance_id
                    .as_ref()
                    .map(|id| format!("Behold {}", self.card_name_for_instance(id)))
                    .unwrap_or_else(|| "Decline to behold".to_string()),
                card_instance_id: instance_id.clone(),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(
                    decision_id.to_string(),
                    Value::Array(instance_id.into_iter().map(Value::String).collect()),
                )]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("replacement:{}:{decision_id}", card.instance_id),
                kind: DecisionKind::ReplacementChoice,
                player_id: card.controller.clone(),
                source_card: Some(card.clone()),
                source_card_instance_id: Some(card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        let selected = choice
            .decisions
            .get(decision_id)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        decisions.insert(decision_id.to_string(), Value::Array(selected));
        Ok(())
    }

    /// Asks for a card the replacement uses or reveals.
    pub(super) fn choose_card_entry_decision(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        decision: &Value,
        decision_id: &str,
        decisions: &mut BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let reveal = value_kind(decision) == Some("chooseRevealCard");
        let player_index = self.player_index(&card.controller)?;
        let candidates = self.state.players[player_index]
            .hand
            .iter()
            .filter(|candidate| matches_card_filter(&candidate.definition, &decision["where"]))
            .map(|candidate| candidate.instance_id.clone())
            .collect::<Vec<_>>();
        let mut selections = vec![Vec::new()];
        selections.extend(candidates.into_iter().map(|instance_id| vec![instance_id]));
        let options = selections
            .into_iter()
            .enumerate()
            .map(|(index, selection)| LegalAction {
                id: format!("choose:{decision_id}:{index}"),
                kind: if selection.is_empty() {
                    ActionKind::DeclinePayment
                } else {
                    ActionKind::ChooseResolution
                },
                player_id: card.controller.clone(),
                label: selection
                    .first()
                    .map(|instance_id| {
                        format!(
                            "{} {}",
                            if reveal { "Reveal" } else { "Discard" },
                            self.card_name_for_instance(instance_id)
                        )
                    })
                    .unwrap_or_else(|| {
                        if reveal {
                            "Do not reveal a card".to_string()
                        } else {
                            "Decline discard".to_string()
                        }
                    }),
                card_instance_id: selection.first().cloned(),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(
                    decision_id.to_string(),
                    Value::Array(selection.into_iter().map(Value::String).collect()),
                )]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("replacement:{}:{decision_id}", card.instance_id),
                kind: DecisionKind::ReplacementChoice,
                player_id: card.controller.clone(),
                source_card: Some(card.clone()),
                source_card_instance_id: Some(card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        decisions.insert(
            decision_id.to_string(),
            choice
                .decisions
                .get(decision_id)
                .cloned()
                .unwrap_or_else(|| Value::Array(Vec::new())),
        );
        Ok(())
    }

    /// Asks for untapped lands the replacement uses.
    pub(super) fn choose_untapped_lands_entry_decision(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        decision: &Value,
        decision_id: &str,
        decisions: &mut BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let player_index = self.player_index(&card.controller)?;
        let candidates = self.state.players[player_index]
            .battlefield
            .iter()
            .filter(|permanent| is_land(&permanent.definition) && !permanent.tapped)
            .map(|permanent| permanent.instance_id.clone())
            .collect::<Vec<_>>();
        let minimum = integer_value(&decision["minimum"]).unwrap_or(0).max(0) as usize;
        let maximum = integer_value(&decision["maximum"]).unwrap_or(0).max(0) as usize;
        let maximum = maximum.min(candidates.len());
        let choice = ObjectChoice {
            decision_id: decision_id.to_string(),
            candidates,
            minimum,
            maximum,
            constraints: Vec::new(),
            prompt: "Choose the untapped lands to sacrifice.".to_string(),
        };
        let selections = match choice.sets(SetOrder::MostFirst) {
            ObjectSets::Listed(selections) => selections,
            ObjectSets::Asked => {
                return self.ask_entry_object_set(card, &choice, decisions, provider);
            }
        };
        let options = selections
            .into_iter()
            .enumerate()
            .map(|(index, selection)| LegalAction {
                id: format!("choose:{decision_id}:{index}"),
                kind: ActionKind::ChooseResolution,
                player_id: card.controller.clone(),
                label: if selection.is_empty() {
                    "Do not sacrifice lands".to_string()
                } else {
                    format!("Sacrifice {} untapped lands", selection.len())
                },
                card_instance_id: Some(card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(
                    decision_id.to_string(),
                    Value::Array(selection.into_iter().map(Value::String).collect()),
                )]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("replacement:{}:{decision_id}", card.instance_id),
                kind: DecisionKind::ReplacementChoice,
                player_id: card.controller.clone(),
                source_card: Some(card.clone()),
                source_card_instance_id: Some(card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        decisions.insert(
            decision_id.to_string(),
            choice
                .decisions
                .get(decision_id)
                .cloned()
                .unwrap_or_else(|| Value::Array(Vec::new())),
        );
        Ok(())
    }

    /// Asks for a creature or permanent on the battlefield.
    pub(super) fn choose_battlefield_object_entry_decision(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        decision: &Value,
        decision_id: &str,
        decisions: &mut BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        // `with mana value less than or equal to the amount of mana spent to
        // cast this creature`: the entering object's own cast record, fixed
        // before the replacement applies (CR 601.2h, 614.12).
        let filter = self.entering_source_bound_filter(card, &decision["where"])?;
        let candidates = self
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|permanent| {
                (!decision["controlledByEnteringController"]
                    .as_bool()
                    .unwrap_or(false)
                    || permanent.controller == card.controller)
                    && (value_kind(decision) == Some("chooseBattlefieldCreature")
                        && self.permanent_is_creature(permanent)
                        || value_kind(decision) == Some("chooseBattlefieldPermanent")
                            && self.permanent_state_matches(permanent, &filter))
            })
            .map(|permanent| permanent.instance_id.clone())
            .collect::<Vec<_>>();
        let mut selections = candidates
            .iter()
            .cloned()
            .map(|instance_id| vec![instance_id])
            .collect::<Vec<_>>();
        if decision["optional"].as_bool().unwrap_or(false) {
            selections.insert(0, Vec::new());
        }
        let options = selections
            .into_iter()
            .enumerate()
            .map(|(index, selection)| LegalAction {
                id: format!("choose:{decision_id}:{index}"),
                kind: ActionKind::ChooseResolution,
                player_id: card.controller.clone(),
                label: selection
                    .first()
                    .and_then(|instance_id| {
                        self.permanent_position(instance_id)
                            .map(|(player_index, card_index)| {
                                format!(
                                    "Copy {}",
                                    self.state.players[player_index].battlefield[card_index]
                                        .definition
                                        .name
                                )
                            })
                    })
                    .unwrap_or_else(|| "Do not copy a permanent".to_string()),
                card_instance_id: Some(card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(
                    decision_id.to_string(),
                    Value::Array(selection.into_iter().map(Value::String).collect()),
                )]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("replacement:{}:{decision_id}", card.instance_id),
                kind: DecisionKind::ReplacementChoice,
                player_id: card.controller.clone(),
                source_card: Some(card.clone()),
                source_card_instance_id: Some(card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        decisions.insert(
            decision_id.to_string(),
            choice
                .decisions
                .get(decision_id)
                .cloned()
                .unwrap_or_else(|| Value::Array(Vec::new())),
        );
        Ok(())
    }

    /// Asks for a card in a graveyard.
    pub(super) fn choose_graveyard_card_entry_decision(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        decision: &Value,
        decision_id: &str,
        decisions: &mut BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        // `in your graveyard` reads the entering controller's graveyard only
        // (CR 404.1); a zone-history atom of the filter (`that was put there
        // from the battlefield this turn`) is bound per card instance.
        let controller_only = decision["graveyardOf"].as_str() == Some("enteringController");
        let candidates = self
            .state
            .players
            .iter()
            .filter(|player| !controller_only || player.id == card.controller)
            .flat_map(|player| player.graveyard.iter())
            .filter(|candidate| {
                let filter =
                    self.bind_card_history_leaves(&candidate.instance_id, &decision["where"]);
                matches_card_filter(&candidate.definition, &filter)
            })
            .map(|candidate| candidate.instance_id.clone())
            .collect::<Vec<_>>();
        let mut selections = candidates
            .iter()
            .cloned()
            .map(|instance_id| vec![instance_id])
            .collect::<Vec<_>>();
        if decision["optional"].as_bool().unwrap_or(false) {
            selections.insert(0, Vec::new());
        }
        let options = selections
            .into_iter()
            .enumerate()
            .map(|(index, selection)| LegalAction {
                id: format!("choose:{decision_id}:{index}"),
                kind: ActionKind::ChooseResolution,
                player_id: card.controller.clone(),
                label: selection
                    .first()
                    .and_then(|instance_id| self.card_outside_battlefield(instance_id))
                    .map(|candidate| format!("Copy {}", candidate.definition.name))
                    .unwrap_or_else(|| "Do not copy a graveyard card".to_string()),
                card_instance_id: Some(card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(
                    decision_id.to_string(),
                    Value::Array(selection.into_iter().map(Value::String).collect()),
                )]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("replacement:{}:{decision_id}", card.instance_id),
                kind: DecisionKind::ReplacementChoice,
                player_id: card.controller.clone(),
                source_card: Some(card.clone()),
                source_card_instance_id: Some(card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        decisions.insert(
            decision_id.to_string(),
            choice
                .decisions
                .get(decision_id)
                .cloned()
                .unwrap_or_else(|| Value::Array(Vec::new())),
        );
        Ok(())
    }

    /// Asks whether an optional replacement applies.
    pub(super) fn choose_whether_entry_decision(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        decision_id: &str,
        decisions: &mut BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let options = [true, false]
            .into_iter()
            .map(|applies| LegalAction {
                id: format!("choose:{decision_id}:{applies}"),
                kind: ActionKind::ChooseResolution,
                player_id: card.controller.clone(),
                label: if applies { "Apply" } else { "Decline" }.to_string(),
                card_instance_id: Some(card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(decision_id.to_string(), Value::Bool(applies))]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("replacement:{}:{decision_id}", card.instance_id),
                kind: DecisionKind::ReplacementChoice,
                player_id: card.controller.clone(),
                source_card: Some(card.clone()),
                source_card_instance_id: Some(card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        let applies = choice
            .decisions
            .get(decision_id)
            .and_then(Value::as_bool)
            .ok_or_else(|| EngineError::new("optional replacement choice is missing"))?;
        decisions.insert(decision_id.to_string(), Value::Bool(applies));
        Ok(())
    }

    /// Asks for one of the replacement's options.
    pub(super) fn choose_option_entry_decision(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        decision: &Value,
        decision_id: &str,
        decisions: &mut BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let options = decision["options"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|option| LegalAction {
                id: format!("choose:{decision_id}:{}", option.to_ascii_lowercase()),
                kind: ActionKind::ChooseResolution,
                player_id: card.controller.clone(),
                label: format!("Choose {option}"),
                card_instance_id: Some(card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(
                    decision_id.to_string(),
                    Value::String(option.to_string()),
                )]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("replacement:{}:{decision_id}", card.instance_id),
                kind: DecisionKind::ReplacementChoice,
                player_id: card.controller.clone(),
                source_card: Some(card.clone()),
                source_card_instance_id: Some(card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        let selected = choice
            .decisions
            .get(decision_id)
            .cloned()
            .ok_or_else(|| EngineError::new("replacement option choice is missing"))?;
        decisions.insert(decision_id.to_string(), selected);
        Ok(())
    }

    /// Asks for a color.
    pub(super) fn choose_color_entry_decision(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        decision: &Value,
        decision_id: &str,
        decisions: &mut BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let options = decision["options"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|color| LegalAction {
                id: format!("choose:{decision_id}:{}", color.to_ascii_lowercase()),
                kind: ActionKind::ChooseResolution,
                player_id: card.controller.clone(),
                label: format!("Choose {color}"),
                card_instance_id: Some(card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(
                    decision_id.to_string(),
                    Value::String(color.to_string()),
                )]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("replacement:{}:{decision_id}", card.instance_id),
                kind: DecisionKind::ReplacementChoice,
                player_id: card.controller.clone(),
                source_card: Some(card.clone()),
                source_card_instance_id: Some(card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        let chosen_color = choice
            .decisions
            .get(decision_id)
            .cloned()
            .ok_or_else(|| EngineError::new("color choice is missing"))?;
        decisions.insert(decision_id.to_string(), chosen_color);
        Ok(())
    }

    /// Asks for a basic land type.
    pub(super) fn choose_basic_land_type_entry_decision(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        decision: &Value,
        decision_id: &str,
        decisions: &mut BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let options = decision["options"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|land_type| LegalAction {
                id: format!("choose:{decision_id}:{}", land_type.to_ascii_lowercase()),
                kind: ActionKind::ChooseResolution,
                player_id: card.controller.clone(),
                label: format!("Choose {land_type}"),
                card_instance_id: Some(card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(
                    decision_id.to_string(),
                    Value::String(land_type.to_string()),
                )]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("replacement:{}:{decision_id}", card.instance_id),
                kind: DecisionKind::ReplacementChoice,
                player_id: card.controller.clone(),
                source_card: Some(card.clone()),
                source_card_instance_id: Some(card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        let chosen_type = choice
            .decisions
            .get(decision_id)
            .cloned()
            .ok_or_else(|| EngineError::new("basic land type choice is missing"))?;
        decisions.insert(decision_id.to_string(), chosen_type);
        Ok(())
    }

    /// Asks for a card name.
    pub(super) fn choose_card_name_entry_decision(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        decision: &Value,
        decision_id: &str,
        decisions: &mut BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        if decision["lookAtOpponentHand"].as_bool() == Some(true)
            && let Some(opponent_id) = self
                .state
                .players
                .iter()
                .find(|player| player.id != card.controller && !player.has_lost)
                .map(|player| player.id.clone())
        {
            self.remember_looked_at_hand(&opponent_id, &card.controller);
        }
        let suggestions = self.visible_card_name_suggestions(
            &card.controller,
            &decision["where"],
            &card.definition.name,
        );
        let options = suggestions
            .iter()
            .enumerate()
            .map(|(index, name)| LegalAction {
                id: format!("choose:{decision_id}:name:{index}"),
                kind: ActionKind::ChooseResolution,
                player_id: card.controller.clone(),
                label: format!("Choose {name}"),
                card_instance_id: Some(card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(
                    decision_id.to_string(),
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
            id: format!("replacement:{}:{decision_id}", card.instance_id),
            kind: DecisionKind::ReplacementChoice,
            player_id: card.controller.clone(),
            source_card: Some(card.clone()),
            source_card_instance_id: Some(card.instance_id.clone()),
            choice: Some(DecisionChoice::CardNameSelection {
                decision_id: decision_id.to_string(),
                suggestions,
                prompt: "Choose a card name.".to_string(),
            }),
            options,
        };
        self.check_quantity_failure()?;
        let chosen_name =
            provider.choose_card_name(&self.state, &self.state.addressed_request(&request))?;
        let chosen_name = chosen_name.trim();
        if chosen_name.is_empty()
            || chosen_name.chars().count() > 256
            || chosen_name.chars().any(char::is_control)
        {
            return Err(EngineError::new(
                "card name must contain 1 to 256 printable characters",
            ));
        }
        decisions.insert(
            decision_id.to_string(),
            Value::String(chosen_name.to_string()),
        );
        Ok(())
    }

    /// Asks for a card type.
    pub(super) fn choose_card_type_entry_decision(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        decision: &Value,
        decision_id: &str,
        decisions: &mut BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let options = decision["options"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|card_type| LegalAction {
                id: format!("choose:{decision_id}:{}", card_type.to_ascii_lowercase()),
                kind: ActionKind::ChooseResolution,
                player_id: card.controller.clone(),
                label: format!("Choose {card_type}"),
                card_instance_id: Some(card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(
                    decision_id.to_string(),
                    Value::String(card_type.to_string()),
                )]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("replacement:{}:{decision_id}", card.instance_id),
                kind: DecisionKind::ReplacementChoice,
                player_id: card.controller.clone(),
                source_card: Some(card.clone()),
                source_card_instance_id: Some(card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        let chosen_type = choice
            .decisions
            .get(decision_id)
            .cloned()
            .ok_or_else(|| EngineError::new("card type choice is missing"))?;
        decisions.insert(decision_id.to_string(), chosen_type);
        Ok(())
    }

    /// Asks for an opponent whose hand the replacement reveals.
    pub(super) fn choose_opponent_hand_entry_decision(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        decision_id: &str,
        decisions: &mut BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let opponents = self
            .state
            .players
            .iter()
            .filter(|player| player.id != card.controller && !player.has_lost)
            .map(|player| player.id.clone())
            .collect::<Vec<_>>();
        let options = opponents
            .iter()
            .map(|opponent_id| LegalAction {
                id: format!("choose:{decision_id}:{opponent_id}"),
                kind: ActionKind::ChooseResolution,
                player_id: card.controller.clone(),
                label: format!("Look at {opponent_id}'s hand"),
                card_instance_id: Some(card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(
                    decision_id.to_string(),
                    Value::String(opponent_id.clone()),
                )]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("replacement:{}:{decision_id}", card.instance_id),
                kind: DecisionKind::ReplacementChoice,
                player_id: card.controller.clone(),
                source_card: Some(card.clone()),
                source_card_instance_id: Some(card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        if let Some(opponent_id) = choice.decisions.get(decision_id).and_then(Value::as_str) {
            self.remember_looked_at_hand(opponent_id, &card.controller);
            decisions.insert(
                decision_id.to_string(),
                Value::String(opponent_id.to_string()),
            );
        }
        Ok(())
    }

    /// Asks for a creature type.
    pub(super) fn choose_creature_type_entry_decision(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        decision: &Value,
        decision_id: &str,
        decisions: &mut BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let creature_types = nominal_choices::creature_type_options(decision.get("options"))?;
        let options = creature_types
            .into_iter()
            .map(|creature_type| LegalAction {
                id: format!(
                    "choose:{decision_id}:{}",
                    creature_type.to_ascii_lowercase()
                ),
                kind: ActionKind::ChooseResolution,
                player_id: card.controller.clone(),
                label: format!("Choose {creature_type}"),
                card_instance_id: Some(card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([(
                    decision_id.to_string(),
                    Value::String(creature_type),
                )]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            })
            .collect::<Vec<_>>();
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("replacement:{}:{decision_id}", card.instance_id),
                kind: DecisionKind::ReplacementChoice,
                player_id: card.controller.clone(),
                source_card: Some(card.clone()),
                source_card_instance_id: Some(card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        let chosen_type = choice
            .decisions
            .get(decision_id)
            .cloned()
            .ok_or_else(|| EngineError::new("creature type choice is missing"))?;
        decisions.insert(decision_id.to_string(), chosen_type);
        Ok(())
    }

    /// Asks whether to pay the replacement's life cost.
    pub(super) fn choose_whether_to_pay_entry_decision(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        decision: &Value,
        decision_id: &str,
        decisions: &mut BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let amount = integer_value(&decision["cost"]["amount"]).unwrap_or(0);
        let controller_index = self.player_index(&card.controller)?;
        let can_pay = self.state.players[controller_index].life >= amount;
        let mut options = vec![LegalAction {
            id: format!("decline:{decision_id}"),
            kind: ActionKind::DeclinePayment,
            player_id: card.controller.clone(),
            label: "Decline payment".to_string(),
            card_instance_id: Some(card.instance_id.clone()),
            payment_sources: Vec::new(),
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
            target_order: Vec::new(),
            attacker_id: None,
            blocker_id: None,
        }];
        if can_pay {
            options.push(LegalAction {
                id: format!("pay:{decision_id}"),
                kind: ActionKind::PayLife,
                player_id: card.controller.clone(),
                label: format!("Pay {amount} life"),
                card_instance_id: Some(card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::new(),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            });
        }
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("replacement:{}:{decision_id}", card.instance_id),
                kind: DecisionKind::ReplacementChoice,
                player_id: card.controller.clone(),
                source_card: Some(card.clone()),
                source_card_instance_id: Some(card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        let paid = choice.kind == ActionKind::PayLife;
        if paid {
            self.pay_life(
                controller_index,
                amount,
                Some(card.instance_id.as_str()),
                "entersBattlefield",
            );
            self.record_event(
                "lifePaid",
                Some(card.controller.clone()),
                Some(card.instance_id.clone()),
                json!({ "amount": amount }),
            );
        }
        decisions.insert(decision_id.to_string(), Value::Bool(paid));
        Ok(())
    }

    /// `[you may] COST instead` (CR 614.1c, 614.12, 118.3): the entering
    /// object's controller pays the shared resolution cost and the rule's
    /// operations read whether it was paid. A mandatory cost is paid when it
    /// can be; an optional one also offers to decline. The entering object
    /// is the payment's source; it is on no battlefield, so no permanent
    /// cost can name it.
    pub(super) fn pay_entry_cost_decision(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        decision: &Value,
        decision_id: &str,
        decisions: &mut BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let program = crate::engine::resolution_costs::CostProgram::decode(&decision["cost"])?;
        let source = StackObject {
            id: format!("entryReplacement:{}:{decision_id}", card.instance_id),
            controller: card.controller.clone(),
            card: card.clone(),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: Some("replacementEffect".to_string()),
            ability_rule: None,
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
        };
        let bindings: BTreeMap<String, RuntimeBinding> = BTreeMap::new();
        let payer = card.controller.clone();
        let paid = if decision["optional"].as_bool() == Some(true) {
            let prepared = self
                .prepare_resolution_cost_payment(&payer, program, &source, &bindings, decisions)?;
            self.choose_and_commit_resolution_payment(
                prepared,
                Some(decision_id),
                &source,
                provider,
            )?
            .paid()
        } else {
            self.pay_resolution_cost_if_able(
                &payer, program, &source, &bindings, decisions, provider,
            )?
        };
        decisions.insert(decision_id.to_string(), Value::Bool(paid));
        Ok(())
    }
}
