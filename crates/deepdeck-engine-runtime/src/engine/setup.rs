//! Game setup: opening hands, mulligans and fixed test/training positions.

use super::*;

impl GameEngine {
    /// Lets a player construct its opening hand from a deterministic random
    /// sample of its library. The candidates are published as ordinary legal
    /// actions, so the authoritative engine validates every selected card and
    /// the decision trace remains available to training and analytics.
    pub fn run_opening_hand_selection<P: DecisionProvider>(
        &mut self,
        provider: &mut P,
        player_id: &str,
        requested_pool_size: usize,
    ) -> Result<(), EngineError> {
        self.run_opening_hand_selection_dyn(provider, player_id, requested_pool_size)
    }

    pub fn run_opening_hand_selection_dyn(
        &mut self,
        provider: &mut dyn DecisionProvider,
        player_id: &str,
        requested_pool_size: usize,
    ) -> Result<(), EngineError> {
        let player_index = self.player_index(player_id)?;
        let hand_size = self.opening_hand_size;
        let mut available = {
            let player = &mut self.state.players[player_index];
            std::mem::take(&mut player.library)
                .into_iter()
                .chain(std::mem::take(&mut player.hand))
                .collect::<Vec<_>>()
        };
        if available.len() < hand_size {
            return Err(EngineError::new(format!(
                "opening-hand selection for {player_id} needs {hand_size} cards but only {} are available",
                available.len()
            )));
        }
        if requested_pool_size < hand_size {
            return Err(EngineError::new(format!(
                "opening-hand selection pool for {player_id} must contain at least {hand_size} cards"
            )));
        }
        available.shuffle(&mut self.rng);
        let pool_size = requested_pool_size.min(available.len());
        let mut candidate_ids = available
            .iter()
            .take(pool_size)
            .map(|card| card.instance_id.clone())
            .collect::<Vec<_>>();
        self.state.players[player_index].library = available;
        self.state.game_pieces.push(CardDefinition {
            id: format!("training-anchor-opening-hand-n{requested_pool_size}"),
            name: format!("Anchor Opening Hand — choose 7 from up to {requested_pool_size}"),
            type_line: "Emblem".to_string(),
            is_commander: false,
            is_token: false,
            is_game_piece: true,
            is_sideboard: false,
            mana_cost: String::new(),
            power: None,
            toughness: None,
            rules: Vec::new(),
        });
        self.record_event(
            "openingHandSelectionStarted",
            Some(player_id.to_string()),
            None,
            json!({
                "handSize": hand_size,
                "poolSize": requested_pool_size,
                "availablePoolSize": pool_size,
            }),
        );

        for selected_count in 0..hand_size {
            let options = candidate_ids
                .iter()
                .filter_map(|instance_id| {
                    self.state.players[player_index]
                        .library
                        .iter()
                        .find(|card| card.instance_id == *instance_id)
                })
                .map(|card| {
                    let candidate = serde_json::to_value(card).unwrap_or(Value::Null);
                    LegalAction {
                        id: format!("openingHand:{player_id}:{}", card.instance_id),
                        kind: ActionKind::ChooseOpeningHandCard,
                        player_id: player_id.to_string(),
                        label: format!("Choose {} for the opening hand", card.definition.name),
                        card_instance_id: Some(card.instance_id.clone()),
                        payment_sources: Vec::new(),
                        decisions: BTreeMap::from([(
                            "openingHandCandidate".to_string(),
                            candidate,
                        )]),
                        targets: BTreeMap::new(),
                        target_order: Vec::new(),
                        attacker_id: None,
                        blocker_id: None,
                    }
                })
                .collect::<Vec<_>>();
            let action = self.choose_action(
                provider,
                EngineDecisionRequest {
                    id: format!("openingHandSelection:{player_id}:{selected_count}"),
                    kind: DecisionKind::OpeningHandSelection,
                    player_id: player_id.to_string(),
                    source_card: None,
                    source_card_instance_id: None,
                    choice: None,
                    options,
                },
            )?;
            if action.kind != ActionKind::ChooseOpeningHandCard {
                return Err(EngineError::new(
                    "opening-hand selection returned a non-card action",
                ));
            }
            let instance_id = action
                .card_instance_id
                .as_deref()
                .ok_or_else(|| EngineError::new("opening-hand selection action has no card"))?;
            let library_index = self.state.players[player_index]
                .library
                .iter()
                .position(|card| card.instance_id == instance_id)
                .ok_or_else(|| EngineError::new("selected opening-hand card is not available"))?;
            if !candidate_ids
                .iter()
                .any(|candidate| candidate == instance_id)
            {
                return Err(EngineError::new(
                    "selected opening-hand card is outside the published candidate pool",
                ));
            }
            let card = self.state.players[player_index]
                .library
                .remove(library_index);
            candidate_ids.retain(|candidate| candidate != instance_id);
            self.state.players[player_index].hand.push(card);
            self.record_event(
                "openingHandCardSelected",
                Some(player_id.to_string()),
                None,
                json!({
                    "selectedCount": selected_count + 1,
                    "remainingChoices": candidate_ids.len(),
                }),
            );
        }
        self.state.players[player_index]
            .library
            .shuffle(&mut self.rng);
        self.record_event(
            "openingHandSelectionCompleted",
            Some(player_id.to_string()),
            None,
            json!({
                "handSize": hand_size,
                "poolSize": requested_pool_size,
                "availablePoolSize": pool_size,
            }),
        );
        Ok(())
    }

