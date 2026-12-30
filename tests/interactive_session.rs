use mtg_engine::engine::{
    ActionKind, CardDefinition, DecisionKind, GameSetup, LegalAction, PlayerDeck,
};
use mtg_engine::session::{
    CreateGameSessionRequest, GameSessionManager, GameSessionView, SubmitGameSessionAction,
    UpdateGameSessionSettings,
};
use serde_json::json;

fn card(id: &str, name: &str, type_line: &str, mana_cost: &str) -> CardDefinition {
    CardDefinition {
        id: id.to_string(),
        is_commander: false,
        is_game_piece: false,
        is_sideboard: false,
        is_token: false,
        mana_cost: mana_cost.to_string(),
        name: name.to_string(),
        power: None,
        rules: Vec::new(),
        toughness: None,
        type_line: type_line.to_string(),
    }
}

fn flashback_card(index: usize) -> CardDefinition {
    let mut definition = card(&format!("flashback-{index}"), "Flashback", "Instant", "{R}");
    definition.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "id": "targetCard",
                "kind": "chooseTargets",
                "minimum": 1,
                "maximum": 1,
                "candidates": {
                    "kind": "cards",
                    "zone": {
                        "kind": "graveyard",
                        "player": {
                            "kind": "controllerOf",
                            "object": { "kind": "self" }
                        }
                    },
                    "where": {
                        "kind": "or",
                        "operands": [
                            { "kind": "cardTypeContains", "value": "Instant" },
                            { "kind": "cardTypeContains", "value": "Sorcery" }
                        ]
                    }
                }
            }]
        },
        "effects": [{
            "kind": "grantAbility",
            "object": { "kind": "chosenTarget", "id": "targetCard" },
            "ability": {
                "kind": "flashback",
                "cost": {
                    "kind": "manaCostOf",
                    "card": { "kind": "abilitySource" }
                }
            },
            "duration": { "kind": "untilEndOfCurrentTurn" }
        }]
    })];
    definition
}

fn priority_instant(id: &str) -> CardDefinition {
    let mut definition = card(id, "Priority Bolt", "Instant", "{R}");
    definition.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "effects": [{
            "kind": "gainLife",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            },
            "amount": { "kind": "integer", "value": 1 }
        }]
    })];
    definition
}

fn starfield_shepherd(id: &str) -> CardDefinition {
    let mut definition = card(id, "Starfield Shepherd", "Creature - Angel", "{0}");
    definition.power = Some("3".to_string());
    definition.toughness = Some("2".to_string());
    definition.rules = vec![json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": { "kind": "enterBattlefield", "object": { "kind": "self" } },
        "effects": [
            {
                "kind": "chooseCards",
                "id": "searchedCards",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                "candidates": {
                    "kind": "cards",
                    "zone": {
                        "kind": "library",
                        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                    },
                    "where": {
                        "kind": "and",
                        "operands": [
                            { "kind": "cardTypeContains", "value": "Creature" },
                            {
                                "kind": "compare",
                                "operator": "<=",
                                "left": {
                                    "kind": "manaValueOf",
                                    "object": { "kind": "candidate" },
                                },
                                "right": { "kind": "integer", "value": 1 },
                            },
                        ],
                    },
                },
                "minimum": 0,
                "maximum": 1,
            },
            {
                "kind": "revealCards",
                "cards": { "kind": "decisionResult", "decisionId": "searchedCards" },
            },
            {
                "kind": "moveCards",
                "cards": { "kind": "decisionResult", "decisionId": "searchedCards" },
                "to": {
                    "kind": "hand",
                    "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                },
            },
            {
                "kind": "shuffleZone",
                "zone": {
                    "kind": "library",
                    "player": { "kind": "controllerOf", "object": { "kind": "self" } },
                },
            },
        ],
    })];
    definition
}

fn multi_action_mana_land() -> CardDefinition {
    let mut definition = card("multi-action-mana-land", "Costed Hall", "Land", "");
    definition.rules = vec![
        json!({
            "kind": "manaAbility",
            "source": { "kind": "self" },
            "costs": [{ "kind": "tap", "object": { "kind": "self" } }],
            "effects": [{
                "kind": "addMana",
                "player": {
                    "kind": "controllerOf",
                    "object": { "kind": "self" }
                },
                "mana": "{C}{C}{C}{C}{C}"
            }]
        }),
        json!({
            "kind": "activatedAbility",
            "source": { "kind": "self" },
            "costs": [{ "kind": "payMana", "manaCost": "{5}" }],
            "effects": [{
                "kind": "gainLife",
                "player": {
                    "kind": "controllerOf",
                    "object": { "kind": "self" }
                },
                "amount": { "kind": "integer", "value": 1 }
            }]
        }),
    ];
    definition
}

