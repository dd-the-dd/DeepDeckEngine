//! Replacement effects for permanents entering the battlefield.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn apply_enter_replacements(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        self.apply_enter_replacements_with_decisions(card, provider, &BTreeMap::new())
    }

    pub(in crate::engine) fn apply_outer_enter_replacements_with_decisions(
        &mut self,
        card: &mut CardInstance,
        provider: &mut dyn DecisionProvider,
        initial_decisions: &BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let prepared_initial_decisions = nominal_choices::prepare_entry_creature_type_bindings(
            &card.definition,
            initial_decisions,
        )?;
        let initial_decisions = prepared_initial_decisions.as_ref();
        let entering_counter_modifiers = self
            .battlefield_static_modifiers()
            .into_iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("addEnteringCounters")
                    && matches_card_filter(&card.definition, &modifier["objects"]["where"])
                    && self.event_player_reference_matches(
                        &modifier["objects"]["controller"],
                        source,
                        &card.controller,
                    )
                    && (!modifier["objects"]["excludeSource"]
                        .as_bool()
                        .unwrap_or(false)
                        || source.instance_id != card.instance_id)
            })
            .map(|(source, modifier)| (source.clone(), modifier.clone()))
            .collect::<Vec<_>>();
        for (source, modifier) in entering_counter_modifiers {
            let counter = modifier["counter"].as_str().unwrap_or_default();
            let count = self
                .numeric_expression_with_source_and_decisions(
                    &modifier["count"],
                    &source.controller,
                    Some(&source),
                    initial_decisions,
                )
                .unwrap_or(0)
                .max(0);
            let count = count;
            if !counter.is_empty() && count > 0 {
                *card.counters.entry(counter.to_string()).or_default() += count;
            }
        }
        let venser_counter_count = self
            .battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("venserAdditionalEnteringCounters")
                    && source.controller == card.controller
                    && is_creature(&card.definition)
                    && !card.definition.is_token
                    && !card.flags.get("wasCastFromHand").copied().unwrap_or(false)
            })
            .filter_map(|(_, modifier)| integer_value(&modifier["count"]))
            .sum::<i32>();
        let venser_counter_count = venser_counter_count;
        if venser_counter_count > 0 {
            *card.counters.entry("+1/+1".to_string()).or_default() += venser_counter_count;
        }
        if self
            .battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some("permanentsEnterTapped")
                    && matches_card_filter(&card.definition, &modifier["objects"]["where"])
                    && (modifier["objects"]["controller"].is_null()
                        || self.event_player_reference_matches(
                            &modifier["objects"]["controller"],
                            source,
                            &card.controller,
                        ))
            })
        {
            card.tapped = true;
        }
        if is_land(&card.definition)
            && !card.definition.type_line.starts_with("Basic ")
            && self
                .battlefield_static_modifiers()
                .iter()
                .any(|(_, modifier)| value_kind(modifier) == Some("nonbasicLandsEnterTapped"))
        {
            card.tapped = true;
        }
        let replacement_rules = card
            .definition
            .printed_rules()
            .iter()
            .filter(|rule| replacement_rule_supported(rule))
            .cloned()
            .collect::<Vec<_>>();
        for rule in replacement_rules {
            let mut decisions = initial_decisions.clone();
            for decision in rule["decisions"].as_array().into_iter().flatten() {
                let decision_id = decision["id"].as_str().unwrap_or("replacementChoice");
                if decisions.contains_key(decision_id) {
                    continue;
                }
                if value_kind(decision) == Some("chooseBehold") {
                    let player_index = self.player_index(&card.controller)?;
                    let candidates = self.state.players[player_index]
                        .battlefield
                        .iter()
                        .chain(self.state.players[player_index].hand.iter())
                        .filter(|candidate| {
                            matches_card_filter(&candidate.definition, &decision["where"])
                        })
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
                    continue;
                }
                if matches!(
                    value_kind(decision),
                    Some("chooseCardForReplacement" | "chooseRevealCard")
                ) {
                    let reveal = value_kind(decision) == Some("chooseRevealCard");
                    let player_index = self.player_index(&card.controller)?;
                    let candidates = self.state.players[player_index]
                        .hand
                        .iter()
                        .filter(|candidate| {
                            matches_card_filter(&candidate.definition, &decision["where"])
                        })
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
                    continue;
                }
                if value_kind(decision) == Some("chooseUntappedLands") {
                    let player_index = self.player_index(&card.controller)?;
                    let candidates = self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|permanent| is_land(&permanent.definition) && !permanent.tapped)
                        .map(|permanent| permanent.instance_id.clone())
                        .collect::<Vec<_>>();
                    let minimum = integer_value(&decision["minimum"]).unwrap_or(0).max(0) as usize;
                    let maximum = integer_value(&decision["maximum"]).unwrap_or(0).max(0) as usize;
                    let mut selections = Vec::new();
                    for count in (minimum..=maximum.min(candidates.len())).rev() {
                        selections.extend(Self::resolution_selections(
                            &candidates,
                            count,
                            MAX_DECLARATION_OPTIONS.saturating_sub(selections.len()),
                        ));
                    }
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
                    continue;
                }
                if matches!(
                    value_kind(decision),
                    Some("chooseBattlefieldCreature" | "chooseBattlefieldPermanent")
                ) {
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
                                        && self
                                            .permanent_state_matches(permanent, &decision["where"]))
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
                                    self.permanent_position(instance_id).map(
                                        |(player_index, card_index)| {
                                            format!(
                                                "Copy {}",
                                                self.state.players[player_index].battlefield
                                                    [card_index]
                                                    .definition
                                                    .name
                                            )
                                        },
                                    )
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
                    continue;
                }
                if value_kind(decision) == Some("chooseGraveyardCard") {
                    let candidates = self
                        .state
                        .players
                        .iter()
                        .flat_map(|player| player.graveyard.iter())
                        .filter(|candidate| {
                            matches_card_filter(&candidate.definition, &decision["where"])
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
                    continue;
                }
                // CR 614.1c `you may have`: whether the optional
                // replacement applies; the rule's condition reads it.
                if value_kind(decision) == Some("chooseWhether") {
                    let options = [true, false]
                        .into_iter()
                        .map(|applies| LegalAction {
                            id: format!("choose:{decision_id}:{applies}"),
                            kind: ActionKind::ChooseResolution,
                            player_id: card.controller.clone(),
                            label: if applies { "Apply" } else { "Decline" }.to_string(),
                            card_instance_id: Some(card.instance_id.clone()),
                            payment_sources: Vec::new(),
                            decisions: BTreeMap::from([(
                                decision_id.to_string(),
                                Value::Bool(applies),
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
                        .ok_or_else(|| {
                            EngineError::new("optional replacement choice is missing")
                        })?;
                    decisions.insert(decision_id.to_string(), Value::Bool(applies));
                    continue;
                }
                if value_kind(decision) == Some("chooseOption") {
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
                            id: format!("replacement:{}:{decision_id}", card.instance_id),
                            kind: DecisionKind::ReplacementChoice,
                            player_id: card.controller.clone(),
                            source_card: Some(card.clone()),
                            source_card_instance_id: Some(card.instance_id.clone()),
                            choice: None,
                            options,
                        },
                    )?;
                    let selected =
                        choice.decisions.get(decision_id).cloned().ok_or_else(|| {
                            EngineError::new("replacement option choice is missing")
                        })?;
                    decisions.insert(decision_id.to_string(), selected);
                    continue;
                }
                if value_kind(decision) == Some("chooseColor") {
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
                    continue;
                }
                if value_kind(decision) == Some("chooseBasicLandType") {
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
                    continue;
                }
                if value_kind(decision) == Some("chooseCardName") {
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
                    let chosen_name = provider.choose_card_name(&self.state, &request)?;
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
                    continue;
                }
                if value_kind(decision) == Some("chooseCardType") {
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
                    continue;
                }
                if value_kind(decision) == Some("chooseOpponentHand") {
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
                            id: format!("replacement:{}:{decision_id}", card.instance_id),
                            kind: DecisionKind::ReplacementChoice,
                            player_id: card.controller.clone(),
                            source_card: Some(card.clone()),
                            source_card_instance_id: Some(card.instance_id.clone()),
                            choice: None,
                            options,
                        },
                    )?;
                    if let Some(opponent_id) =
                        choice.decisions.get(decision_id).and_then(Value::as_str)
                    {
                        self.remember_looked_at_hand(opponent_id, &card.controller);
                        decisions.insert(
                            decision_id.to_string(),
                            Value::String(opponent_id.to_string()),
                        );
                    }
                    continue;
                }
                if value_kind(decision) == Some("chooseCreatureType") {
                    let creature_types =
                        nominal_choices::creature_type_options(decision.get("options"))?;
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
                    continue;
                }
                if value_kind(decision) != Some("chooseWhetherToPay") {
                    continue;
                }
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
                    self.state.players[controller_index].life -= amount;
                    self.record_event(
                        "lifePaid",
                        Some(card.controller.clone()),
                        Some(card.instance_id.clone()),
                        json!({ "amount": amount }),
                    );
                }
                decisions.insert(decision_id.to_string(), Value::Bool(paid));
            }
            if rule.get("condition").is_some()
                && !self
                    .checked_entry_condition_with_source(
                        &rule["condition"],
                        &card.controller,
                        &decisions,
                        card,
                    )
                    .map_err(permanent_presence_query::PresenceQueryError::into_engine_error)?
            {
                continue;
            }
            self.apply_replacement_operations(card, &rule["replacement"], &decisions)?;
        }
        // Granted entry abilities are evaluated after intrinsic copy/type
        // replacements have established the object that would enter.
        self.apply_granted_riot_entry_choices(card, provider)?;
        // CR 702.44a-b: only resolution of a cast permanent supplies its
        // mana-payment decisions. Reanimation and other non-stack entries
        // supply none. X is deliberately not used: repeated colors count once,
        // C not at all. CR 702.44d: each instance works separately.
        let sunburst_instances = card
            .definition
            .printed_rules()
            .iter()
            .filter(|rule| {
                value_kind(rule) == Some("keywordAbility")
                    && value_kind(&rule["ability"]) == Some("sunburst")
            })
            .count();
        if sunburst_instances > 0 {
            let colors = mana_colors_spent_from_cast_decisions(initial_decisions);
            let counter = if has_card_type(&card.definition, "Creature") {
                "+1/+1"
            } else {
                "charge"
            };
            for _ in 0..sunburst_instances {
                if colors > 0 {
                    *card.counters.entry(counter.to_string()).or_default() += colors;
                }
            }
        }
        let graft_counters = card
            .definition
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("keywordAbility"))
            .filter(|rule| value_kind(&rule["ability"]) == Some("graft"))
            .filter_map(|rule| integer_value(&rule["ability"]["count"]))
            .sum::<i32>();
        if graft_counters > 0 {
            let count = graft_counters;
            *card.counters.entry("+1/+1".to_string()).or_default() += count;
        }
        let has_read_ahead = card.definition.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("keywordAbility")
                && value_kind(&rule["ability"]) == Some("readAhead")
        });
        let mut read_ahead_chapter = None;
        if has_read_ahead
            && !card.counters.contains_key("lore")
            && let Some(final_chapter) = saga_final_chapter(&card.definition)
        {
            let options = (1..=final_chapter)
                .map(|chapter| LegalAction {
                    id: format!("readAhead:{}:{chapter}", card.instance_id),
                    kind: ActionKind::ChooseResolution,
                    player_id: card.controller.clone(),
                    label: format!("Start on chapter {chapter}"),
                    card_instance_id: Some(card.instance_id.clone()),
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::from([(
                        "readAheadChapter".to_string(),
                        Value::from(chapter),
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
                    id: format!("readAhead:{}", card.instance_id),
                    kind: DecisionKind::ReplacementChoice,
                    player_id: card.controller.clone(),
                    source_card: Some(card.clone()),
                    source_card_instance_id: Some(card.instance_id.clone()),
                    choice: None,
                    options,
                },
            )?;
            let chapter = choice
                .decisions
                .get("readAheadChapter")
                .and_then(Value::as_i64)
                .and_then(|value| i32::try_from(value).ok())
                .filter(|value| (1..=final_chapter).contains(value))
                .ok_or_else(|| EngineError::new("invalid Read ahead chapter choice"))?;
            read_ahead_chapter = Some(chapter);
        }
        if type_line_contains(&card.definition.type_line, "Saga")
            && !card.counters.contains_key("lore")
        {
            self.mark_saga_entry_lore_pending(card, read_ahead_chapter);
        }
        if has_card_type(&card.definition, "Planeswalker")
            && !card.counters.contains_key("loyalty")
            && let Some(starting_loyalty) = card
                .definition
                .printed_rules()
                .iter()
                .filter_map(|rule| integer_value(&rule["startingLoyalty"]))
                .max()
        {
            card.counters
                .insert("loyalty".to_string(), starting_loyalty);
        }
        if card.definition.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("triggeredAbility")
                && value_kind(&rule["condition"]) == Some("sourceNeedsEcho")
        }) {
            card.flags.insert(ECHO_DUE_FLAG.to_string(), true);
        }
        if self
            .battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some("controlledPermanentsEnterUntapped")
                    && matches_card_filter(&card.definition, &modifier["where"])
                    && self.event_player_reference_matches(
                        &modifier["player"],
                        source,
                        &card.controller,
                    )
            })
        {
            card.tapped = false;
        }
        Ok(())
    }
}