    /// Replaces the shuffled opening hand with an exact, ordered list of card
    /// definitions. This is reserved for deterministic training puzzles; each
    /// requested copy must exist in the player's submitted deck.
    pub(super) fn configure_fixed_opening_hand_body(
        &mut self,
        player_id: &str,
        definition_ids: &[String],
    ) -> Result<(), EngineError> {
        if definition_ids.is_empty() {
            return Err(EngineError::new("fixed opening hand cannot be empty"));
        }
        let player_index = self.player_index(player_id)?;
        let mut available = {
            let player = &mut self.state.players[player_index];
            std::mem::take(&mut player.library)
                .into_iter()
                .chain(std::mem::take(&mut player.hand))
                .collect::<Vec<_>>()
        };
        let mut fixed_hand = Vec::with_capacity(definition_ids.len());
        for definition_id in definition_ids {
            let Some(index) = available
                .iter()
                .position(|card| card.definition.id == *definition_id)
            else {
                return Err(EngineError::new(format!(
                    "fixed opening hand for {player_id} is missing card definition {definition_id}"
                )));
            };
            fixed_hand.push(available.remove(index));
        }
        available.shuffle(&mut self.rng);
        self.state.players[player_index].hand = fixed_hand;
        self.state.players[player_index].library = available;
        self.record_event(
            "fixedOpeningHandConfigured",
            Some(player_id.to_string()),
            None,
            json!({
                "cardCount": definition_ids.len(),
                "definitionIds": definition_ids,
            }),
        );
        Ok(())
    }

    /// Configures the deliberately simple anchor pilot: no initial hand, one
    /// normal top-deck per turn, and a visible round deadline emblem. The
    /// session environment awards the anchor the placement when that deadline
    /// is reached without a winner.
    pub(super) fn configure_training_anchor_body(
        &mut self,
        player_id: &str,
        deadline_round: u32,
    ) -> Result<(), EngineError> {
        if deadline_round == 0 {
            return Err(EngineError::new(
                "training anchor deadline must be positive",
            ));
        }
        let player_index = self.player_index(player_id)?;
        let mut opening_hand = std::mem::take(&mut self.state.players[player_index].hand);
        self.state.players[player_index]
            .library
            .append(&mut opening_hand);
        self.state.players[player_index]
            .library
            .shuffle(&mut self.rng);
        let emblem_id = format!("training-anchor-deadline-m{deadline_round}");
        if !self
            .state
            .game_pieces
            .iter()
            .any(|definition| definition.id == emblem_id)
        {
            self.state.game_pieces.push(CardDefinition {
                id: emblem_id,
                name: format!("Anchor Deadline — win before round {deadline_round}"),
                type_line: "Emblem".to_string(),
                is_commander: false,
                is_token: false,
                is_game_piece: true,
                is_sideboard: false,
                mana_cost: String::new(),
                power: None,
                toughness: None,
                rules: Vec::new(),
            });
        }
        self.record_event(
            "trainingAnchorConfigured",
            Some(player_id.to_string()),
            None,
            json!({
                "deadlineRound": deadline_round,
                "openingHandCount": 0,
                "libraryCount": self.state.players[player_index].library.len(),
            }),
        );
        Ok(())
    }

