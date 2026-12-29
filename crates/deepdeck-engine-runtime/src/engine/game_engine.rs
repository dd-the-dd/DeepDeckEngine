//! The `GameEngine` state and its construction.

use super::*;

/// A deck card as a game starts with it: the `{player}:{card}:{index}` instance
/// the engine builds for the library and the sideboard. Between the games of a
/// match the session rebuilds a player's card pool from these instances.
pub fn deck_card_instance(
    player_id: &str,
    definition: &CardDefinition,
    index: usize,
) -> CardInstance {
    card_instance(player_id, definition, index)
}

#[derive(Clone)]
pub struct GameEngine {
    pub(in crate::engine) state: GameState,
    pub(in crate::engine) starting_player: usize,
    pub(in crate::engine) opening_hand_size: usize,
    pub(in crate::engine) rng: StdRng,
    pub(in crate::engine) stack_sequence: usize,
    pub(in crate::engine) copy_sequence: usize,
    pub(in crate::engine) pending_empty_draws: BTreeSet<String>,
    pub(in crate::engine) commander_last_zones: BTreeMap<String, String>,
    pub(in crate::engine) branching_decision_sequence: Cell<u64>,
    /// Set while layer-6 grants are being collected (see `effective_rules`).
    pub(in crate::engine) collecting_rule_grants: Cell<bool>,
    pub(in crate::engine) quantity_transaction: quantity_replacement::QuantityTransactionState,
    pub(in crate::engine) target_numeric_contexts: object_lki::TargetNumericContexts,
    pub(in crate::engine) source_lki_contexts: source_lki::SourceLkiContexts,
    pub(in crate::engine) force_end_turn: bool,
    /// The forced turn end came from an `end the turn` effect (CR 723.1).
    pub(in crate::engine) turn_ended_by_effect: bool,
    pub(in crate::engine) event_batches: event_batch::EventBatchState,
    /// Instructions of preventions applied to the damage event being dealt,
    /// performed when that event ends (CR 615.5).
    pub(in crate::engine) prevention_follow_ups: prevention_follow_up::PreventionFollowUpQueue,
    /// Effective characteristics of departed objects, per incarnation (LKI).
    pub(in crate::engine) departure_characteristics:
        BTreeMap<String, object_snapshot::EffectiveCharacteristics>,
    /// While a simultaneous battlefield-departure event publishes, the cards
    /// that were in graveyards before it began (CR 603.10a look-back). A card
    /// put there by the same event is not yet an observer of that event.
    pub(in crate::engine) graveyard_observer_frame: Option<BTreeSet<String>>,
    /// While one effect puts several cards onto the battlefield at once, the
    /// cards of that batch that have not entered yet. An entry choice of one
    /// of them (Amplify, CR 702.38a; Devour, CR 702.82a) never offers
    /// another object entering at the same time (CR 614.12).
    pub(in crate::engine) simultaneous_entry_frame: BTreeSet<String>,
    /// Card definitions the game state does not carry (named tokens,
    /// conjured cards, related tokens, outside-game dungeons).
    pub(in crate::engine) card_source: Arc<dyn CardDefinitionSource>,
    /// Set by a configured position: the next turn resumes inside this step.
    pub(in crate::engine) turn_entry: Option<game_position::TurnEntry>,
}

impl GameEngine {
    pub fn new(setup: GameSetup, seed: u64) -> Result<Self, EngineError> {
        Self::new_with_mode(setup, seed, GameMode::Free)
    }