fn modal_target_spell() -> CardDefinition {
    let mut definition = card("modal-target", "Modal Target", "Sorcery", "{0}");
    definition.rules = vec![json!({
        "kind": "spellAbility",
        "source": { "kind": "self" },
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "id": "chosenModes",
                "kind": "chooseModes",
                "minimum": 1,
                "maximum": 1,
                "options": ["opponent", "player"]
            }, {
                "id": "targetOpponent",
                "kind": "chooseTargets",
                "condition": {
                    "kind": "selectionContains",
                    "selection": {
                        "kind": "decisionResult",
                        "decisionId": "chosenModes"
                    },
                    "value": "opponent"
                },
                "minimum": 1,
                "maximum": 1,
                "candidates": {
                    "kind": "players",
                    "where": {
                        "kind": "isOpponentOf",
                        "player": {
                            "kind": "controllerOf",
                            "object": { "kind": "self" }
                        }
                    }
                }
            }, {
                "id": "targetPlayer",
                "kind": "chooseTargets",
                "condition": {
                    "kind": "selectionContains",
                    "selection": {
                        "kind": "decisionResult",
                        "decisionId": "chosenModes"
                    },
                    "value": "player"
                },
                "minimum": 1,
                "maximum": 1,
                "candidates": { "kind": "players" }
            }]
        },
        "effects": [{
            "kind": "gainLife",
            "player": {
                "kind": "controllerOf",
                "object": { "kind": "self" }
            },
            "amount": { "kind": "integer", "value": 1 }
        }]
    })];
    definition
}

fn setup(players: Vec<PlayerDeck>, opening_hand_size: usize) -> GameSetup {
    GameSetup {
        opening_hand_size,
        players,
        starting_player: 0,
    }
}

fn human_request(setup: GameSetup, seed: u64) -> CreateGameSessionRequest {
    CreateGameSessionRequest {
        record_analytics: true,
        ai_controller_by_player_id: Default::default(),
        analytics_deck_session_by_player_id: Default::default(),
        analytics_context_id: None,
        analytics_pilot_by_player_id: Default::default(),
        punching_bag_player_ids: Vec::new(),
        opening_hand_selection_pool_size_by_player_id: Default::default(),
        fixed_opening_hand_definition_ids_by_player_id: Default::default(),
        training_anchor_deadline_round_by_player_id: Default::default(),
        start_with_sideboarding: false,
        free_mulligans: 0,
        human_decision_timeout_ms: None,
        decision_clock: None,
        position: None,
        max_mulligans: None,
        wait_timeout_ms: 30_000,
        game_mode: Default::default(),
        best_of: None,
        combat_declaration_revision_player_ids: None,
        hold_priority_player_ids: Vec::new(),
        playable_card_player_ids: Vec::new(),
        human_player_ids: setup
            .players
            .iter()
            .map(|player| player.id.clone())
            .collect(),
        max_turns: 20,
        mulligan_enabled: false,
        seed,
        setup,
    }
}

fn decision(view: &GameSessionView) -> &mtg_engine::engine::EngineDecisionRequest {
    view.decision
        .as_ref()
        .unwrap_or_else(|| panic!("session {} should await a decision", view.session_id))
}

fn action(view: &GameSessionView, predicate: impl Fn(&LegalAction) -> bool) -> LegalAction {
    decision(view)
        .options
        .iter()
        .find(|action| predicate(action))
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "no matching action in {:?}",
                decision(view)
                    .options
                    .iter()
                    .map(|action| (&action.kind, &action.label))
                    .collect::<Vec<_>>()
            )
        })
}

fn submit(
    manager: &GameSessionManager,
    view: &GameSessionView,
    action: &LegalAction,
) -> GameSessionView {
    manager
        .submit(
            &view.session_id,
            SubmitGameSessionAction {
                action_id: action.id.clone(),
                card_instance_ids: None,
                card_name: None,
                decision_id: decision(view).id.clone(),
                open: None,
                close: false,
                pay: None,
                number_value: None,
                revision: view.revision,
            },
        )
        .expect("offered session action resumes the game")
}

/// Feature: Analytics observation preserves direct interactive card selections.
#[test]
fn session_moves_starfield_shepherds_selected_card_to_hand() {
    let manager = GameSessionManager::new();
    let first_cards = (0..8)
        .map(|index| starfield_shepherd(&format!("starfield-{index}")))
        .collect();
    let second_cards = (0..8)
        .map(|index| {
            card(
                &format!("wastes-{index}"),
                "Wastes",
                "Basic Land - Wastes",
                "",
            )
        })
        .collect();
    let mut view = manager
        .create(human_request(
            setup(
                vec![
                    PlayerDeck {
                        cards: first_cards,
                        id: "one".to_string(),
                        name: "One".to_string(),
                        starting_life: 20,
                    },
                    PlayerDeck {
                        cards: second_cards,
                        id: "two".to_string(),
                        name: "Two".to_string(),
                        starting_life: 20,
                    },
                ],
                7,
            ),
            9_002,
        ))
        .expect("Starfield session starts");
    let cast = action(&view, |action| action.kind == ActionKind::CastSpell);
    view = submit(&manager, &view, &cast);

    for _ in 0..8 {
        if decision(&view).kind == DecisionKind::ResolutionChoice {
            break;
        }
        let pass = action(&view, |action| action.kind == ActionKind::PassPriority);
        view = submit(&manager, &view, &pass);
    }

    assert_eq!(decision(&view).kind, DecisionKind::ResolutionChoice);
    let candidate = match decision(&view).choice.as_ref() {
        Some(mtg_engine::engine::DecisionChoice::CardSelection {
            candidate_card_instance_ids,
            ..
        }) => candidate_card_instance_ids
            .first()
            .cloned()
            .expect("the library contains a legal creature"),
        choice => panic!("expected a card selection, got {choice:?}"),
    };
    let selection_action = decision(&view)
        .options
        .first()
        .expect("the selection has an engine action");
    view = manager
        .submit(
            &view.session_id,
            SubmitGameSessionAction {
                action_id: selection_action.id.clone(),
                card_instance_ids: Some(vec![candidate.clone()]),
                card_name: None,
                decision_id: decision(&view).id.clone(),
                open: None,
                close: false,
                pay: None,
                number_value: None,
                revision: view.revision,
            },
        )
        .expect("the selected creature resumes the trigger");

    let player = view
        .state
        .players
        .iter()
        .find(|player| player.id == "one")
        .expect("the searching player remains in the game");
    assert!(player.hand.iter().any(|card| card.instance_id == candidate));
    assert!(
        player
            .library
            .iter()
            .all(|card| card.instance_id != candidate)
    );
}