    pub(super) fn configure_punching_bag_position_body(
        &mut self,
        learner_player_id: &str,
        learner_battlefield_definition_ids: &[String],
        learner_hand_definition_ids: &[String],
        opponent_player_id: &str,
        opponent_battlefield: &[CardDefinition],
        opponent_library_size: usize,
        opponent_skips_draw_step: bool,
    ) -> Result<(), EngineError> {
        let learner_index = self.player_index(learner_player_id)?;
        let mut available_cards = {
            let learner = &mut self.state.players[learner_index];
            learner
                .hand
                .drain(..)
                .chain(learner.library.drain(..))
                .collect::<Vec<_>>()
        };
        let take_card = |available: &mut Vec<CardInstance>, definition_id: &str| {
            let index = available
                .iter()
                .position(|card| card.definition.id == definition_id)
                .ok_or_else(|| {
                    EngineError::new(format!(
                        "deterministic position is missing learner card {definition_id}"
                    ))
                })?;
            Ok::<CardInstance, EngineError>(available.remove(index))
        };

        let mut battlefield = Vec::with_capacity(learner_battlefield_definition_ids.len());
        for definition_id in learner_battlefield_definition_ids {
            let mut card = take_card(&mut available_cards, definition_id)?;
            card.controller = learner_player_id.to_string();
            card.tapped = false;
            card.summoning_sick = false;
            self.prepare_battlefield_entry_identity(&mut card);
            battlefield.push(card);
        }
        let mut hand = Vec::with_capacity(learner_hand_definition_ids.len());
        for definition_id in learner_hand_definition_ids {
            hand.push(take_card(&mut available_cards, definition_id)?);
        }
        self.state.players[learner_index].battlefield = battlefield;
        self.state.players[learner_index].hand = hand;
        self.state.players[learner_index].library = available_cards;

        let opponent_index = self.player_index(opponent_player_id)?;
        if opponent_library_size > self.state.players[opponent_index].library.len() {
            return Err(EngineError::new(format!(
                "deterministic position requested {opponent_library_size} opponent library cards but only {} are available",
                self.state.players[opponent_index].library.len()
            )));
        }
        self.state.players[opponent_index]
            .library
            .truncate(opponent_library_size);
        self.state.players[opponent_index].hand.clear();
        if !opponent_skips_draw_step {
            for permanent in &mut self.state.players[opponent_index].battlefield {
                permanent.definition.printed_rules_mut().retain(|rule| {
                    !rule["modifiers"].as_array().is_some_and(|modifiers| {
                        modifiers
                            .iter()
                            .any(|modifier| value_kind(modifier) == Some("skipDrawStep"))
                    })
                });
            }
        }
        let added_permanents = opponent_battlefield
            .iter()
            .enumerate()
            .map(|(index, definition)| {
                let mut card =
                    card_instance(opponent_player_id, definition, usize::MAX / 4 + index);
                card.summoning_sick = false;
                self.prepare_battlefield_entry_identity(&mut card);
                card
            })
            .collect::<Vec<_>>();
        self.state.players[opponent_index]
            .battlefield
            .extend(added_permanents);
        self.record_event(
            "punchingBagPositionConfigured",
            Some(learner_player_id.to_string()),
            None,
            json!({
                "learnerBattlefieldCount": self.state.players[learner_index].battlefield.len(),
                "learnerHandCount": self.state.players[learner_index].hand.len(),
                "opponentBattlefieldCount": self.state.players[opponent_index].battlefield.len(),
                "opponentHandCount": self.state.players[opponent_index].hand.len(),
                "opponentLibraryCount": self.state.players[opponent_index].library.len(),
                "opponentSkipsDrawStep": opponent_skips_draw_step,
            }),
        );
        Ok(())
    }