    pub fn new_with_mode(
        mut setup: GameSetup,
        seed: u64,
        game_mode: GameMode,
    ) -> Result<Self, EngineError> {
        GameRules::for_format(game_mode)
            .apply(&mut setup)
            .map_err(|error| EngineError::new(error.to_string()))?;
        for card in setup
            .players
            .iter_mut()
            .flat_map(|player| &mut player.cards)
        {
            adventure::restore_linked_spell_card_characteristics(card);
        }
        if !(2..=4).contains(&setup.players.len()) {
            return Err(EngineError::new(
                "the game engine supports two to four players",
            ));
        }
        if setup.starting_player >= setup.players.len() {
            return Err(EngineError::new("starting player index is out of range"));
        }
        let mut player_ids = BTreeSet::new();
        for player in &setup.players {
            if player.id.is_empty() || !player_ids.insert(player.id.clone()) {
                return Err(EngineError::new("player IDs must be non-empty and unique"));
            }
            // A card that arrives without its type would be playable as nothing the
            // rules know: free to cast, and a permanent whatever it really is.
            let untyped = player
                .cards
                .iter()
                .filter(|card| !card.is_token && !card.is_game_piece && !has_a_card_type(card))
                .map(|card| card.name.as_str())
                .collect::<BTreeSet<_>>();
            if !untyped.is_empty() {
                return Err(EngineError::new(format!(
                    "{} has {} cards without a card type (CR 205.2a), so they cannot be played by the rules: {}",
                    player.name,
                    untyped.len(),
                    untyped.into_iter().take(5).collect::<Vec<_>>().join(", ")
                )));
            }
            // A card that arrives without a value its type prints would be played
            // with a silent zero: the planeswalker dies as it enters.
            let incomplete = player
                .cards
                .iter()
                .filter(|card| !card.is_token && !card.is_game_piece)
                .filter_map(|card| {
                    missing_printed_characteristic(card)
                        .map(|missing| format!("{} (no {missing})", card.name))
                })
                .collect::<BTreeSet<_>>();
            if !incomplete.is_empty() {
                return Err(EngineError::new(format!(
                    "{} has {} cards without a characteristic their type prints, so they cannot be played by the rules: {}",
                    player.name,
                    incomplete.len(),
                    incomplete
                        .into_iter()
                        .take(5)
                        .collect::<Vec<_>>()
                        .join(", ")
                )));
            }
            if player
                .cards
                .iter()
                .filter(|card| is_deck_library_card_for_mode(card, game_mode))
                .count()
                < setup.opening_hand_size
            {
                return Err(EngineError::new(format!(
                    "{} has fewer deck cards than the opening hand size after excluding sideboard and game pieces",
                    player.name
                )));
            }
        }

        let mut rng = StdRng::seed_from_u64(seed);
        let mut unsupported_rules = Vec::new();
        let mut players = Vec::new();
        let mut commanders = Vec::new();
        let game_pieces = setup
            .players
            .iter()
            .flat_map(|player| player.cards.iter())
            .filter(|definition| definition.is_game_piece && has_card_type(definition, "Dungeon"))
            .fold(BTreeMap::new(), |mut pieces, definition| {
                pieces
                    .entry(definition.id.clone())
                    .or_insert_with(|| definition.clone());
                pieces
            })
            .into_values()
            .collect::<Vec<_>>();
        for definition in &game_pieces {
            for rule in definition.printed_rules() {
                if !rule_supported(rule) {
                    unsupported_rules.push(UnsupportedRule {
                        card_id: definition.id.clone(),
                        card_name: definition.name.clone(),
                        rule_kind: rule_kind_for_coverage(rule),
                    });
                }
            }
        }
        for player in &setup.players {
            let main_deck_size = player
                .cards
                .iter()
                .filter(|definition| is_deck_library_card_for_mode(definition, game_mode))
                .count();
            let mut sideboard = player
                .cards
                .iter()
                .enumerate()
                .filter(|(_, definition)| is_sideboard_card(definition))
                .map(|(index, definition)| card_instance(&player.id, definition, index))
                .collect::<Vec<_>>();
            for card in &mut sideboard {
                if companion_ability(&card.definition).is_some_and(|ability| {
                    companion_deck_condition_met(ability, main_deck_size, game_mode, &player.cards)
                }) {
                    card.flags.insert("companionEligible".to_string(), true);
                }
            }
            let mut library = player
                .cards
                .iter()
                .enumerate()
                .filter(|(_, definition)| is_deck_library_card_for_mode(definition, game_mode))
                .map(|(index, definition)| {
                    for rule in definition.printed_rules() {
                        if !rule_supported(rule) {
                            unsupported_rules.push(UnsupportedRule {
                                card_id: definition.id.clone(),
                                card_name: definition.name.clone(),
                                rule_kind: rule_kind_for_coverage(rule),
                            });
                        }
                    }
                    card_instance(&player.id, definition, index)
                })
                .collect::<Vec<_>>();
            let command_zone = if game_mode != GameMode::Training {
                player
                    .cards
                    .iter()
                    .enumerate()
                    .filter(|(_, definition)| is_deck_commander_card(definition))
                    .map(|(index, definition)| {
                        for rule in definition.printed_rules() {
                            if !rule_supported(rule) {
                                unsupported_rules.push(UnsupportedRule {
                                    card_id: definition.id.clone(),
                                    card_name: definition.name.clone(),
                                    rule_kind: rule_kind_for_coverage(rule),
                                });
                            }
                        }
                        let card = card_instance(&player.id, definition, index);
                        commanders.push(CommanderState {
                            card_instance_id: card.instance_id.clone(),
                            name: definition.name.clone(),
                            owner_id: player.id.clone(),
                            casts_from_command_zone: 0,
                        });
                        card
                    })
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            library.shuffle(&mut rng);
            match game_mode {
                GameMode::Training => {
                    library.truncate(crate::game_rules::TRAINING_DECK_SIZE);
                }
                GameMode::Training2 => {
                    library.truncate(crate::game_rules::TRAINING2_DECK_SIZE);
                }
                GameMode::Free
                | GameMode::Legacy
                | GameMode::Commander
                | GameMode::DuelCommander => {}
            }
            let mut hand = Vec::new();
            for _ in 0..setup.opening_hand_size {
                hand.push(library.pop().expect("opening hand was validated"));
            }
            let starting_deck_size = library.len() + hand.len() + command_zone.len();
            players.push(EnginePlayer {
                id: player.id.clone(),
                name: player.name.clone(),
                life: player.starting_life,
                has_lost: false,
                library,
                hand,
                battlefield: Vec::new(),
                graveyard: Vec::new(),
                exile: Vec::new(),
                sideboard,
                command_zone,
                commander_damage: Vec::new(),
                mana_pool: Vec::new(),
                counters: BTreeMap::new(),
                starting_deck_size,
                land_plays_remaining: 0,
                max_hand_size: DEFAULT_MAX_HAND_SIZE,
                starting_life: player.starting_life,
            });
        }
        unsupported_rules.sort_by(|left, right| {
            (&left.card_id, &left.rule_kind).cmp(&(&right.card_id, &right.rule_kind))
        });
        unsupported_rules.dedup_by(|left, right| {
            left.card_id == right.card_id && left.rule_kind == right.rule_kind
        });
        let commander_last_zones = commanders
            .iter()
            .map(|commander| {
                (
                    commander.card_instance_id.clone(),
                    "commandZone".to_string(),
                )
            })
            .collect();

        let mut engine = Self {
            state: GameState {
                schema_version: GAME_SCHEMA_VERSION.to_string(),
                battlefield_incarnation_sequence: 0,
                game_mode,
                status: GameStatus::InProgress,
                turn_number: 1,
                active_player: setup.starting_player,
                priority_player: None,
                step: GameStep::Untap,
                players,
                game_pieces,
                commanders,
                command_zone_variants: Default::default(),
                stack: Vec::new(),
                combat: CombatState::default(),
                permissions: Vec::new(),
                rule_modifiers: Vec::new(),
                events: Vec::new(),
                unsupported_rules,
                outcome: None,
                calculated_stats: BTreeMap::new(),
            },
            starting_player: setup.starting_player,
            opening_hand_size: setup.opening_hand_size,
            rng,
            stack_sequence: 0,
            copy_sequence: 0,
            pending_empty_draws: BTreeSet::new(),
            commander_last_zones,
            branching_decision_sequence: Cell::new(0),
            collecting_rule_grants: Cell::new(false),
            quantity_transaction: quantity_replacement::QuantityTransactionState::default(),
            target_numeric_contexts: object_lki::TargetNumericContexts::default(),
            source_lki_contexts: source_lki::SourceLkiContexts::default(),
            force_end_turn: false,
            turn_ended_by_effect: false,
            event_batches: event_batch::EventBatchState::default(),
            prevention_follow_ups: prevention_follow_up::PreventionFollowUpQueue::default(),
            departure_characteristics: BTreeMap::new(),
            graveyard_observer_frame: None,
            simultaneous_entry_frame: BTreeSet::new(),
            card_source: definition_source::process_card_source().clone(),
            turn_entry: None,
        };
        engine.setup_command_zone_variants(&setup.players);
        engine.setup_attraction_decks(&setup.players);
        engine.setup_contraption_decks(&setup.players);
        engine.admit_initial_object_identities()?;
        Ok(engine)
    }

    pub fn state(&self) -> &GameState {
        &self.state
    }

    /// Replace this engine's card definition source (by default the source
    /// installed in the process, see `card_source`).
    pub fn with_card_source(mut self, source: Arc<dyn CardDefinitionSource>) -> Self {
        self.card_source = source;
        self
    }

    pub fn card_source(&self) -> &Arc<dyn CardDefinitionSource> {
        &self.card_source
    }

    /// A read-only engine over a copy of `state`, for view projections.
    fn view_evaluator(state: &GameState) -> Self {
        Self {
            state: state.clone(),
            starting_player: state.active_player,
            opening_hand_size: DEFAULT_OPENING_HAND_SIZE,
            rng: StdRng::seed_from_u64(0),
            stack_sequence: 0,
            copy_sequence: 0,
            pending_empty_draws: BTreeSet::new(),
            commander_last_zones: BTreeMap::new(),
            branching_decision_sequence: Cell::new(0),
            collecting_rule_grants: Cell::new(false),
            quantity_transaction: quantity_replacement::QuantityTransactionState::default(),
            target_numeric_contexts: object_lki::TargetNumericContexts::default(),
            source_lki_contexts: source_lki::SourceLkiContexts::default(),
            force_end_turn: false,
            turn_ended_by_effect: false,
            event_batches: event_batch::EventBatchState::default(),
            prevention_follow_ups: prevention_follow_up::PreventionFollowUpQueue::default(),
            departure_characteristics: BTreeMap::new(),
            graveyard_observer_frame: None,
            simultaneous_entry_frame: BTreeSet::new(),
            card_source: definition_source::process_card_source().clone(),
            turn_entry: None,
        }
    }

    pub fn effective_power_toughness(
        state: &GameState,
    ) -> BTreeMap<String, EffectivePowerToughness> {
        let evaluator = Self::view_evaluator(state);
        // One view read of the whole board: the board cannot change while
        // the evaluator is borrowed, so its static modifiers are collected
        // once instead of once per characteristic of every permanent.
        let _static_modifier_frame = super::statics::StaticModifierFrame::enter(&evaluator);
        evaluator
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|permanent| evaluator.permanent_shows_power_toughness(permanent))
            .map(|permanent| {
                (
                    permanent.instance_id.clone(),
                    EffectivePowerToughness {
                        current_power: evaluator.current_power(permanent),
                        current_toughness: evaluator.current_toughness(permanent),
                    },
                )
            })
            .collect()
    }