/// Feature: An authoritative session never offers Flashback without a legal graveyard target.
#[test]
fn session_filters_required_zone_targets_before_publishing_a_human_decision() {
    let manager = GameSessionManager::new();
    let mut first_cards = vec![card(
        "mountain-one",
        "Mountain",
        "Basic Land - Mountain",
        "",
    )];
    first_cards.extend((0..7).map(flashback_card));
    let second_cards = (0..8)
        .map(|index| {
            card(
                &format!("wastes-{index}"),
                "Wastes",
                "Basic Land - Wastes",
                "",
            )
        })
        .collect();
    let view = manager
        .create(human_request(
            setup(
                vec![
                    PlayerDeck {
                        cards: first_cards,
                        id: "one".to_string(),
                        name: "One".to_string(),
                        starting_life: 20,
                    },
                    PlayerDeck {
                        cards: second_cards,
                        id: "two".to_string(),
                        name: "Two".to_string(),
                        starting_life: 20,
                    },
                ],
                8,
            ),
            7,
        ))
        .expect("session starts");

    assert_eq!(decision(&view).player_id, "one");
    assert!(
        decision(&view)
            .options
            .iter()
            .any(|action| action.kind == ActionKind::PlayLand)
    );
    assert!(decision(&view).options.iter().all(|action| {
        action.kind != ActionKind::CastSpell
            || action
                .card_instance_id
                .as_deref()
                .is_none_or(|id| !id.contains("flashback"))
    }));
}

/// Feature: An instant response activates and pays its mana source during another player's turn.
#[test]
fn session_publishes_instant_responses_during_clockwise_priority() {
    let manager = GameSessionManager::new();
    let player = |id: &str| {
        let mut cards = (0..5)
            .map(|index| {
                card(
                    &format!("{id}-mountain-{index}"),
                    "Mountain",
                    "Basic Land - Mountain",
                    "",
                )
            })
            .collect::<Vec<_>>();
        cards.extend((0..5).map(|index| priority_instant(&format!("{id}-instant-{index}"))));
        PlayerDeck {
            cards,
            id: id.to_string(),
            name: id.to_string(),
            starting_life: 20,
        }
    };
    let mut view = manager
        .create(human_request(
            setup(vec![player("one"), player("two")], 9),
            11,
        ))
        .expect("session starts");

    let first_land = action(&view, |action| action.kind == ActionKind::PlayLand);
    view = submit(&manager, &view, &first_land);
    while decision(&view).player_id == "one" {
        let next = action(&view, |action| {
            action.kind == ActionKind::PassPriority || action.kind == ActionKind::Discard
        });
        view = submit(&manager, &view, &next);
    }

    assert_eq!(decision(&view).player_id, "two");
    let second_land = action(&view, |action| action.kind == ActionKind::PlayLand);
    view = submit(&manager, &view, &second_land);
    let spell = action(&view, |action| {
        action.kind == ActionKind::CastSpell && action.label.contains("Priority Bolt")
    });
    view = submit(&manager, &view, &spell);

    assert_eq!(view.state.stack.len(), 1);
    assert_eq!(decision(&view).player_id, "one");
    let response = action(&view, |action| {
        action.kind == ActionKind::CastSpell && action.label.contains("Priority Bolt")
    });
    assert_eq!(response.payment_sources.len(), 1);
    let payment_source_id = response.payment_sources[0].clone();

    view = submit(&manager, &view, &response);

    let responder = view
        .state
        .players
        .iter()
        .find(|player| player.id == "one")
        .expect("responding player remains in the game");
    assert!(
        responder
            .battlefield
            .iter()
            .find(|card| card.instance_id == payment_source_id)
            .expect("the selected mana source remains on the battlefield")
            .tapped,
        "casting during another player's turn must tap its selected mana source"
    );
    assert!(view.state.events.iter().any(|event| {
        event.kind == "manaAbilityActivated"
            && event.player_id.as_deref() == Some("one")
            && event.card_instance_id.as_deref() == Some(payment_source_id.as_str())
    }));
}