    /// Replaces hidden zones with an explicit, reproducible position. This is
    /// intended for executable evaluation scenarios, not live game mutation.
    pub(super) fn configure_deterministic_position_body(
        &mut self,
        position: &DeterministicGamePosition,
    ) -> Result<(), EngineError> {
        if self.quantity_transaction_in_progress() {
            return Err(EngineError::new(
                "cannot reset deterministic position inside an active transaction",
            ));
        }
        if position.turn_number == 0 {
            return Err(EngineError::new(
                "deterministic position turn_number must be positive",
            ));
        }
        let configured_players = position
            .players
            .iter()
            .map(|player| player.player_id.as_str())
            .collect::<BTreeSet<_>>();
        if configured_players.len() != self.state.players.len()
            || self
                .state
                .players
                .iter()
                .any(|player| !configured_players.contains(player.id.as_str()))
        {
            return Err(EngineError::new(
                "deterministic position must configure every game player exactly once",
            ));
        }

        for configured in &position.players {
            let player_index = self.player_index(&configured.player_id)?;
            let mut available = {
                let player = &mut self.state.players[player_index];
                std::mem::take(&mut player.hand)
                    .into_iter()
                    .chain(std::mem::take(&mut player.library))
                    .chain(std::mem::take(&mut player.battlefield))
                    .chain(std::mem::take(&mut player.graveyard))
                    .chain(std::mem::take(&mut player.exile))
                    .chain(std::mem::take(&mut player.command_zone))
                    .collect::<Vec<_>>()
            };
            let take_definition = |cards: &mut Vec<CardInstance>, definition_id: &str| {
                let card_index = cards
                    .iter()
                    .position(|card| card.definition.id == definition_id)
                    .ok_or_else(|| {
                        EngineError::new(format!(
                            "deterministic position is missing {} card {definition_id}",
                            configured.player_id
                        ))
                    })?;
                Ok::<CardInstance, EngineError>(cards.remove(card_index))
            };

            let mut battlefield = Vec::with_capacity(configured.battlefield_definition_ids.len());
            for definition_id in &configured.battlefield_definition_ids {
                let mut card = take_definition(&mut available, definition_id)?;
                card.controller = configured.player_id.clone();
                card.tapped = false;
                card.summoning_sick = false;
                self.prepare_battlefield_entry_identity(&mut card);
                battlefield.push(card);
            }
            let mut hand = Vec::with_capacity(configured.hand_definition_ids.len());
            for definition_id in &configured.hand_definition_ids {
                hand.push(take_definition(&mut available, definition_id)?);
            }
            if configured.library_size > available.len() {
                return Err(EngineError::new(format!(
                    "deterministic position requested {} library cards for {} but only {} remain",
                    configured.library_size,
                    configured.player_id,
                    available.len()
                )));
            }
            available.truncate(configured.library_size);

            let player = &mut self.state.players[player_index];
            player.life = configured.life;
            player.has_lost = false;
            player.battlefield = battlefield;
            player.hand = hand;
            player.library = available;
            player.graveyard.clear();
            player.exile.clear();
            player.command_zone.clear();
            player.commander_damage.clear();
            player.mana_pool = configured
                .mana_pool
                .iter()
                .map(|symbol| FloatingMana {
                    symbol: symbol.clone(),
                    spend_restriction: None,
                })
                .collect();
            player.land_plays_remaining = 0;
        }

        let active_player = self.player_index(&position.active_player_id)?;
        self.state.status = GameStatus::InProgress;
        self.state.turn_number = position.turn_number;
        self.state.active_player = active_player;
        self.state.priority_player = Some(active_player);
        self.state.step = position.step.clone();
        self.state.stack.clear();
        self.state.combat = CombatState::default();
        self.state.permissions.clear();
        self.state.rule_modifiers.clear();
        self.state.events.clear();
        self.state.outcome = None;
        self.pending_empty_draws.clear();
        self.force_end_turn = false;
        self.record_event(
            "deterministicPositionConfigured",
            Some(position.active_player_id.clone()),
            None,
            json!({
                "activePlayerId": position.active_player_id,
                "playerCount": position.players.len(),
                "step": position.step,
            }),
        );
        Ok(())
    }

    pub fn run_mulligans<P: DecisionProvider>(
        &mut self,
        provider: &mut P,
        free_mulligans: usize,
        max_mulligans: Option<usize>,
    ) -> Result<(), EngineError> {
        self.run_mulligans_dyn(provider, free_mulligans, max_mulligans)
    }

