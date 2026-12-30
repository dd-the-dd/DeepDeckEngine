//! Resolution-time decisions: selections, orders, names, targets, objects,
//! players and options.

use super::super::*;

/// How many partial selections the search of legal sets may visit.
const LEGAL_SET_SEARCH_BUDGET: usize = 100_000;

impl GameEngine {
    /// The most cards whose every order is listed (120 options). It limits
    /// the list, never the answer: any order of any number of cards is
    /// accepted.
    pub(in crate::engine) const LISTED_ORDER_CARDS: usize = 5;

    /// Selections of `count` objects that satisfy every stated constraint,
    /// at most `maximum` of them. The constraints guide the enumeration: a
    /// legal set is found even when the first combinations are all illegal
    /// (four copies of one card ahead of the others).
    pub(in crate::engine) fn legal_selections(
        objects: &[String],
        count: usize,
        maximum: usize,
        constraints: &[SelectionConstraint],
    ) -> Vec<Vec<String>> {
        Self::legal_selections_within(objects, count, maximum, constraints).0
    }

    /// `legal_selections`, and whether the search was not cut short by its
    /// budget: what it found below `maximum` is then every legal selection.
    pub(in crate::engine) fn legal_selections_within(
        objects: &[String],
        count: usize,
        maximum: usize,
        constraints: &[SelectionConstraint],
    ) -> (Vec<Vec<String>>, bool) {
        struct Search<'a> {
            objects: &'a [String],
            constraints: &'a [SelectionConstraint],
            maximum: usize,
            budget: usize,
            selected: Vec<String>,
            found: Vec<Vec<String>>,
        }
        fn extend(search: &mut Search<'_>, start: usize, remaining: usize) {
            if remaining == 0 {
                if search
                    .constraints
                    .iter()
                    .all(|constraint| constraint.admits(&search.selected))
                {
                    search.found.push(search.selected.clone());
                }
                return;
            }
            for index in start..=search.objects.len() - remaining {
                if search.found.len() >= search.maximum || search.budget == 0 {
                    return;
                }
                search.budget -= 1;
                search.selected.push(search.objects[index].clone());
                if search
                    .constraints
                    .iter()
                    .all(|constraint| constraint.may_be_completed(&search.selected))
                {
                    extend(search, index + 1, remaining - 1);
                }
                search.selected.pop();
            }
        }
        if constraints.is_empty() {
            return (Self::resolution_selections(objects, count, maximum), true);
        }
        if count > objects.len() || maximum == 0 {
            return (Vec::new(), true);
        }
        let mut search = Search {
            objects,
            constraints,
            maximum,
            budget: LEGAL_SET_SEARCH_BUDGET,
            selected: Vec::with_capacity(count),
            found: Vec::new(),
        };
        extend(&mut search, 0, count);
        (search.found, search.budget > 0)
    }

    /// The legal selections offered for a choice of `minimum` to `maximum`
    /// objects, smallest first, and the minimum that applies. When no set of
    /// the required size is legal, the choice is made as far as possible (CR
    /// 609.3): the largest smaller size the constraints admit. No selection
    /// at all means that nothing can be chosen, not even an empty set.
    pub(in crate::engine) fn offered_selections(
        objects: &[String],
        minimum: usize,
        maximum: usize,
        constraints: &[SelectionConstraint],
    ) -> (Vec<Vec<String>>, usize) {
        const OFFERED: usize = 128;
        let mut values = Vec::new();
        for count in minimum..=maximum {
            let remaining = OFFERED - values.len();
            values.extend(Self::legal_selections(
                objects,
                count,
                remaining,
                constraints,
            ));
            if values.len() >= OFFERED {
                break;
            }
        }
        if values.is_empty() {
            for count in (0..minimum).rev() {
                values = Self::legal_selections(objects, count, OFFERED, constraints);
                if !values.is_empty() {
                    return (values, count);
                }
            }
        }
        (values, minimum)
    }

    pub(in crate::engine) fn resolution_selections(
        objects: &[String],
        count: usize,
        maximum: usize,
    ) -> Vec<Vec<String>> {
        fn choose(
            objects: &[String],
            start: usize,
            remaining: usize,
            selected: &mut Vec<String>,
            selections: &mut Vec<Vec<String>>,
            maximum: usize,
        ) {
            if remaining == 0 {
                selections.push(selected.clone());
                return;
            }
            if objects.len().saturating_sub(start) < remaining || selections.len() >= maximum {
                return;
            }
            let last_start = objects.len() - remaining;
            for index in start..=last_start {
                selected.push(objects[index].clone());
                choose(
                    objects,
                    index + 1,
                    remaining - 1,
                    selected,
                    selections,
                    maximum,
                );
                selected.pop();
                if selections.len() >= maximum {
                    return;
                }
            }
        }

        if count > objects.len() {
            return Vec::new();
        }
        let mut selections = Vec::new();
        choose(objects, 0, count, &mut Vec::new(), &mut selections, maximum);
        selections
    }

    pub(in crate::engine) fn target_selections(
        targets: &[TargetRef],
        count: usize,
        maximum: usize,
    ) -> Vec<Vec<TargetRef>> {
        fn choose(
            targets: &[TargetRef],
            start: usize,
            remaining: usize,
            selected: &mut Vec<TargetRef>,
            selections: &mut Vec<Vec<TargetRef>>,
            maximum: usize,
        ) {
            if remaining == 0 {
                selections.push(selected.clone());
                return;
            }
            if targets.len().saturating_sub(start) < remaining || selections.len() >= maximum {
                return;
            }
            let last_start = targets.len() - remaining;
            for index in start..=last_start {
                selected.push(targets[index].clone());
                choose(
                    targets,
                    index + 1,
                    remaining - 1,
                    selected,
                    selections,
                    maximum,
                );
                selected.pop();
                if selections.len() >= maximum {
                    return;
                }
            }
        }

        if count > targets.len() || maximum == 0 {
            return Vec::new();
        }
        let mut selections = Vec::new();
        choose(targets, 0, count, &mut Vec::new(), &mut selections, maximum);
        selections
    }

    /// The orders offered as options: every one up to `LISTED_ORDER_CARDS`
    /// cards, then only the given order and its reverse, for a player that
    /// can only pick an option.
    pub(in crate::engine) fn resolution_orders(objects: &[String]) -> Vec<Vec<String>> {
        fn permute(
            remaining: &mut Vec<String>,
            selected: &mut Vec<String>,
            orders: &mut Vec<Vec<String>>,
        ) {
            if remaining.is_empty() {
                orders.push(selected.clone());
                return;
            }
            for index in 0..remaining.len() {
                let object = remaining.remove(index);
                selected.push(object.clone());
                permute(remaining, selected, orders);
                selected.pop();
                remaining.insert(index, object);
            }
        }

        if objects.len() > Self::LISTED_ORDER_CARDS {
            return vec![objects.to_vec(), objects.iter().rev().cloned().collect()];
        }
        let mut orders = Vec::new();
        permute(&mut objects.to_vec(), &mut Vec::new(), &mut orders);
        orders
    }

    pub(in crate::engine) fn make_resolution_decision(
        &mut self,
        decision_id: &str,
        player_id: &str,
        source: &StackObject,
        choice: DecisionChoice,
        values: Vec<Vec<String>>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        self.check_quantity_failure()?;
        let Some(first) = values.first() else {
            return Err(EngineError::new(format!(
                "resolution decision {decision_id} has no legal values"
            )));
        };
        // A search of another player's hidden zone is shown to the chooser
        // even when only one selection is legal (none found): looking is
        // part of the search (CR 701.19a).
        let observes_another_players_hand = self.has_resolution_visibility(player_id, &source.id)
            || match &choice {
                DecisionChoice::CardSelection {
                    candidate_card_instance_ids,
                    ..
                } => self.state.players.iter().any(|player| {
                    player.id != player_id
                        && player
                            .hand
                            .iter()
                            .any(|card| candidate_card_instance_ids.contains(&card.instance_id))
                }),
                _ => false,
            };
        let selected = if values.len() == 1 && !observes_another_players_hand {
            first.clone()
        } else {
            let is_card_order = matches!(&choice, DecisionChoice::CardOrder { .. });
            let options = values
                .iter()
                .enumerate()
                .map(|(index, value)| {
                    let card_names = if matches!(&choice, DecisionChoice::OptionSelection { .. }) {
                        value.clone()
                    } else {
                        value
                            .iter()
                            .map(|instance_id| self.card_name_for_instance(instance_id))
                            .collect::<Vec<_>>()
                    };
                    let mut option_decisions = BTreeMap::new();
                    option_decisions.insert(
                        decision_id.to_string(),
                        Value::Array(value.iter().cloned().map(Value::String).collect()),
                    );
                    LegalAction {
                        id: format!("resolve:{}:{decision_id}:{index}", source.id),
                        kind: ActionKind::ChooseResolution,
                        player_id: player_id.to_string(),
                        label: if is_card_order {
                            format!("Order cards: {}", card_names.join(" -> "))
                        } else if card_names.is_empty() {
                            "Choose no cards".to_string()
                        } else {
                            format!("Choose {}", card_names.join(", "))
                        },
                        card_instance_id: Some(source.card.instance_id.clone()),
                        payment_sources: Vec::new(),
                        decisions: option_decisions,
                        targets: BTreeMap::new(),
                        target_order: Vec::new(),
                        attacker_id: None,
                        blocker_id: None,
                    }
                })
                .collect();
            let is_card_choice = matches!(
                &choice,
                DecisionChoice::CardSelection { .. } | DecisionChoice::CardOrder { .. }
            );
            let request = EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("resolution:{}:{decision_id}", source.id),
                kind: DecisionKind::ResolutionChoice,
                player_id: player_id.to_string(),
                source_card: Some(source.card.clone()),
                source_card_instance_id: Some(source.card.instance_id.clone()),
                choice: Some(choice),
                options,
            };
            if is_card_choice {
                if request.options.len() > 1 {
                    self.branching_decision_sequence
                        .set(self.branching_decision_sequence.get().saturating_add(1));
                }
                self.check_quantity_failure()?;
                let selected = provider.choose_card_instance_ids(
                    &self.state,
                    &self.state.addressed_request(&request),
                )?;
                validate_decision_card_instance_ids(&request, &selected)?;
                selected
            } else {
                let choice = self.choose_action(provider, request)?;
                choice
                    .decisions
                    .get(decision_id)
                    .and_then(Value::as_array)
                    .map(|values| {
                        values
                            .iter()
                            .filter_map(Value::as_str)
                            .map(ToOwned::to_owned)
                            .collect()
                    })
                    .ok_or_else(|| {
                        EngineError::new(format!(
                            "resolution decision {decision_id} returned no value"
                        ))
                    })?
            }
        };

        decisions.insert(
            decision_id.to_string(),
            Value::Array(selected.iter().cloned().map(Value::String).collect()),
        );
        self.record_event(
            "resolutionChoiceMade",
            Some(player_id.to_string()),
            Some(source.card.instance_id.clone()),
            json!({
                "decisionId": decision_id,
                "selected": selected,
                "stackId": source.id,
            }),
        );
        Ok(())
    }

    pub(in crate::engine) fn visible_card_name_suggestions(
        &self,
        player_id: &str,
        card_filter: &Value,
        fallback_name: &str,
    ) -> Vec<String> {
        let known_hand_card_ids = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("knownHandCards")
                    && modifier["viewerId"]
                        .as_str()
                        .is_none_or(|viewer_id| viewer_id == player_id)
            })
            .flat_map(|modifier| modifier["cardInstanceIds"].as_array().into_iter().flatten())
            .filter_map(Value::as_str)
            .collect::<BTreeSet<_>>();
        let mut names = self
            .state
            .players
            .iter()
            .flat_map(|player| {
                player
                    .battlefield
                    .iter()
                    // CR 708.5: a face-down permanent's front face only for
                    // its controller or a player who looked at it.
                    .filter(|card| {
                        self.face_down_permanent_visible_to(player_id, &card.instance_id)
                    })
                    .chain(&player.graveyard)
                    // CR 406.3: a face-down exiled card only for a viewer
                    // an effect lets look at it.
                    .chain(
                        player
                            .exile
                            .iter()
                            .filter(|card| self.exiled_card_visible_to(player_id, card)),
                    )
                    .chain(&player.command_zone)
                    .chain(player.hand.iter().filter(|card| {
                        player.id == player_id
                            || known_hand_card_ids.contains(card.instance_id.as_str())
                    }))
            })
            .chain(self.state.stack.iter().map(|object| &object.card))
            .filter(|card| matches_card_filter(&card.definition, card_filter))
            .map(|card| card.definition.name.clone())
            .collect::<BTreeSet<_>>();
        if !fallback_name.trim().is_empty() {
            names.insert(fallback_name.to_string());
        }
        names.into_iter().collect()
    }

    pub(in crate::engine) fn make_card_name_decision(
        &mut self,
        decision_id: &str,
        player_id: &str,
        source: &StackObject,
        card_filter: &Value,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<String, EngineError> {
        let suggestions = self.visible_card_name_suggestions(
            player_id,
            card_filter,
            &source.card.definition.name,
        );
        let options = suggestions
            .iter()
            .enumerate()
            .map(|(index, name)| LegalAction {
                id: format!("resolve:{}:{decision_id}:name:{index}", source.id),
                kind: ActionKind::ChooseResolution,
                player_id: player_id.to_string(),
                label: format!("Choose {name}"),
                card_instance_id: Some(source.card.instance_id.clone()),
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
            id: format!("resolution:{}:{decision_id}", source.id),
            kind: DecisionKind::ResolutionChoice,
            player_id: player_id.to_string(),
            source_card: Some(source.card.clone()),
            source_card_instance_id: Some(source.card.instance_id.clone()),
            choice: Some(DecisionChoice::CardNameSelection {
                decision_id: decision_id.to_string(),
                suggestions,
                prompt: "Choose a card name.".to_string(),
            }),
            options,
        };
        self.check_quantity_failure()?;
        let selected =
            provider.choose_card_name(&self.state, &self.state.addressed_request(&request))?;
        let selected = selected.trim();
        if selected.is_empty()
            || selected.chars().count() > 256
            || selected.chars().any(char::is_control)
        {
            return Err(EngineError::new(
                "card name must contain 1 to 256 printable characters",
            ));
        }
        let selected = selected.to_string();
        decisions.insert(
            decision_id.to_string(),
            Value::Array(vec![Value::String(selected.clone())]),
        );
        self.record_event(
            "resolutionChoiceMade",
            Some(player_id.to_string()),
            Some(source.card.instance_id.clone()),
            json!({
                "decisionId": decision_id,
                "selected": [selected.clone()],
                "stackId": source.id,
            }),
        );
        Ok(selected)
    }

    pub(in crate::engine) fn choose_resolution_target(
        &mut self,
        decision_id: &str,
        candidates: &Value,
        source: &StackObject,
        optional: bool,
        provider: &mut dyn DecisionProvider,
    ) -> Result<Option<TargetRef>, EngineError> {
        let mut targets = self
            .target_candidates(&source.controller, candidates)
            .unwrap_or_default();
        if candidates["excludeSource"].as_bool().unwrap_or(false) {
            targets.retain(|target| {
                !matches!(
                    target,
                    TargetRef::Permanent { instance_id }
                        if instance_id == &source.card.instance_id
                )
            });
        }
        let mut options = Vec::new();
        if optional {
            options.push(LegalAction {
                id: format!("resolve:{}:{decision_id}:decline", source.id),
                kind: ActionKind::ChooseResolution,
                player_id: source.controller.clone(),
                label: "Choose no target".to_string(),
                card_instance_id: Some(source.card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::new(),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            });
        }
        options.extend(targets.into_iter().enumerate().map(|(index, target)| {
            let label = match &target {
                TargetRef::Player { player_id } => player_id.clone(),
                TargetRef::Permanent { instance_id } | TargetRef::Card { instance_id } => {
                    self.card_name_for_instance(instance_id)
                }
                TargetRef::StackObject { stack_id } => self
                    .state
                    .stack
                    .iter()
                    .find(|object| object.id == *stack_id)
                    .map(|object| object.card.definition.name.clone())
                    .unwrap_or_else(|| stack_id.clone()),
            };
            LegalAction {
                id: format!("resolve:{}:{decision_id}:{index}", source.id),
                kind: ActionKind::ChooseResolution,
                player_id: source.controller.clone(),
                label: format!("Choose {label}"),
                card_instance_id: Some(source.card.instance_id.clone()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::new(),
                targets: BTreeMap::from([(decision_id.to_string(), target)]),
                target_order: vec![decision_id.to_string()],
                attacker_id: None,
                blocker_id: None,
            }
        }));
        if options.is_empty() {
            return Ok(None);
        }
        if options.len() == 1 {
            return Ok(options[0].targets.get(decision_id).cloned());
        }
        let choice = self.choose_action(
            provider,
            EngineDecisionRequest {
                decided_by_player_id: None,
                id: format!("resolution:{}:{decision_id}", source.id),
                kind: DecisionKind::ResolutionChoice,
                player_id: source.controller.clone(),
                source_card: Some(source.card.clone()),
                source_card_instance_id: Some(source.card.instance_id.clone()),
                choice: None,
                options,
            },
        )?;
        Ok(choice.targets.get(decision_id).cloned())
    }

    pub(in crate::engine) fn choose_resolution_objects(
        &mut self,
        stack_object: &StackObject,
        provider: &mut dyn DecisionProvider,
        chooser_id: &str,
        decision_name: &str,
        candidates: Vec<String>,
        minimum: usize,
        maximum: usize,
        prompt: &str,
    ) -> Result<Vec<String>, EngineError> {
        let maximum = maximum.min(candidates.len());
        if minimum > maximum {
            return Ok(Vec::new());
        }
        let cardinalities = (minimum..=maximum).rev().collect::<Vec<_>>();
        let mut values = Vec::new();
        for (cardinality_index, count) in cardinalities.iter().enumerate() {
            let reserved_for_smaller_counts =
                cardinalities.len().saturating_sub(cardinality_index + 1);
            let selection_capacity = 128usize
                .saturating_sub(values.len())
                .saturating_sub(reserved_for_smaller_counts)
                .max(1);
            values.extend(Self::resolution_selections(
                &candidates,
                *count,
                selection_capacity,
            ));
            if values.len() >= 128 {
                break;
            }
        }
        values.sort_by_key(Vec::len);
        values.dedup();
        if values.is_empty() {
            return Ok(Vec::new());
        }
        let decision_id = format!(
            "{decision_name}:{}:{}",
            stack_object.id,
            self.state.events.len()
        );
        let mut decisions = BTreeMap::new();
        self.make_resolution_decision(
            &decision_id,
            chooser_id,
            stack_object,
            DecisionChoice::CardSelection {
                decision_id: decision_id.clone(),
                candidate_card_instance_ids: candidates,
                minimum,
                maximum,
                prompt: prompt.to_string(),
                set_constraints: Vec::new(),
            },
            values,
            &mut decisions,
            provider,
        )?;
        Ok(decisions
            .get(&decision_id)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(ToOwned::to_owned)
            .collect())
    }

    pub(in crate::engine) fn choose_resolution_player(
        &mut self,
        stack_object: &StackObject,
        provider: &mut dyn DecisionProvider,
        chooser_id: &str,
        opponents_only: bool,
        optional: bool,
        prompt: &str,
    ) -> Result<Option<String>, EngineError> {
        let candidates = self
            .state
            .players
            .iter()
            .filter(|player| {
                !player.has_lost && (!opponents_only || player.id != stack_object.controller)
            })
            .map(|player| player.id.clone())
            .collect::<Vec<_>>();
        if candidates.is_empty() {
            return Ok(None);
        }
        let decision_id = format!(
            "choosePlayer:{}:{}",
            stack_object.id,
            self.state.events.len()
        );
        let mut values = candidates
            .iter()
            .cloned()
            .map(|candidate| vec![candidate])
            .collect::<Vec<_>>();
        if optional {
            values.insert(0, Vec::new());
        }
        let mut decisions = BTreeMap::new();
        self.make_resolution_decision(
            &decision_id,
            chooser_id,
            stack_object,
            DecisionChoice::OptionSelection {
                decision_id: decision_id.clone(),
                options: candidates,
                prompt: prompt.to_string(),
            },
            values,
            &mut decisions,
            provider,
        )?;
        Ok(decisions
            .get(&decision_id)
            .and_then(Value::as_array)
            .and_then(|values| values.first())
            .and_then(Value::as_str)
            .map(ToOwned::to_owned))
    }

    pub(in crate::engine) fn choose_resolution_option(
        &mut self,
        stack_object: &StackObject,
        provider: &mut dyn DecisionProvider,
        chooser_id: &str,
        options: Vec<String>,
        prompt: &str,
    ) -> Result<Option<String>, EngineError> {
        if options.is_empty() {
            return Ok(None);
        }
        let decision_id = format!(
            "chooseOption:{}:{}",
            stack_object.id,
            self.state.events.len()
        );
        let values = options
            .iter()
            .cloned()
            .map(|option| vec![option])
            .collect::<Vec<_>>();
        let mut decisions = BTreeMap::new();
        self.make_resolution_decision(
            &decision_id,
            chooser_id,
            stack_object,
            DecisionChoice::OptionSelection {
                decision_id: decision_id.clone(),
                options,
                prompt: prompt.to_string(),
            },
            values,
            &mut decisions,
            provider,
        )?;
        Ok(decisions
            .get(&decision_id)
            .and_then(Value::as_array)
            .and_then(|values| values.first())
            .and_then(Value::as_str)
            .map(ToOwned::to_owned))
    }

    pub(in crate::engine) fn choose_creature_type_for_resolution(
        &mut self,
        stack_object: &StackObject,
        provider: &mut dyn DecisionProvider,
        chooser_id: &str,
        prompt: &str,
        explicit_options: Option<&Value>,
    ) -> Result<Option<String>, EngineError> {
        let creature_types = nominal_choices::creature_type_options(explicit_options)?;
        self.choose_resolution_option(
            stack_object,
            provider,
            chooser_id,
            creature_types.into_iter().collect(),
            prompt,
        )
    }

    pub(in crate::engine) fn confirm_resolution_action(
        &mut self,
        stack_object: &StackObject,
        provider: &mut dyn DecisionProvider,
        chooser_id: &str,
        label: &str,
    ) -> Result<bool, EngineError> {
        Ok(self
            .choose_resolution_option(
                stack_object,
                provider,
                chooser_id,
                vec!["Decline".to_string(), label.to_string()],
                label,
            )?
            .as_deref()
            == Some(label))
    }
}