/// Feature: Every session cast option is a complete engine-owned casting declaration.
#[test]
fn session_carries_modes_targets_and_payment_in_the_offered_cast_action() {
    let manager = GameSessionManager::new();
    let mut first_cards = vec![modal_target_spell()];
    first_cards.extend((0..7).map(|index| {
        card(
            &format!("mountain-{index}"),
            "Mountain",
            "Basic Land - Mountain",
            "",
        )
    }));
    let second_cards = (0..8)
        .map(|index| {
            card(
                &format!("forest-{index}"),
                "Forest",
                "Basic Land - Forest",
                "",
            )
        })
        .collect();
    let view = manager
        .create(human_request(
            setup(
                vec![
                    PlayerDeck {
                        cards: first_cards,
                        id: "one".to_string(),
                        name: "One".to_string(),
                        starting_life: 20,
                    },
                    PlayerDeck {
                        cards: second_cards,
                        id: "two".to_string(),
                        name: "Two".to_string(),
                        starting_life: 20,
                    },
                ],
                8,
            ),
            17,
        ))
        .expect("session starts");

    let cast_actions = decision(&view)
        .options
        .iter()
        .filter(|action| {
            action.kind == ActionKind::CastSpell
                && action
                    .card_instance_id
                    .as_deref()
                    .is_some_and(|id| id.contains("modal-target"))
        })
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(cast_actions.len(), 3);
    assert!(cast_actions.iter().all(|action| {
        action.decisions["chosenModes"]
            .as_array()
            .is_some_and(|modes| modes.len() == 1)
            && action.targets.len() == 1
    }));

    let selected = cast_actions
        .iter()
        .find(|action| action.decisions["chosenModes"] == json!(["opponent"]))
        .expect("opponent mode is available")
        .clone();
    let next = submit(&manager, &view, &selected);
    let cast_event = next
        .state
        .events
        .iter()
        .find(|event| {
            event.kind == "spellCast"
                && event.card_instance_id.as_deref() == selected.card_instance_id.as_deref()
        })
        .expect("selected declaration is recorded when the spell is cast");

    assert_eq!(cast_event.detail["decisions"], json!(selected.decisions));
    assert_eq!(cast_event.detail["targets"], json!(selected.targets));
}

/// Feature: Opening-hand choices are owned by the same resumable Rust session.
#[test]
fn session_runs_london_mulligan_and_bottom_choices_before_the_first_turn() {
    let manager = GameSessionManager::new();
    let player = |id: &str, land: &str| PlayerDeck {
        cards: (0..8)
            .map(|index| {
                card(
                    &format!("{id}-{index}"),
                    land,
                    &format!("Basic Land - {land}"),
                    "",
                )
            })
            .collect(),
        id: id.to_string(),
        name: id.to_string(),
        starting_life: 20,
    };
    let mut request = human_request(
        setup(vec![player("one", "Mountain"), player("two", "Forest")], 7),
        23,
    );
    request.mulligan_enabled = true;
    let mut view = manager.create(request).expect("mulligan session starts");

    assert_eq!(decision(&view).kind, DecisionKind::Mulligan);
    let take = action(&view, |action| action.kind == ActionKind::TakeMulligan);
    view = submit(&manager, &view, &take);
    assert_eq!(view.state.players[0].hand.len(), 7);
    assert_eq!(decision(&view).kind, DecisionKind::Mulligan);

    let keep = action(&view, |action| action.kind == ActionKind::KeepHand);
    view = submit(&manager, &view, &keep);
    assert_eq!(decision(&view).kind, DecisionKind::MulliganBottom);
    assert_eq!(
        decision(&view)
            .options
            .iter()
            .filter(|action| action.kind == ActionKind::BottomCard)
            .count(),
        7
    );

    let bottom = action(&view, |action| action.kind == ActionKind::BottomCard);
    view = submit(&manager, &view, &bottom);
    assert_eq!(view.state.players[0].hand.len(), 6);
    assert_eq!(view.state.players[0].library.len(), 2);
    assert_ne!(decision(&view).kind, DecisionKind::MulliganBottom);
}

#[test]
fn legacy_training_session_can_begin_with_a_sideboard_decision() {
    let manager = GameSessionManager::new();
    let player = |id: &str, land: &str| {
        let mut cards = (0..60)
            .map(|index| {
                card(
                    &format!("{id}-main-{index}"),
                    land,
                    &format!("Basic Land - {land}"),
                    "",
                )
            })
            .collect::<Vec<_>>();
        let mut sideboard = card(
            &format!("{id}-sideboard"),
            "Sideboard Tool",
            "Instant",
            "{1}",
        );
        sideboard.is_sideboard = true;
        cards.push(sideboard);
        PlayerDeck {
            cards,
            id: id.to_string(),
            name: id.to_string(),
            starting_life: 20,
        }
    };
    let mut request = human_request(
        setup(vec![player("one", "Mountain"), player("two", "Forest")], 7),
        29,
    );
    request.game_mode = mtg_engine::engine::GameMode::Legacy;
    request.start_with_sideboarding = true;

    let view = manager
        .create(request)
        .expect("sideboard-first session starts");

    assert_eq!(decision(&view).kind, DecisionKind::Sideboarding);
    assert_eq!(
        view.match_state.as_ref().map(|state| state.phase.as_str()),
        Some("sideboarding")
    );
    manager.remove(&view.session_id).expect("session removed");
}