    pub fn run_mulligans_dyn(
        &mut self,
        provider: &mut dyn DecisionProvider,
        free_mulligans: usize,
        max_mulligans: Option<usize>,
    ) -> Result<(), EngineError> {
        for player_index in 0..self.state.players.len() {
            let player_id = self.state.players[player_index].id.clone();
            let mut mulligan_count = 0usize;
            loop {
                let mut options = vec![LegalAction {
                    id: format!("keep:{player_id}:{mulligan_count}"),
                    kind: ActionKind::KeepHand,
                    player_id: player_id.clone(),
                    label: "Keep opening hand".to_string(),
                    card_instance_id: None,
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::new(),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                }];
                if mulligan_count < max_mulligans.unwrap_or(self.opening_hand_size) {
                    options.push(LegalAction {
                        id: format!("mulligan:{player_id}:{mulligan_count}"),
                        kind: ActionKind::TakeMulligan,
                        player_id: player_id.clone(),
                        label: "Take a mulligan".to_string(),
                        card_instance_id: None,
                        payment_sources: Vec::new(),
                        decisions: BTreeMap::new(),
                        targets: BTreeMap::new(),
                        target_order: Vec::new(),
                        attacker_id: None,
                        blocker_id: None,
                    });
                }
                let action = self.choose_action(
                    provider,
                    EngineDecisionRequest {
                        id: format!("mulligan:{player_id}:{mulligan_count}"),
                        kind: DecisionKind::Mulligan,
                        player_id: player_id.clone(),
                        source_card: None,
                        source_card_instance_id: None,
                        choice: None,
                        options,
                    },
                )?;
                if action.kind == ActionKind::KeepHand {
                    self.record_event(
                        "openingHandKept",
                        Some(player_id.clone()),
                        None,
                        json!({ "mulligans": mulligan_count }),
                    );
                    break;
                }
                if action.kind != ActionKind::TakeMulligan {
                    return Err(EngineError::new(
                        "opening-hand decision returned a non-mulligan action",
                    ));
                }

                let mut hand = std::mem::take(&mut self.state.players[player_index].hand);
                self.state.players[player_index].library.append(&mut hand);
                self.state.players[player_index]
                    .library
                    .shuffle(&mut self.rng);
                for _ in 0..self.opening_hand_size {
                    let card = self.state.players[player_index]
                        .library
                        .pop()
                        .ok_or_else(|| EngineError::new("mulligan library became too small"))?;
                    self.state.players[player_index].hand.push(card);
                }
                mulligan_count += 1;
                self.record_event(
                    "mulliganTaken",
                    Some(player_id.clone()),
                    None,
                    json!({ "mulligans": mulligan_count }),
                );
            }

            let bottom_count = mulligan_count.saturating_sub(free_mulligans);
            for bottom_index in 0..bottom_count {
                let options = self.state.players[player_index]
                    .hand
                    .iter()
                    .map(|card| LegalAction {
                        id: format!("bottom:{}", card.instance_id),
                        kind: ActionKind::BottomCard,
                        player_id: player_id.clone(),
                        label: format!("Put {} on the bottom", card.definition.name),
                        card_instance_id: Some(card.instance_id.clone()),
                        payment_sources: Vec::new(),
                        decisions: BTreeMap::new(),
                        targets: BTreeMap::new(),
                        target_order: Vec::new(),
                        attacker_id: None,
                        blocker_id: None,
                    })
                    .collect::<Vec<_>>();
                let action = self.choose_action(
                    provider,
                    EngineDecisionRequest {
                        id: format!("mulliganBottom:{player_id}:{bottom_index}"),
                        kind: DecisionKind::MulliganBottom,
                        player_id: player_id.clone(),
                        source_card: None,
                        source_card_instance_id: None,
                        choice: None,
                        options,
                    },
                )?;
                if action.kind != ActionKind::BottomCard {
                    return Err(EngineError::new(
                        "mulligan bottom decision returned a non-card action",
                    ));
                }
                let instance_id = action
                    .card_instance_id
                    .as_deref()
                    .ok_or_else(|| EngineError::new("mulligan bottom action has no card"))?;
                let hand_index = self.hand_position(player_index, instance_id)?;
                let card = self.state.players[player_index].hand.remove(hand_index);
                let card_id = card.instance_id.clone();
                self.state.players[player_index].library.insert(0, card);
                self.record_event(
                    "mulliganCardBottomed",
                    Some(player_id.clone()),
                    Some(card_id),
                    json!({
                        "bottomIndex": bottom_index,
                        "bottomTotal": bottom_count
                    }),
                );
            }
        }
        self.record_opening_hands();
        for player_index in 0..self.state.players.len() {
            let player_id = self.state.players[player_index].id.clone();
            let opening_cards = self.state.players[player_index]
                .hand
                .iter()
                .filter(|card| {
                    card.definition.printed_rules().iter().any(|rule| {
                        value_kind(rule) == Some("keywordAbility")
                            && value_kind(&rule["ability"]) == Some("openingHandBattlefield")
                    })
                })
                .map(|card| card.instance_id.clone())
                .collect::<Vec<_>>();
            for instance_id in opening_cards {
                let card_index = self.hand_position(player_index, &instance_id)?;
                let card = self.state.players[player_index].hand[card_index].clone();
                let choice = self.choose_action(
                    provider,
                    EngineDecisionRequest {
                        id: format!("openingBattlefield:{instance_id}"),
                        kind: DecisionKind::ReplacementChoice,
                        player_id: player_id.clone(),
                        source_card: Some(card.clone()),
                        source_card_instance_id: Some(instance_id.clone()),
                        choice: None,
                        options: vec![
                            LegalAction {
                                id: format!("beginOnBattlefield:{instance_id}"),
                                kind: ActionKind::ChooseResolution,
                                player_id: player_id.clone(),
                                label: format!(
                                    "Begin with {} on the battlefield",
                                    card.definition.name
                                ),
                                card_instance_id: Some(instance_id.clone()),
                                payment_sources: Vec::new(),
                                decisions: BTreeMap::from([(
                                    "beginOnBattlefield".to_string(),
                                    Value::Bool(true),
                                )]),
                                targets: BTreeMap::new(),
                                target_order: Vec::new(),
                                attacker_id: None,
                                blocker_id: None,
                            },
                            LegalAction {
                                id: format!("keepInHand:{instance_id}"),
                                kind: ActionKind::ChooseResolution,
                                player_id: player_id.clone(),
                                label: format!("Keep {} in hand", card.definition.name),
                                card_instance_id: Some(instance_id.clone()),
                                payment_sources: Vec::new(),
                                decisions: BTreeMap::from([(
                                    "beginOnBattlefield".to_string(),
                                    Value::Bool(false),
                                )]),
                                targets: BTreeMap::new(),
                                target_order: Vec::new(),
                                attacker_id: None,
                                blocker_id: None,
                            },
                        ],
                    },
                )?;
                if choice.decisions["beginOnBattlefield"].as_bool() == Some(true) {
                    let card_index = self.hand_position(player_index, &instance_id)?;
                    let mut card = self.state.players[player_index].hand.remove(card_index);
                    card.summoning_sick = true;
                    self.apply_enter_replacements(&mut card, provider)?;
                    self.prepare_battlefield_entry_identity(&mut card);
                    let trigger_source = card.clone();
                    self.state.players[player_index].battlefield.push(card);
                    self.enqueue_enter_battlefield_triggers(&trigger_source);
                    self.record_event(
                        "openingHandPermanentEntered",
                        Some(player_id.clone()),
                        Some(instance_id),
                        json!({}),
                    );
                }
            }
        }
        Ok(())
    }

    pub fn record_opening_hands(&mut self) {
        let recorded_players = self
            .state
            .events
            .iter()
            .filter(|event| event.kind == "openingHandFinalized")
            .filter_map(|event| event.player_id.clone())
            .collect::<BTreeSet<_>>();
        let hands = self
            .state
            .players
            .iter()
            .filter(|player| !recorded_players.contains(&player.id))
            .map(|player| {
                (
                    player.id.clone(),
                    player.hand.len(),
                    player
                        .hand
                        .iter()
                        .filter(|card| is_land(&card.definition))
                        .count(),
                )
            })
            .collect::<Vec<_>>();
        for (player_id, hand_size, land_count) in hands {
            self.record_event(
                "openingHandFinalized",
                Some(player_id),
                None,
                json!({
                    "handSize": hand_size,
                    "landCount": land_count,
                }),
            );
        }
    }

    pub fn set_max_hand_size(
        &mut self,
        player_id: &str,
        max_hand_size: usize,
    ) -> Result<(), EngineError> {
        let player_index = self.player_index(player_id)?;
        self.state.players[player_index].max_hand_size = max_hand_size;
        Ok(())
    }
}