    /// What a view shows of every battlefield permanent: the power and
    /// toughness of [`Self::effective_power_toughness`] where it applies,
    /// and the effective [`VIEW_KEYWORDS`] of each permanent. The battlefield
    /// static modifiers are gathered once for the whole board.
    pub fn calculated_permanent_stats(
        state: &GameState,
    ) -> BTreeMap<String, CalculatedPermanentStats> {
        let evaluator = Self::view_evaluator(state);
        // One view read of the whole board: the board cannot change while
        // the evaluator is borrowed, so its static modifiers are collected
        // once instead of once per characteristic of every permanent.
        let _static_modifier_frame = super::statics::StaticModifierFrame::enter(&evaluator);
        let statics = std::cell::OnceCell::new();
        evaluator
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .map(|permanent| {
                let shows_stats = evaluator.permanent_shows_power_toughness(permanent);
                (
                    permanent.instance_id.clone(),
                    CalculatedPermanentStats {
                        current_power: shows_stats.then(|| evaluator.current_power(permanent)),
                        current_toughness: shows_stats
                            .then(|| evaluator.current_toughness(permanent)),
                        keywords: evaluator.permanent_view_keywords(permanent, &statics),
                    },
                )
            })
            .collect()
    }

    /// The total mana cost of every cast a decision offers, keyed by action
    /// id: the printed cost with every tax and reduction applied (CR
    /// 601.2f), as a table shows the cost of a playable card.
    pub fn offered_cast_costs(
        state: &GameState,
        decision: &EngineDecisionRequest,
    ) -> BTreeMap<String, String> {
        let evaluator = Self::view_evaluator(state);
        // One view read of the whole board: the board cannot change while
        // the evaluator is borrowed, so its static modifiers are collected
        // once instead of once per characteristic of every permanent.
        let _static_modifier_frame = super::statics::StaticModifierFrame::enter(&evaluator);
        decision
            .options
            .iter()
            .filter_map(|action| Some((action.id.clone(), evaluator.offered_cast_cost(action)?)))
            .collect()
    }

    fn permanent_shows_power_toughness(&self, permanent: &CardInstance) -> bool {
        self.permanent_is_creature(permanent)
            || permanent.definition.power.is_some()
            || permanent.definition.toughness.is_some()
    }

    pub fn rng_fingerprint_for_search(&self) -> u64 {
        let mut clone = self.rng.clone();
        let mut hasher = DefaultHasher::new();
        for _ in 0..4 {
            clone.next_u64().hash(&mut hasher);
        }
        hasher.finish()
    }
}