/// Feature: Hold priority exposes deliberate mana actions alongside an explicit pass.
#[test]
fn session_can_pause_for_manual_mana_actions_and_an_explicit_pass() {
    let manager = GameSessionManager::new();
    let player = |id: &str, land: &str| PlayerDeck {
        cards: (0..8)
            .map(|index| {
                card(
                    &format!("{id}-{index}"),
                    land,
                    &format!("Basic Land - {land}"),
                    "",
                )
            })
            .collect(),
        id: id.to_string(),
        name: id.to_string(),
        starting_life: 20,
    };
    let request = human_request(
        setup(vec![player("one", "Mountain"), player("two", "Forest")], 8),
        31,
    );
    let view = manager
        .create(request)
        .expect("hold-priority session starts");
    manager
        .update_settings(
            &view.session_id,
            UpdateGameSessionSettings {
                hold_priority_player_ids: vec!["one".to_string()],
            },
        )
        .expect("session priority setting updates");
    let land = action(&view, |action| action.kind == ActionKind::PlayLand);
    let held = submit(&manager, &view, &land);

    assert_eq!(held.state.turn_number, 1);
    assert_eq!(decision(&held).player_id, "one");
    assert!(
        decision(&held)
            .options
            .iter()
            .any(|action| action.kind == ActionKind::PassPriority)
    );
    assert!(decision(&held).options.iter().any(|action| {
        action.kind == ActionKind::ActivateAbility
            && action.decisions.get("manaAbility") == Some(&json!(true))
    }));
}

/// Feature: One permanent publishes its mana and costed non-mana abilities distinctly.
#[test]
fn session_labels_every_legal_action_for_a_multi_ability_land() {
    let manager = GameSessionManager::new();
    let mut first_cards = vec![multi_action_mana_land()];
    first_cards.extend((0..7).map(|index| {
        card(
            &format!("multi-action-filler-{index}"),
            "Multi-action Filler",
            "Artifact",
            "{99}",
        )
    }));
    let second_cards = (0..8)
        .map(|index| {
            card(
                &format!("multi-action-wastes-{index}"),
                "Wastes",
                "Basic Land - Wastes",
                "",
            )
        })
        .collect();
    let mut request = human_request(
        setup(
            vec![
                PlayerDeck {
                    cards: first_cards,
                    id: "one".to_string(),
                    name: "one".to_string(),
                    starting_life: 20,
                },
                PlayerDeck {
                    cards: second_cards,
                    id: "two".to_string(),
                    name: "two".to_string(),
                    starting_life: 20,
                },
            ],
            8,
        ),
        53,
    );
    request.hold_priority_player_ids = vec!["one".to_string()];
    let view = manager
        .create(request)
        .expect("multi-ability land session starts");
    let land = action(&view, |action| {
        action.kind == ActionKind::PlayLand
            && action
                .card_instance_id
                .as_deref()
                .is_some_and(|id| id.contains("multi-action-mana-land"))
    });
    let held = submit(&manager, &view, &land);
    let actions = decision(&held)
        .options
        .iter()
        .filter(|action| action.card_instance_id == land.card_instance_id)
        .collect::<Vec<_>>();

    assert!(actions.iter().any(|action| {
        action.decisions.get("manaAbility") == Some(&json!(true))
            && action.label == "Tap Costed Hall: Add {C}{C}{C}{C}{C}"
    }));
    assert!(actions.iter().any(|action| {
        action.decisions.get("manaAbility") != Some(&json!(true))
            && action.label == "Activate Costed Hall ({5})"
    }));
}

/// Feature: Floating mana resolves off-stack and pays a later action in the same step.
#[test]
fn manual_mana_ability_adds_to_and_spends_the_authoritative_pool() {
    let manager = GameSessionManager::new();
    let mut first_cards = vec![
        card("pool-mountain", "Mountain", "Basic Land - Mountain", ""),
        priority_instant("pool-instant"),
    ];
    first_cards.extend((0..6).map(|index| {
        card(
            &format!("pool-filler-{index}"),
            "Pool Filler",
            "Artifact",
            "{99}",
        )
    }));
    let second_cards = (0..8)
        .map(|index| {
            card(
                &format!("pool-wastes-{index}"),
                "Wastes",
                "Basic Land - Wastes",
                "",
            )
        })
        .collect();
    let mut request = human_request(
        setup(
            vec![
                PlayerDeck {
                    cards: first_cards,
                    id: "one".to_string(),
                    name: "one".to_string(),
                    starting_life: 20,
                },
                PlayerDeck {
                    cards: second_cards,
                    id: "two".to_string(),
                    name: "two".to_string(),
                    starting_life: 20,
                },
            ],
            8,
        ),
        47,
    );
    request.hold_priority_player_ids = vec!["one".to_string()];
    let mut view = manager.create(request).expect("manual-mana session starts");

    let land = action(&view, |action| {
        action.kind == ActionKind::PlayLand
            && action
                .card_instance_id
                .as_deref()
                .is_some_and(|id| id.contains("pool-mountain"))
    });
    view = submit(&manager, &view, &land);
    let mana = action(&view, |action| {
        action.kind == ActionKind::ActivateAbility
            && action.card_instance_id == land.card_instance_id
            && action.decisions.get("manaAbility") == Some(&json!(true))
    });
    view = submit(&manager, &view, &mana);

    assert!(
        view.state.stack.is_empty(),
        "mana abilities do not use the stack"
    );
    assert_eq!(view.state.players[0].mana_pool.len(), 1);
    assert_eq!(view.state.players[0].mana_pool[0].symbol, "R");
    assert!(view.state.players[0].battlefield[0].tapped);

    let cast = action(&view, |action| {
        action.kind == ActionKind::CastSpell
            && action
                .card_instance_id
                .as_deref()
                .is_some_and(|id| id.contains("pool-instant"))
    });
    assert!(cast.payment_sources.is_empty());
    assert_eq!(cast.decisions["manaPoolPayment"], json!([0]));
    view = submit(&manager, &view, &cast);

    assert!(view.state.players[0].mana_pool.is_empty());
    assert_eq!(view.state.stack.len(), 1);
}

/// Feature: the spectator stream shows the engine's calculated stats, as the
/// live view does, instead of the printed power and toughness.
#[test]
fn spectator_frames_carry_the_engine_calculated_stats_of_the_battlefield() {
    let manager = GameSessionManager::new();
    let pumped_land = |index: usize| {
        let mut definition = card(
            &format!("arbor-{index}"),
            "Pumped Arbor",
            "Land Creature - Forest Dryad",
            "",
        );
        definition.power = Some("1".to_string());
        definition.toughness = Some("1".to_string());
        definition.rules = vec![json!({
            "kind": "staticAbility",
            "source": { "kind": "self" },
            "activeWhile": {
                "kind": "inZone",
                "object": { "kind": "self" },
                "zone": { "kind": "battlefield" },
            },
            "modifiers": [{
                "kind": "modifyPowerToughness",
                "objects": { "kind": "self" },
                "power": { "kind": "integer", "value": 2 },
                "toughness": { "kind": "integer", "value": 2 },
            }],
        })];
        definition
    };
    let forests = (0..8)
        .map(|index| {
            card(
                &format!("forest-{index}"),
                "Forest",
                "Basic Land - Forest",
                "",
            )
        })
        .collect();
    let view = manager
        .create(human_request(
            setup(
                vec![
                    PlayerDeck {
                        cards: (0..8).map(pumped_land).collect(),
                        id: "one".to_string(),
                        name: "One".to_string(),
                        starting_life: 20,
                    },
                    PlayerDeck {
                        cards: forests,
                        id: "two".to_string(),
                        name: "Two".to_string(),
                        starting_life: 20,
                    },
                ],
                7,
            ),
            47,
        ))
        .expect("session starts");
    let land = action(&view, |action| action.kind == ActionKind::PlayLand);
    let played = submit(&manager, &view, &land);
    let arbor = played.state.players[0].battlefield[0].instance_id.clone();
    assert_eq!(played.calculated_stats[&arbor].current_power, Some(3));

    // A frame records the state a decision was answered in: answer the
    // decision that follows the land so the stream sees the permanent.
    let pass = action(&played, |action| action.kind == ActionKind::PassPriority);
    submit(&manager, &played, &pass);
    let frames = manager
        .spectator_frames(&view.session_id, Some(0))
        .expect("spectator frames are readable");
    let last = frames["frames"]
        .as_array()
        .into_iter()
        .flatten()
        .rfind(|frame| {
            frame["state"]["players"][0]["battlefield"]
                .as_array()
                .is_some_and(|cards| {
                    cards
                        .iter()
                        .any(|card| card["instanceId"] == arbor.as_str())
                })
        })
        .expect("a spectator frame shows the played land");
    for stats in [
        &last["calculatedStats"][&arbor],
        &last["state"]["calculatedStats"][&arbor],
    ] {
        assert_eq!(stats["currentPower"], 3, "{last}");
        assert_eq!(stats["currentToughness"], 3);
    }
}

/// Feature: a local table and its spectator stream show the top card a player
/// may look at any time (CR 401.5), and no other library card.
#[test]
fn spectator_frames_keep_the_library_top_a_player_may_look_at() {
    let manager = GameSessionManager::new();
    let lookout = |index: usize| {
        let mut definition = card(&format!("lookout-{index}"), "Lookout", "Land", "");
        definition.rules = vec![json!({
            "kind": "staticAbility",
            "source": { "kind": "self" },
            "activeWhile": {
                "kind": "inZone",
                "object": { "kind": "self" },
                "zone": { "kind": "battlefield" },
            },
            "modifiers": [{
                "kind": "lookAtTopLibrary",
                "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            }],
        })];
        definition
    };
    let deck = |id: &str, cards| PlayerDeck {
        cards,
        id: id.to_string(),
        name: id.to_string(),
        starting_life: 20,
    };
    let forests = (0..10)
        .map(|index| {
            card(
                &format!("forest-{index}"),
                "Forest",
                "Basic Land - Forest",
                "",
            )
        })
        .collect();
    let view = manager
        .create(human_request(
            setup(
                vec![
                    deck("one", (0..10).map(lookout).collect()),
                    deck("two", forests),
                ],
                7,
            ),
            47,
        ))
        .expect("session starts");
    assert!(view.library_tops.is_empty());
    let land = action(&view, |action| action.kind == ActionKind::PlayLand);
    let played = submit(&manager, &view, &land);
    assert_eq!(json!(played.library_tops), json!({ "one": "owner" }));
    let top = played.state.players[0]
        .library
        .last()
        .expect("a library")
        .instance_id
        .clone();

    let pass = action(&played, |action| action.kind == ActionKind::PassPriority);
    submit(&manager, &played, &pass);
    let frames = manager
        .spectator_frames(&view.session_id, Some(0))
        .expect("spectator frames are readable");
    let frame = frames["frames"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|frame| frame["libraryTops"] == json!({ "one": "owner" }))
        .expect("a frame says who sees a library top");
    let library = |player: usize| {
        frame["state"]["players"][player]["library"]
            .as_array()
            .expect("a library")
            .clone()
    };
    let mine = library(0);
    let (last, below) = mine.split_last().expect("cards left");
    assert_eq!(last["instanceId"], top.as_str());
    assert!(below.iter().all(serde_json::Value::is_null));
    assert!(library(1).iter().all(serde_json::Value::is_null));
}

/// Feature: a wish played in a session offers its owner's sideboard (the
/// cards they own from outside the game, CR 400.11b) and fetches the chosen
/// card, with both seats human.
#[test]
fn a_session_wish_offers_and_fetches_a_sideboard_sorcery() {
    let parsed = mtg_engine::oracle::parse_oracle_card(mtg_engine::oracle::OracleCardParseRequest {
        card_name: "Burning Wish".to_string(),
        type_line: "Sorcery".to_string(),
        mana_cost: Some("{1}{R}".to_string()),
        oracle_text: Some(
            "You may reveal a sorcery card you own from outside the game and put it into your hand. Exile Burning Wish."
                .to_string(),
        ),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    let wish_rules = parsed
        .abilities
        .into_iter()
        .map(|ability| ability.rule.expect("primitive IR"))
        .collect::<Vec<_>>();
    let mut cards = Vec::new();
    for index in 0..4 {
        let mut wish = card(
            &format!("wish-{index}"),
            "Burning Wish",
            "Sorcery",
            "{1}{R}",
        );
        wish.rules = wish_rules.clone();
        cards.push(wish);
    }
    cards.extend((0..56).map(|index| {
        card(
            &format!("mountain-{index}"),
            "Mountain",
            "Basic Land - Mountain",
            "",
        )
    }));
    for (id, name) in [("grapeshot", "Grapeshot"), ("empty", "Empty the Warrens")] {
        let mut sideboard = card(id, name, "Sorcery", "{1}{R}");
        sideboard.is_sideboard = true;
        cards.push(sideboard);
    }
    let forests = (0..60)
        .map(|index| {
            card(
                &format!("forest-{index}"),
                "Forest",
                "Basic Land - Forest",
                "",
            )
        })
        .collect();
    let (manager, mut current) = manager_view(cards, forests);
    let mut trail = Vec::new();
    let mut cast_wish = false;
    for _ in 0..400 {
        let Some(request) = current.decision.clone() else {
            break;
        };
        let hand = &current.state.players[0].hand;
        if hand
            .iter()
            .any(|card| card.definition.id == "grapeshot" || card.definition.id == "empty")
        {
            break;
        }
        if cast_wish && request.player_id == "one" {
            trail.push(format!(
                "{:?}: {:?}",
                request.kind,
                request.options.iter().map(|o| &o.label).collect::<Vec<_>>()
            ));
        }
        let pick = |predicate: &dyn Fn(&LegalAction) -> bool| {
            request
                .options
                .iter()
                .find(|action| predicate(action))
                .cloned()
        };
        let chosen = if request.player_id == "one" {
            pick(&|action| action.kind == ActionKind::PlayLand)
                .or_else(|| {
                    pick(&|action| {
                        action.kind == ActionKind::CastSpell
                            && action.label.contains("Burning Wish")
                    })
                    .inspect(|_| cast_wish = true)
                })
                .or_else(|| {
                    pick(&|action| {
                        let text = serde_json::to_string(action).unwrap_or_default();
                        action.label.contains("optional") || text.contains("grapeshot")
                    })
                })
                .or_else(|| pick(&|action| action.kind == ActionKind::PassPriority))
                .unwrap_or_else(|| request.options[0].clone())
        } else {
            pick(&|action| action.kind == ActionKind::PassPriority)
                .unwrap_or_else(|| request.options[0].clone())
        };
        current = submit(&manager, &current, &chosen);
    }
    assert!(
        cast_wish,
        "the wish was cast; turn {}, hand {:?}, decision {:?}",
        current.state.turn_number,
        current.state.players[0]
            .hand
            .iter()
            .map(|card| &card.definition.name)
            .collect::<Vec<_>>(),
        current.decision.as_ref().map(|d| (
            &d.player_id,
            &d.kind,
            d.options.iter().map(|o| &o.label).collect::<Vec<_>>()
        ))
    );
    let player = &current.state.players[0];
    assert!(
        player
            .hand
            .iter()
            .any(|card| card.definition.id == "grapeshot" || card.definition.id == "empty"),
        "a sideboard sorcery reaches the hand; decisions after the cast: {trail:#?}; sideboard: {:?}",
        player
            .sideboard
            .iter()
            .map(|card| &card.definition.id)
            .collect::<Vec<_>>()
    );
}

fn manager_view(
    first: Vec<CardDefinition>,
    second: Vec<CardDefinition>,
) -> (GameSessionManager, GameSessionView) {
    let manager = GameSessionManager::new();
    let mut request = human_request(
        setup(
            vec![
                PlayerDeck {
                    cards: first,
                    id: "one".to_string(),
                    name: "One".to_string(),
                    starting_life: 20,
                },
                PlayerDeck {
                    cards: second,
                    id: "two".to_string(),
                    name: "Two".to_string(),
                    starting_life: 20,
                },
            ],
            7,
        ),
        53,
    );
    // A Legacy match keeps the sideboard for sideboarding between games;
    // the wish still reads it as the cards outside the game.
    request.game_mode = mtg_engine::engine::GameMode::Legacy;
    request
        .fixed_opening_hand_definition_ids_by_player_id
        .insert(
            "one".to_string(),
            [
                "wish-0",
                "wish-1",
                "mountain-0",
                "mountain-1",
                "mountain-2",
                "mountain-3",
                "mountain-4",
            ]
            .map(str::to_string)
            .to_vec(),
        );
    let view = manager.create(request).expect("session starts");
    (manager, view)
}

fn land_session(manager: &GameSessionManager, seed: u64) -> GameSessionView {
    let player = |id: &str, land: &str| PlayerDeck {
        cards: (0..10)
            .map(|index| {
                card(
                    &format!("{id}-{index}"),
                    land,
                    &format!("Basic Land - {land}"),
                    "",
                )
            })
            .collect(),
        id: id.to_string(),
        name: id.to_string(),
        starting_life: 20,
    };
    manager
        .create(human_request(
            setup(vec![player("one", "Mountain"), player("two", "Forest")], 7),
            seed,
        ))
        .expect("session starts")
}

/// Feature: a human seat concedes at any time (CR 104.3a): during its own
/// decision or while another player's decision is pending, the game ends
/// with that player's loss; only a seat of the session can concede.
#[test]
fn a_human_seat_concedes_the_game_at_any_time() {
    use mtg_engine::engine::GameEndReason;
    for (conceding, winner) in [("one", "two"), ("two", "one")] {
        let manager = GameSessionManager::new();
        let view = land_session(&manager, 61);
        assert_eq!(decision(&view).player_id, "one");
        assert!(manager.concede(&view.session_id, "nobody").is_err());

        let ended = manager
            .concede(&view.session_id, conceding)
            .expect("the seat concedes");
        let outcome = ended
            .state
            .outcome
            .as_ref()
            .unwrap_or_else(|| panic!("{conceding}'s concession ends the game"));
        assert_eq!(outcome.reason, GameEndReason::Concession);
        assert_eq!(outcome.winner.as_deref(), Some(winner));
        assert_eq!(outcome.losers, vec![conceding.to_string()]);
        assert!(manager.concede(&view.session_id, winner).is_err());
    }
}

/// Feature: beside its frames, the spectator stream says who the game waits
/// for, since a frame is only recorded once its decision is answered.
#[test]
fn the_spectator_stream_says_who_the_game_waits_for() {
    let manager = GameSessionManager::new();
    let view = land_session(&manager, 61);
    let activity = |cursor| {
        manager
            .spectator_frames(&view.session_id, cursor)
            .expect("spectator frames are readable")["activity"]
            .clone()
    };
    let waiting = activity(None);
    assert_eq!(waiting["phase"], "awaitingDecision", "{waiting}");
    assert_eq!(waiting["playerId"], decision(&view).player_id.as_str());
    assert!(waiting["startedAtUnixMs"].as_u64().is_some_and(|at| at > 0));

    std::thread::sleep(std::time::Duration::from_millis(30));
    let later = activity(Some(0));
    assert_eq!(later["startedAtUnixMs"], waiting["startedAtUnixMs"]);
    assert!(later["elapsedMs"].as_u64() >= Some(30), "{later}");

    manager
        .concede(&view.session_id, "one")
        .expect("the seat concedes");
    let finished = activity(None);
    assert_eq!(finished["phase"], "finished", "{finished}");
    assert!(finished.get("playerId").is_none());
}
