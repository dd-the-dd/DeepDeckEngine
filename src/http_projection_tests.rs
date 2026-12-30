//! The per-viewer session projection of face-down exiled cards (CR 406.3).
use super::*;

fn view_with_face_down_exile(grant_viewer: Option<&str>) -> (GameSessionView, String) {
    let filler = crate::engine::CardDefinition {
        id: "hidden-wurm".to_string(),
        name: "Hidden Wurm".to_string(),
        type_line: "Creature - Wurm".to_string(),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        mana_cost: "{5}{G}{G}".to_string(),
        power: Some("6".to_string()),
        toughness: Some("6".to_string()),
        rules: Vec::new(),
    };
    let mut state = crate::engine::GameEngine::new(
        GameSetup {
            opening_hand_size: 0,
            players: (1..=2)
                .map(|index| crate::engine::PlayerDeck {
                    cards: vec![filler.clone(); 3],
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                })
                .collect(),
            starting_player: 0,
        },
        7,
    )
    .expect("projection test setup is valid")
    .state()
    .clone();
    let mut exiled = state.players[0].library.pop().expect("a library card");
    exiled.flags.insert("faceDown".to_string(), true);
    let id = exiled.instance_id.clone();
    let mut face_up = state.players[0].library.pop().expect("a library card");
    face_up.instance_id = "face-up-exiled".to_string();
    state.players[0].exile = vec![exiled, face_up];
    if let Some(viewer) = grant_viewer {
        state.rule_modifiers.push(json!({
            "kind": "knownHiddenCard",
            "viewerId": viewer,
            "cardInstanceId": id,
            "zone": "exile",
        }));
    }
    (
        GameSessionView {
            schema_version: "mtg-game-session/v1".to_string(),
            session_id: "projection-test".to_string(),
            revision: 1,
            analytics_recording: false,
            state,
            calculated_stats: BTreeMap::new(),
            cast_costs: BTreeMap::new(),
            target_prompts: BTreeMap::new(),
            chosen_values: BTreeMap::new(),
            library_tops: BTreeMap::new(),
            decision: None,
            playable_cards: None,
            error: None,
            recovered_error: None,
            match_state: None,
        },
        id,
    )
}

#[test]
fn a_face_down_exiled_card_is_shown_only_to_a_viewer_allowed_to_look_at_it() {
    let (view, id) = view_with_face_down_exile(Some("player-1"));
    let owner = project_session_view(view.clone(), "player-1");
    let exile = &owner.state.players[0].exile;
    assert_eq!(exile[0].instance_id, id);
    assert_eq!(exile[0].definition.name, "Hidden Wurm");

    let opponent = project_session_view(view, "player-2");
    let exile = &opponent.state.players[0].exile;
    assert_eq!(exile[0].definition.name, "Hidden card");
    assert_ne!(exile[0].instance_id, id);
    // Still shown as a face-down card; a face-up exiled card stays public.
    assert_eq!(exile[0].flags.get("faceDown"), Some(&true));
    assert_eq!(exile[1].definition.name, "Hidden Wurm");
}

#[test]
fn a_face_down_exiled_card_without_a_grant_is_hidden_from_its_owner_too() {
    let (view, id) = view_with_face_down_exile(None);
    let owner = project_session_view(view, "player-1");
    assert_eq!(
        owner.state.players[0].exile[0].definition.name,
        "Hidden card"
    );
    assert!(
        owner.state.players[0]
            .exile
            .iter()
            .all(|card| card.instance_id != id)
    );
}

#[test]
fn every_viewer_sees_the_card_name_a_permanent_chose_as_it_entered() {
    let (mut view, _) = view_with_face_down_exile(None);
    let mut needle = view.state.players[0].library.pop().expect("a library card");
    needle.definition.name = "Pithing Needle".to_string();
    needle.definition.rules.push(json!({
        "kind": "storedDecisionValue",
        "decisionId": "chosenCardName",
        "value": "Grim Lavamancer",
    }));
    let needle_id = needle.instance_id.clone();
    view.state.players[0].battlefield.push(needle);

    for viewer in ["player-1", "player-2"] {
        let projected = project_session_view(view.clone(), viewer);
        assert_eq!(
            projected.chosen_values[&needle_id]
                .get("chosenCardName")
                .map(String::as_str),
            Some("Grim Lavamancer"),
        );
        let json = serde_json::to_value(&projected).expect("view serializes");
        assert_eq!(
            json["chosenValues"][&needle_id]["chosenCardName"],
            "Grim Lavamancer"
        );
    }
}

#[test]
fn a_hideaway_card_stays_linked_to_its_source_without_leaking_its_identity() {
    // The records Hideaway writes (CR 702.75a, 406.3, 607.2a): the owner's
    // look grant and the link to the source permanent.
    let (mut view, id) = view_with_face_down_exile(Some("player-1"));
    view.state.players[0].exile.truncate(1);
    let definition = view.state.players[0].exile[0].definition.clone();
    view.state.rule_modifiers.push(json!({
        "kind": "exiledWithSource",
        "sourceCardInstanceId": "player-1:spinerock-knoll:9",
        "cardInstanceId": id,
        "returnWhenSourceLeaves": false,
        "lastKnownDefinition": definition,
    }));
    let link = |projected: &GameSessionView| {
        projected
            .state
            .rule_modifiers
            .iter()
            .find(|modifier| modifier["kind"].as_str() == Some("exiledWithSource"))
            .cloned()
            .expect("the link to the source stays in the view")
    };

    let owner = project_session_view(view.clone(), "player-1");
    let owner_link = link(&owner);
    assert_eq!(owner_link["cardInstanceId"].as_str(), Some(id.as_str()));
    assert_eq!(
        owner.state.players[0].exile[0].definition.name,
        "Hidden Wurm"
    );

    let opponent = project_session_view(view, "player-2");
    let placeholder = &opponent.state.players[0].exile[0];
    assert_eq!(placeholder.definition.name, "Hidden card");
    let opponent_link = link(&opponent);
    // The link names the placeholder, so the card is drawn under its source.
    assert_eq!(
        opponent_link["cardInstanceId"].as_str(),
        Some(placeholder.instance_id.as_str())
    );
    assert_eq!(
        opponent_link["sourceCardInstanceId"].as_str(),
        Some("player-1:spinerock-knoll:9")
    );
    // Nothing in the opponent's view names the card or its real id.
    let text = serde_json::to_string(&opponent.state).expect("the view serializes");
    assert!(!text.contains("Hidden Wurm"), "the card's name leaks");
    assert!(!text.contains(&id), "the card's real id leaks");
}

#[test]
fn an_agent_observation_carries_the_engine_calculated_stats_of_a_pumped_creature() {
    let (mut view, _) = view_with_face_down_exile(None);
    let mut wurm = view.state.players[0].library.pop().expect("a library card");
    wurm.instance_id = "pumped-wurm".to_string();
    wurm.counters.insert("+1/+1".to_string(), 2);
    view.state.players[0].battlefield.push(wurm);
    let request = crate::engine::EngineDecisionRequest {
        decided_by_player_id: None,
        id: "priority:1".to_string(),
        kind: crate::engine::DecisionKind::Priority,
        player_id: "player-2".to_string(),
        source_card: None,
        source_card_instance_id: None,
        choice: None,
        options: Vec::new(),
    };

    let observation = project_ai_state(view.state.clone(), &request);

    let stats = &observation.calculated_stats["pumped-wurm"];
    assert_eq!(
        (stats.current_power, stats.current_toughness),
        (Some(8), Some(8))
    );
    let json = serde_json::to_value(&observation).expect("observation serializes");
    assert_eq!(json["calculatedStats"]["pumped-wurm"]["currentPower"], 8);
    assert_eq!(
        json["calculatedStats"]["pumped-wurm"]["currentToughness"],
        8
    );
    // The counters themselves stay engine-owned on the card instance.
    assert_eq!(json["players"][0]["battlefield"][0]["counters"]["+1/+1"], 2);
}

/// A card compiled from its Oracle text, as the Learner's decks are.
fn oracle_definition(
    id: &str,
    name: &str,
    type_line: &str,
    text: &str,
) -> crate::engine::CardDefinition {
    let result = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{0}".to_string()),
        oracle_text: Some(text.to_string()),
        layout: Some("normal".to_string()),
        faces: Vec::new(),
    });
    let face = result.context.faces.first().map(|face| face.id.as_str());
    crate::engine::CardDefinition {
        id: id.to_string(),
        name: name.to_string(),
        type_line: type_line.to_string(),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        // Free, so the test needs no lands.
        mana_cost: "{0}".to_string(),
        power: None,
        toughness: None,
        rules: playable_rules_for_face(&result, face),
    }
}

fn hidden_search_session(
    caster_card: crate::engine::CardDefinition,
) -> (GameSessionManager, GameSessionView) {
    let spark = oracle_definition("spark", "Spark", "Instant", "You gain 1 life.");
    let wastes = crate::engine::CardDefinition {
        id: "wastes".to_string(),
        name: "Wastes".to_string(),
        type_line: "Basic Land".to_string(),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        mana_cost: String::new(),
        power: None,
        toughness: None,
        rules: Vec::new(),
    };
    // The opponent holds Sparks and other cards; its library has both.
    let opponent_cards = (0..16)
        .map(|index| {
            if index % 2 == 0 {
                spark.clone()
            } else {
                wastes.clone()
            }
        })
        .collect();
    let setup = GameSetup {
        opening_hand_size: 7,
        players: vec![
            crate::engine::PlayerDeck {
                cards: vec![caster_card; 16],
                id: "one".to_string(),
                name: "One".to_string(),
                starting_life: 20,
            },
            crate::engine::PlayerDeck {
                cards: opponent_cards,
                id: "two".to_string(),
                name: "Two".to_string(),
                starting_life: 20,
            },
        ],
        starting_player: 0,
    };
    let request: CreateGameSessionRequest = serde_json::from_value(json!({
        "setup": setup,
        "seed": 4_242,
        "humanPlayerIds": ["one", "two"],
        "maxTurns": 20,
        "mulliganEnabled": false,
        "waitTimeoutMs": 30_000,
    }))
    .expect("a two-human session request");
    let manager = GameSessionManager::new();
    let view = manager.create(request).expect("the session starts");
    (manager, view)
}

fn submit_action(
    manager: &GameSessionManager,
    view: &GameSessionView,
    pick: impl Fn(&crate::engine::LegalAction) -> bool,
) -> GameSessionView {
    let decision = view.decision.as_ref().expect("a pending decision");
    let action = decision
        .options
        .iter()
        .find(|action| pick(action))
        .unwrap_or_else(|| {
            panic!(
                "no such action among {:?}",
                decision
                    .options
                    .iter()
                    .map(|action| &action.label)
                    .collect::<Vec<_>>()
            )
        });
    manager
        .submit(
            &view.session_id,
            SubmitGameSessionAction {
                action_id: action.id.clone(),
                card_instance_ids: None,
                card_name: None,
                decision_id: decision.id.clone(),
                open: None,
                close: false,
                pay: None,
                number_value: None,
                revision: view.revision,
            },
        )
        .expect("an offered action resumes the session")
}

fn pass_until(
    manager: &GameSessionManager,
    mut view: GameSessionView,
    done: impl Fn(&GameSessionView) -> bool,
) -> GameSessionView {
    for _ in 0..12 {
        if done(&view) {
            return view;
        }
        view = submit_action(manager, &view, |action| {
            action.kind == crate::engine::ActionKind::PassPriority
        });
    }
    assert!(done(&view), "the session never reached the expected point");
    view
}

/// The opponent casts a Spark, so a Spark lies in its graveyard; then the
/// caster casts `caster_card` on that Spark and waits at the search.
fn search_decision(
    caster_card: crate::engine::CardDefinition,
) -> (GameSessionManager, GameSessionView) {
    let (manager, view) = hidden_search_session(caster_card);
    let view = pass_until(&manager, view, |view| {
        view.decision.as_ref().is_some_and(|decision| {
            decision.player_id == "two"
                && decision
                    .options
                    .iter()
                    .any(|action| action.kind == crate::engine::ActionKind::CastSpell)
        })
    });
    let view = submit_action(&manager, &view, |action| {
        action.kind == crate::engine::ActionKind::CastSpell
    });
    let view = pass_until(&manager, view, |view| {
        view.state.players[1]
            .graveyard
            .iter()
            .any(|card| card.definition.name == "Spark")
            && view.state.stack.is_empty()
            && view
                .decision
                .as_ref()
                .is_some_and(|decision| decision.player_id == "one")
    });
    let view = submit_action(&manager, &view, |action| {
        action.kind == crate::engine::ActionKind::CastSpell
    });
    let view = pass_until(&manager, view, |view| {
        view.decision
            .as_ref()
            .is_some_and(|decision| decision.kind == crate::engine::DecisionKind::ResolutionChoice)
    });
    (manager, view)
}

fn surgical_extraction() -> crate::engine::CardDefinition {
    oracle_definition(
        "surgical-extraction",
        "Surgical Extraction",
        "Instant",
        "Choose target card in a graveyard other than a basic land card. Search its owner's graveyard, hand, and library for any number of cards with the same name as that card and exile them. Then that player shuffles.",
    )
}

/// CR 701.19a: Surgical Extraction's caster looks at the whole hand and
/// library it searches, not only the cards it may exile. Once the spell has
/// resolved the library is hidden again; the hand cards it saw stay known.
#[test]
fn a_searched_hand_and_library_are_shown_to_the_searcher_until_the_search_resolves() {
    thread::Builder::new()
        .stack_size(HTTP_CONNECTION_STACK_SIZE)
        .spawn(|| {
            let (manager, view) = search_decision(surgical_extraction());
            let decision = view
                .decision
                .clone()
                .expect("the search waits for the caster");
            assert_eq!(decision.player_id, "one");
            let Some(crate::engine::DecisionChoice::CardSelection {
                candidate_card_instance_ids,
                ..
            }) = decision.choice.clone()
            else {
                panic!("Surgical Extraction asks for a card selection");
            };

            let caster = project_session_view(view.clone(), "one");
            let opponent = &caster.state.players[1];
            assert!(!opponent.hand.is_empty() && !opponent.library.is_empty());
            for card in opponent.hand.iter().chain(&opponent.library) {
                assert_ne!(card.definition.name, "Hidden card", "{}", card.instance_id);
                assert_eq!(card.flags.get("knownToViewer"), Some(&true));
            }
            // The cards that can be chosen are only the Sparks.
            for id in &candidate_card_instance_ids {
                let card = opponent
                    .hand
                    .iter()
                    .chain(&opponent.library)
                    .chain(&opponent.graveyard)
                    .find(|card| &card.instance_id == id)
                    .expect("each candidate is a projected card");
                assert_eq!(card.definition.name, "Spark");
            }
            assert!(
                opponent
                    .hand
                    .iter()
                    .any(|card| card.definition.name == "Wastes")
                    || opponent
                        .library
                        .iter()
                        .any(|card| card.definition.name == "Wastes")
            );
            // The grant says who sees the cards and for how long.
            let grants = caster
                .state
                .rule_modifiers
                .iter()
                .filter(|modifier| modifier["kind"] == "cardVisibility")
                .collect::<Vec<_>>();
            assert_eq!(grants.len(), 2, "the hand and the library");
            for grant in &grants {
                assert_eq!(grant["viewerId"], "one");
                assert_eq!(grant["playerId"], "two");
                assert_eq!(grant["duration"]["kind"], "whileResolving");
            }

            // Nobody else sees them, nor learns of the grant.
            let other = project_session_view(view.clone(), "two");
            assert!(
                other
                    .state
                    .rule_modifiers
                    .iter()
                    .all(|modifier| modifier["kind"] != "cardVisibility")
            );

            let after = manager
                .submit(
                    &view.session_id,
                    SubmitGameSessionAction {
                        action_id: decision.options[0].id.clone(),
                        card_instance_ids: Some(candidate_card_instance_ids.clone()),
                        card_name: None,
                        decision_id: decision.id.clone(),
                        open: None,
                        close: false,
                        pay: None,
                        number_value: None,
                        revision: view.revision,
                    },
                )
                .expect("the caster exiles every Spark");
            assert!(
                after
                    .state
                    .rule_modifiers
                    .iter()
                    .all(|modifier| modifier["kind"] != "cardVisibility"),
                "the resolution's grant ends with it"
            );
            let caster = project_session_view(after, "one");
            let opponent = &caster.state.players[1];
            assert!(
                opponent
                    .hand
                    .iter()
                    .all(|card| card.definition.name != "Spark")
            );
            // The hand cards the caster saw stay known while they stay in
            // that hand; the shuffled library is hidden again.
            assert!(!opponent.hand.is_empty());
            for card in &opponent.hand {
                assert_eq!(card.definition.name, "Wastes", "{}", card.instance_id);
                assert_eq!(card.flags.get("knownToViewer"), Some(&true));
            }
            assert!(
                opponent
                    .library
                    .iter()
                    .all(|card| card.definition.name == "Hidden card"),
                "the searched library is hidden again"
            );
        })
        .expect("test worker starts")
        .join()
        .expect("test worker passes");
}

/// Surgical Extraction on Mishra's Bauble: a graveyard copy is the target,
/// one copy is in the owner's hand and one in its library.
fn bauble_search_decision() -> (GameSessionManager, GameSessionView) {
    bauble_search_decision_in("free", 0)
}

/// The same position in `game_mode`, each deck padded with `padding` Wastes
/// so it meets that format's deck size.
fn bauble_search_decision_in(
    game_mode: &str,
    padding: usize,
) -> (GameSessionManager, GameSessionView) {
    let bauble = oracle_definition(
        "mishras-bauble",
        "Mishra's Bauble",
        "Artifact",
        "{T}, Sacrifice Mishra's Bauble: Look at the top card of target player's library. Draw a card at the beginning of the next turn's upkeep.",
    );
    let wastes = crate::engine::CardDefinition {
        id: "wastes".to_string(),
        name: "Wastes".to_string(),
        type_line: "Basic Land".to_string(),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        mana_cost: String::new(),
        power: None,
        toughness: None,
        rules: Vec::new(),
    };
    let setup = GameSetup {
        opening_hand_size: 7,
        players: vec![
            crate::engine::PlayerDeck {
                cards: [
                    vec![surgical_extraction(); 4],
                    vec![wastes.clone(); padding],
                ]
                .concat(),
                id: "one".to_string(),
                name: "One".to_string(),
                starting_life: 20,
            },
            crate::engine::PlayerDeck {
                cards: vec![
                    bauble.clone(),
                    bauble.clone(),
                    bauble,
                    wastes.clone(),
                    wastes.clone(),
                    wastes.clone(),
                ]
                .into_iter()
                .chain(vec![wastes; padding])
                .collect(),
                id: "two".to_string(),
                name: "Two".to_string(),
                starting_life: 20,
            },
        ],
        starting_player: 0,
    };
    let request: CreateGameSessionRequest = serde_json::from_value(json!({
        "setup": setup,
        "seed": 4_242,
        "gameMode": game_mode,
        "bestOf": 1,
        "humanPlayerIds": ["one", "two"],
        "maxTurns": 20,
        "waitTimeoutMs": 30_000,
        "position": {
            "turnNumber": 2,
            "activePlayerId": "one",
            "step": "precombatMain",
            "players": [
                {
                    "playerId": "one",
                    "life": 20,
                    "hand": [{ "definitionId": "surgical-extraction" }],
                    "library": [
                        { "definitionId": "surgical-extraction" },
                        { "definitionId": "surgical-extraction" },
                    ],
                },
                {
                    "playerId": "two",
                    "life": 20,
                    "graveyard": [{ "definitionId": "mishras-bauble" }],
                    "hand": [
                        { "definitionId": "mishras-bauble" },
                        { "definitionId": "wastes" },
                    ],
                    "library": [
                        { "definitionId": "wastes" },
                        { "definitionId": "mishras-bauble" },
                        { "definitionId": "wastes" },
                    ],
                },
            ],
        },
    }))
    .expect("a session request from a position");
    let manager = GameSessionManager::new();
    let view = manager.create(request).expect("the session starts");
    let view = submit_action(&manager, &view, |action| {
        action.kind == crate::engine::ActionKind::CastSpell
    });
    let view = pass_until(&manager, view, |view| {
        view.decision
            .as_ref()
            .is_some_and(|decision| decision.kind == crate::engine::DecisionKind::ResolutionChoice)
    });
    (manager, view)
}

fn submit_bauble_selection(
    manager: &GameSessionManager,
    view: &GameSessionView,
    card_instance_ids: Vec<String>,
) -> GameSessionView {
    let decision = view.decision.as_ref().expect("the search waits");
    manager
        .submit(
            &view.session_id,
            SubmitGameSessionAction {
                action_id: decision.options[0].id.clone(),
                card_instance_ids: Some(card_instance_ids),
                card_name: None,
                decision_id: decision.id.clone(),
                open: None,
                close: false,
                pay: None,
                number_value: None,
                revision: view.revision,
            },
        )
        .expect("the caster's selection resolves the search")
}

fn baubles_in(cards: &[crate::engine::CardInstance]) -> usize {
    cards
        .iter()
        .filter(|card| card.definition.name == "Mishra's Bauble")
        .count()
}

/// The caster sees the Bauble in the opponent's hand and the one in its
/// library, may choose both, and choosing both exiles both.
#[test]
fn surgical_extraction_finds_and_exiles_the_baubles_in_hand_and_library() {
    thread::Builder::new()
        .stack_size(HTTP_CONNECTION_STACK_SIZE)
        .spawn(|| {
            let (manager, view) = bauble_search_decision();
            let decision = view.decision.clone().expect("the search waits");
            assert_eq!(decision.player_id, "one");
            let Some(crate::engine::DecisionChoice::CardSelection {
                candidate_card_instance_ids,
                ..
            }) = decision.choice.clone()
            else {
                panic!("Surgical Extraction asks for a card selection");
            };
            let caster = project_session_view(view.clone(), "one");
            let opponent = &caster.state.players[1];
            let hand_bauble = opponent
                .hand
                .iter()
                .find(|card| card.definition.name == "Mishra's Bauble")
                .expect("the caster sees the Bauble in hand");
            let library_bauble = opponent
                .library
                .iter()
                .find(|card| card.definition.name == "Mishra's Bauble")
                .expect("the caster sees the Bauble in the library");
            assert!(candidate_card_instance_ids.contains(&hand_bauble.instance_id));
            assert!(candidate_card_instance_ids.contains(&library_bauble.instance_id));

            let after = submit_bauble_selection(&manager, &view, candidate_card_instance_ids);
            let opponent = &after.state.players[1];
            assert_eq!(baubles_in(&opponent.hand), 0, "the hand Bauble is exiled");
            assert_eq!(
                baubles_in(&opponent.library),
                0,
                "the library Bauble is exiled"
            );
            assert_eq!(baubles_in(&opponent.graveyard), 0, "the target is exiled");
            assert_eq!(baubles_in(&opponent.exile), 3);
            // `Then that player shuffles`: the searched player's library,
            // not the caster's (CR 701.20a).
            let shuffled = after
                .state
                .events
                .iter()
                .filter(|event| event.kind == "zoneShuffled")
                .map(|event| event.player_id.clone())
                .collect::<Vec<_>>();
            assert_eq!(shuffled, vec![Some("two".to_string())]);
            // The record of the search names the searcher and whose library
            // it searched.
            let searches = after
                .state
                .events
                .iter()
                .filter(|event| event.kind == "librarySearched")
                .collect::<Vec<_>>();
            assert_eq!(searches.len(), 1);
            assert_eq!(searches[0].player_id.as_deref(), Some("one"));
            assert_eq!(searches[0].detail["libraryOwnerId"], "two");
        })
        .expect("test worker starts")
        .join()
        .expect("test worker passes");
}

/// "Any number": the caster may choose none, and then nothing is exiled.
#[test]
fn surgical_extraction_exiles_nothing_when_nothing_is_chosen() {
    thread::Builder::new()
        .stack_size(HTTP_CONNECTION_STACK_SIZE)
        .spawn(|| {
            let (manager, view) = bauble_search_decision();
            let after = submit_bauble_selection(&manager, &view, Vec::new());
            let opponent = &after.state.players[1];
            assert_eq!(baubles_in(&opponent.hand), 1);
            assert_eq!(baubles_in(&opponent.library), 1);
            assert_eq!(baubles_in(&opponent.exile), 0);
        })
        .expect("test worker starts")
        .join()
        .expect("test worker passes");
}

/// A Legacy game can start from a position: its rules still see the
/// seven-card opening hand, and the position deals every zone itself.
#[test]
fn a_legacy_game_starts_from_a_position() {
    thread::Builder::new()
        .stack_size(HTTP_CONNECTION_STACK_SIZE)
        .spawn(|| {
            let (_, view) = bauble_search_decision_in("legacy", 56);
            let opponent = &view.state.players[1];
            assert_eq!(opponent.hand.len(), 2);
            assert_eq!(opponent.library.len(), 3);
            assert_eq!(
                view.state.players[0].hand.len(),
                0,
                "Surgical is on the stack"
            );
        })
        .expect("test worker starts")
        .join()
        .expect("test worker passes");
}

/// A seat told only its playable cards: one yes per card, the rest asked step
/// by step once a card is opened, and nothing of it shown to the others.
#[test]
fn a_seat_told_its_playable_cards_opens_one_and_announces_x() {
    thread::Builder::new()
        .stack_size(HTTP_CONNECTION_STACK_SIZE)
        .spawn(|| {
            let mut blaze = oracle_definition(
                "blaze",
                "Blaze",
                "Sorcery",
                "Blaze deals X damage to any target.",
            );
            blaze.mana_cost = "{X}{R}".to_string();
            let mut titan = oracle_definition("titan", "Titan", "Sorcery", "You gain 1 life.");
            titan.mana_cost = "{9}".to_string();
            let mountain = oracle_definition(
                "mountain",
                "Mountain",
                "Basic Land — Mountain",
                "({T}: Add {R}.)",
            );
            let deck = |id: &str| crate::engine::PlayerDeck {
                cards: vec![
                    blaze.clone(),
                    titan.clone(),
                    mountain.clone(),
                    mountain.clone(),
                    mountain.clone(),
                    mountain.clone(),
                ],
                id: id.to_string(),
                name: id.to_string(),
                starting_life: 20,
            };
            let request: CreateGameSessionRequest = serde_json::from_value(json!({
                "setup": {
                    "openingHandSize": 7,
                    "players": [deck("one"), deck("two")],
                    "startingPlayer": 0,
                },
                "seed": 4_242,
                "gameMode": "free",
                "bestOf": 1,
                "humanPlayerIds": ["one", "two"],
                "playableCardPlayerIds": ["one"],
                "maxTurns": 20,
                "waitTimeoutMs": 30_000,
                "position": {
                    "turnNumber": 3,
                    "activePlayerId": "one",
                    "step": "precombatMain",
                    "players": [
                        {
                            "playerId": "one",
                            "life": 20,
                            "hand": [{ "definitionId": "blaze" }, { "definitionId": "titan" }],
                            "battlefield": [
                                { "definitionId": "mountain" },
                                { "definitionId": "mountain" },
                                { "definitionId": "mountain" },
                            ],
                            "library": [{ "definitionId": "mountain" }],
                        },
                        {
                            "playerId": "two",
                            "life": 20,
                            "library": [{ "definitionId": "mountain" }],
                        },
                    ],
                },
            }))
            .expect("a session request from a position");
            let manager = GameSessionManager::new();
            let told = manager.create(request).expect("the session starts");
            let blaze = told.state.players[0].hand[0].instance_id.clone();
            let answer = |view: &GameSessionView, fields: serde_json::Value| {
                let mut submission = json!({
                    "decisionId": view.decision.as_ref().expect("a decision").id,
                    "revision": view.revision,
                });
                submission
                    .as_object_mut()
                    .unwrap()
                    .extend(fields.as_object().unwrap().clone());
                let submission: SubmitGameSessionAction =
                    serde_json::from_value(submission).expect("a submission");
                manager.submit(&view.session_id, submission)
            };
            let casts = |view: &GameSessionView| {
                view.decision
                    .as_ref()
                    .unwrap()
                    .options
                    .iter()
                    .filter(|action| action.kind == crate::engine::ActionKind::CastSpell)
                    .cloned()
                    .collect::<Vec<_>>()
            };

            let cards = told.playable_cards.clone().expect("the playable cards");
            let named = cards
                .cards
                .iter()
                .filter(|card| !card.mana_only)
                .map(|card| (card.card_instance_id.as_str(), card.cast_cost.as_deref()))
                .collect::<Vec<_>>();
            assert_eq!(named, [(blaze.as_str(), Some("{X}{R}"))]);
            assert_eq!(cards.cards.len(), 4, "and three Mountains, for mana only");
            assert_eq!(cards.opened, None);
            assert_eq!(casts(&told), []);
            assert!(
                super::project_session_view(told.clone(), "two")
                    .playable_cards
                    .is_none()
            );

            let opened = answer(&told, json!({ "open": { "cardInstanceId": blaze } })).unwrap();
            let shown = opened
                .playable_cards
                .clone()
                .unwrap()
                .opened
                .expect("opened");
            assert_eq!(shown.card_instance_id, blaze);
            assert_eq!(shown.numbers.len(), 1);
            assert_eq!(shown.numbers[0].decision_id, "xValue");
            assert_eq!(shown.numbers[0].minimum, Some(0));

            let x = |value: i32| {
                json!({ "open": {
                    "cardInstanceId": blaze,
                    "choices": { "decisions": { "xValue": value } },
                } })
            };
            let refused = answer(&opened, x(7)).unwrap();
            let after = refused.playable_cards.clone().unwrap();
            assert_eq!(after.refusal, Some("illegalNumber"));
            assert_eq!(after.opened.expect("still open").card_instance_id, blaze);

            let closed = answer(&refused, json!({ "close": true })).unwrap();
            let after = closed.playable_cards.clone().unwrap();
            assert_eq!((after.opened, after.refusal), (None, None));
            assert_eq!(after.cards, cards.cards);
            assert_eq!(casts(&closed), []);
            assert_eq!(closed.state.players[0], told.state.players[0]);

            let announced = answer(&closed, x(2)).unwrap();
            let offered = casts(&announced);
            assert_eq!(offered.len(), 2, "one per player it can target");
            assert!(offered.iter().all(|cast| cast.decisions["xValue"] == 2));
            assert!(answer(&announced, json!({ "actionId": "nothing" })).is_err());
            let cast = answer(&announced, json!({ "actionId": offered[0].id })).unwrap();
            // Nobody can answer it: it resolves for the X announced.
            let life = cast.state.players.iter().map(|player| player.life);
            assert_eq!(life.sum::<i32>(), 38);
            assert!(
                cast.state.players[0]
                    .hand
                    .iter()
                    .all(|card| card.instance_id != blaze)
            );
        })
        .expect("test worker starts")
        .join()
        .expect("test worker passes");
}

/// CR 724.4-724.5: whoever controls a player gets that player's decision and
/// sees their hand, but not the cards they own outside the game.
#[test]
fn a_controlled_players_decision_and_hand_go_to_the_controller() {
    let (_, mut view) = hidden_search_session(oracle_definition(
        "spark",
        "Spark",
        "Instant",
        "You gain 1 life.",
    ));
    let sideboard_card = view.state.players[0].library[0].clone();
    view.state.players[0].sideboard = vec![sideboard_card];
    let decision = view.decision.as_mut().expect("a pending decision");
    assert_eq!(decision.player_id, "one");
    decision.decided_by_player_id = Some("two".to_string());
    view.state.rule_modifiers.push(json!({
        "kind": "playerControl",
        "controllerId": "two",
        "playerId": "one",
        "window": "nextTurn",
        "createdAt": 1,
    }));
    let named = |view: &GameSessionView| {
        view.state.players[0]
            .hand
            .iter()
            .filter(|card| card.definition.name == "Spark")
            .count()
    };
    let held = view.state.players[0].hand.len();
    assert!(held > 0);

    let controller = project_session_view(view.clone(), "two");
    let decision = controller.decision.as_ref().expect("the controller's");
    assert_eq!(decision.player_id, "one");
    assert_eq!(decision.deciding_player_id(), "two");
    assert_eq!(named(&controller), held);
    assert_ne!(
        controller.state.players[0].sideboard[0].definition.name,
        "Spark"
    );

    let controlled = project_session_view(view, "one");
    assert!(controlled.decision.is_none());
    assert_eq!(named(&controlled), held);
    assert_ne!(
        controlled.state.players[1].hand[0].definition.name, "Spark",
        "the controlled player learns nothing of the controller"
    );
}

const LOOK_AT_TOP: &str = "You may look at the top card of your library any time.";
const TOP_REVEALED: &str = "Play with the top card of your library revealed.";

/// Player 1 controls one permanent for each text of `texts`; each library
/// holds four distinct cards, its last one on top.
fn view_with_library_tops(texts: &[&str]) -> GameSessionView {
    let (mut view, _) = view_with_face_down_exile(None);
    let model = view.state.players[0].exile.remove(0);
    for player in &mut view.state.players {
        player.exile.clear();
        player.library = (0..4)
            .map(|index| {
                let mut card = model.clone();
                card.instance_id = format!("{}:library:{index}", player.id);
                card.definition.name = format!("Card {index}");
                card.flags.clear();
                card
            })
            .collect();
    }
    for (index, text) in texts.iter().enumerate() {
        let mut permanent = model.clone();
        permanent.instance_id = format!("source-{index}");
        permanent.definition =
            oracle_definition("source", &format!("Source {index}"), "Artifact", text).into();
        permanent.flags.clear();
        view.state.players[0].battlefield.push(permanent);
    }
    view
}

/// The names of the cards of `owner`'s library that `viewer` sees.
fn seen_library(view: &GameSessionView, viewer: &str, owner: usize) -> Vec<String> {
    project_session_view(view.clone(), viewer).state.players[owner]
        .library
        .iter()
        .filter(|card| card.flags.get("knownToViewer") == Some(&true))
        .map(|card| card.definition.name.clone())
        .collect()
}

/// CR 401.5: only the controller sees the top card it may look at any time.
#[test]
fn a_top_card_to_look_at_any_time_is_shown_to_its_controller_only() {
    let view = view_with_library_tops(&[LOOK_AT_TOP]);
    assert_eq!(seen_library(&view, "player-1", 0), ["Card 3"]);
    assert!(seen_library(&view, "player-2", 0).is_empty());
    assert!(seen_library(&view, "player-1", 1).is_empty());
    assert!(seen_library(&view, "player-2", 1).is_empty());

    // The opponent gets a placeholder: neither the name nor the real id.
    let opponent = project_session_view(view.clone(), "player-2");
    let top = opponent.state.players[0].library.last().expect("a library");
    assert_eq!(top.definition.name, "Hidden card");
    assert_ne!(top.instance_id, "player-1:library:3");

    // An agent decides from the same view.
    let request = |player: &str| crate::engine::EngineDecisionRequest {
        decided_by_player_id: None,
        id: "priority:1".to_string(),
        kind: crate::engine::DecisionKind::Priority,
        player_id: player.to_string(),
        source_card: None,
        source_card_instance_id: None,
        choice: None,
        options: Vec::new(),
    };
    let top_name = |player: &str| {
        project_ai_state(view.state.clone(), &request(player)).players[0]
            .library
            .last()
            .map(|card| card.definition.name.clone())
    };
    assert_eq!(top_name("player-1").as_deref(), Some("Card 3"));
    assert_eq!(top_name("player-2").as_deref(), Some("Hidden card"));
}

/// CR 401.5: a revealed top card is public, also beside a private look.
#[test]
fn a_revealed_top_card_is_shown_to_every_player() {
    for texts in [&[TOP_REVEALED][..], &[LOOK_AT_TOP, TOP_REVEALED][..]] {
        let view = view_with_library_tops(texts);
        assert_eq!(seen_library(&view, "player-1", 0), ["Card 3"]);
        assert_eq!(seen_library(&view, "player-2", 0), ["Card 3"]);
        assert!(seen_library(&view, "player-1", 1).is_empty());
    }
}

/// The card shown is the one on top now, one card however many permanents
/// show it, and none once the last of them has lost its ability or left.
#[test]
fn the_shown_top_card_follows_the_library_and_the_ability() {
    let mut view = view_with_library_tops(&[LOOK_AT_TOP, LOOK_AT_TOP]);
    assert_eq!(seen_library(&view, "player-1", 0), ["Card 3"]);

    // Drawn, milled or shuffled away: the next one shows, the old one hides.
    let old_top = view.state.players[0].library.pop().expect("a library");
    assert_eq!(seen_library(&view, "player-1", 0), ["Card 2"]);
    view.state.players[0].library.insert(0, old_top);
    assert_eq!(seen_library(&view, "player-1", 0), ["Card 2"]);

    // One of the two loses its abilities, then the other leaves.
    view.state.rule_modifiers.push(json!({
        "kind": "loseAllAbilities",
        "cardInstanceId": "source-0",
    }));
    assert_eq!(seen_library(&view, "player-1", 0), ["Card 2"]);
    view.state.players[0].battlefield.truncate(1);
    assert!(seen_library(&view, "player-1", 0).is_empty());
    view.state.rule_modifiers.clear();
    assert_eq!(seen_library(&view, "player-1", 0), ["Card 2"]);

    view.state.players[0].library.clear();
    assert!(seen_library(&view, "player-1", 0).is_empty());
}

/// A local table reads the whole state: the view tells it whose top it shows.
#[test]
fn a_view_names_the_libraries_that_show_their_top_card() {
    let view = view_with_library_tops(&[LOOK_AT_TOP]);
    let json = serde_json::to_value(project_session_view(view, "player-1")).expect("serializes");
    assert_eq!(json["libraryTops"], json!({ "player-1": "owner" }));
    let view = view_with_library_tops(&[TOP_REVEALED]);
    let json = serde_json::to_value(project_session_view(view, "player-1")).expect("serializes");
    assert_eq!(json["libraryTops"], json!({ "player-1": "everyone" }));
    let view = view_with_library_tops(&[]);
    let json = serde_json::to_value(project_session_view(view, "player-1")).expect("serializes");
    assert!(json.get("libraryTops").is_none());
}

/// The payment a told seat is asked for, and answers, over the wire.
#[test]
fn a_told_seat_pays_with_the_land_it_names() {
    thread::Builder::new()
        .stack_size(HTTP_CONNECTION_STACK_SIZE)
        .spawn(|| {
            let mut scout = oracle_definition("scout", "Test Scout", "Sorcery", "You gain 1 life.");
            scout.mana_cost = "{G}".to_string();
            let forest =
                oracle_definition("forest", "Forest", "Basic Land — Forest", "({T}: Add {G}.)");
            let grove = oracle_definition(
                "grove",
                "Test Grove",
                "Land — Swamp Forest",
                "({T}: Add {B} or {G}.)",
            );
            let deck = |id: &str| crate::engine::PlayerDeck {
                cards: vec![scout.clone(), grove.clone(), forest.clone(), forest.clone()],
                id: id.to_string(),
                name: id.to_string(),
                starting_life: 20,
            };
            let request: CreateGameSessionRequest = serde_json::from_value(json!({
                "setup": {
                    "openingHandSize": 7,
                    "players": [deck("one"), deck("two")],
                    "startingPlayer": 0,
                },
                "seed": 4_242,
                "gameMode": "free",
                "bestOf": 1,
                "humanPlayerIds": ["one", "two"],
                "playableCardPlayerIds": ["one"],
                "maxTurns": 20,
                "waitTimeoutMs": 30_000,
                "position": {
                    "turnNumber": 3,
                    "activePlayerId": "one",
                    "step": "precombatMain",
                    "players": [
                        {
                            "playerId": "one",
                            "life": 20,
                            "hand": [{ "definitionId": "scout" }],
                            "battlefield": [
                                { "definitionId": "forest" },
                                { "definitionId": "grove" },
                            ],
                            "library": [{ "definitionId": "forest" }],
                        },
                        {
                            "playerId": "two",
                            "life": 20,
                            "library": [{ "definitionId": "forest" }],
                        },
                    ],
                },
            }))
            .expect("a session request from a position");
            let manager = GameSessionManager::new();
            let told = manager.create(request).expect("the session starts");
            let scout = told.state.players[0].hand[0].instance_id.clone();
            let grove = told.state.players[0].battlefield[1].instance_id.clone();
            let answer = |view: &GameSessionView, mut submission: serde_json::Value| {
                submission["decisionId"] = json!(view.decision.as_ref().expect("a decision").id);
                submission["revision"] = json!(view.revision);
                let submission: SubmitGameSessionAction =
                    serde_json::from_value(submission).expect("a submission");
                manager.submit(&view.session_id, submission)
            };
            let shown = |view: &GameSessionView| {
                serde_json::to_value(view.playable_cards.as_ref().expect("told")).unwrap()
            };

            let opened = answer(&told, json!({ "open": { "cardInstanceId": scout } })).unwrap();
            assert!(shown(&opened)["opened"].get("payment").is_none());
            let cast = opened
                .decision
                .as_ref()
                .unwrap()
                .options
                .iter()
                .find(|action| action.kind == crate::engine::ActionKind::CastSpell)
                .expect("the cast")
                .id
                .clone();
            // One answer at a time.
            let both = json!({ "actionId": cast, "pay": { "actionId": cast } });
            assert!(answer(&opened, both).is_err());

            let asked = answer(&opened, json!({ "pay": { "actionId": cast } })).unwrap();
            let payment = shown(&asked)["opened"]["payment"].clone();
            assert_eq!(payment["actionId"], json!(cast));
            assert_eq!(payment["cost"], "{G}");
            assert_eq!(
                (&payment["paid"], &payment["steps"]),
                (&json!([]), &json!([]))
            );
            let sources = payment["sources"].as_array().expect("sources");
            assert_eq!(sources.len(), 2, "{payment}");
            assert_eq!(sources[1]["cardInstanceId"], json!(grove));
            assert_eq!(sources[1]["mana"], json!(["G"]));
            assert_eq!(asked.state.players[0], told.state.players[0]);

            let wrong = json!({ "pay": { "actionId": cast, "steps": ["mana:nothing:0"] } });
            let refused = answer(&asked, wrong).unwrap();
            assert!(shown(&refused)["refusal"].is_string());
            assert_eq!(refused.state.players[0], told.state.players[0]);

            let chosen = json!({
                "pay": { "actionId": cast, "steps": [sources[1]["actionId"]] },
            });
            let paid = answer(&refused, chosen).unwrap();
            let player = &paid.state.players[0];
            assert!(player.hand.is_empty());
            let tapped = player
                .battlefield
                .iter()
                .filter(|permanent| permanent.tapped)
                .map(|permanent| permanent.instance_id.as_str())
                .collect::<Vec<_>>();
            assert_eq!(tapped, [grove.as_str()]);
        })
        .expect("test worker starts")
        .join()
        .expect("test worker passes");
}

/// Heritage Druid pays for Craterhoof Behemoth over the wire: every permanent
/// that can pay is offered, the seat names the three Elves, and it is told
/// what they paid and what is left.
#[test]
fn a_told_seat_names_the_elves_that_pay_for_a_behemoth() {
    thread::Builder::new()
        .stack_size(HTTP_CONNECTION_STACK_SIZE)
        .spawn(|| {
            let creature = |id: &str, name: &str, kind: &str, size: &str, cost: &str, text: &str| {
                let type_line = format!("Creature \u{2014} {kind}");
                let mut card = oracle_definition(id, name, &type_line, text);
                card.mana_cost = cost.to_string();
                card.power = Some(size.to_string());
                card.toughness = Some(size.to_string());
                card
            };
            let cards = vec![
                creature(
                    "hoof",
                    "Craterhoof Behemoth",
                    "Beast",
                    "5",
                    "{5}{G}{G}{G}",
                    "Haste\nWhen Craterhoof Behemoth enters the battlefield, creatures you control gain trample and get +X/+X until end of turn, where X is the number of creatures you control.",
                ),
                creature(
                    "druid",
                    "Heritage Druid",
                    "Elf Druid",
                    "1",
                    "{G}",
                    "Tap three untapped Elves you control: Add {G}{G}{G}.",
                ),
                creature("mystic", "Elvish Mystic", "Elf Druid", "1", "{G}", "{T}: Add {G}."),
                creature(
                    "visionary",
                    "Elvish Visionary",
                    "Elf Shaman",
                    "1",
                    "{1}{G}",
                    "When Elvish Visionary enters the battlefield, draw a card.",
                ),
                creature(
                    "sentinel",
                    "Nettle Sentinel",
                    "Elf Warrior",
                    "2",
                    "{G}",
                    "Nettle Sentinel doesn't untap during your untap step.\nWhenever you cast a green spell, you may untap Nettle Sentinel.",
                ),
                creature("elite", "Dwynen's Elite", "Elf Warrior", "2", "{1}{G}", ""),
                creature("bears", "Grizzly Bears", "Bear", "2", "{1}{G}", ""),
                oracle_definition("forest", "Forest", "Basic Land \u{2014} Forest", "({T}: Add {G}.)"),
            ];
            let deck = |id: &str| crate::engine::PlayerDeck {
                cards: [cards.clone(), vec![cards[7].clone(); 5]].concat(),
                id: id.to_string(),
                name: id.to_string(),
                starting_life: 20,
            };
            let named = |ids: &[&str]| {
                ids.iter()
                    .map(|id| json!({ "definitionId": id }))
                    .collect::<Vec<_>>()
            };
            let request: CreateGameSessionRequest = serde_json::from_value(json!({
                "setup": {
                    "openingHandSize": 7,
                    "players": [deck("one"), deck("two")],
                    "startingPlayer": 0,
                },
                "seed": 4_242,
                "gameMode": "free",
                "bestOf": 1,
                "humanPlayerIds": ["one", "two"],
                "playableCardPlayerIds": ["one"],
                "maxTurns": 20,
                "waitTimeoutMs": 30_000,
                "position": {
                    "turnNumber": 6,
                    "activePlayerId": "one",
                    "step": "precombatMain",
                    "players": [
                        {
                            "playerId": "one",
                            "life": 20,
                            "hand": named(&["hoof"]),
                            "battlefield": named(&[
                                "forest", "forest", "forest", "forest", "forest",
                                "druid", "mystic", "visionary", "sentinel", "elite",
                            ]),
                            "library": named(&["forest"]),
                        },
                        {
                            "playerId": "two",
                            "life": 20,
                            "battlefield": named(&["bears"]),
                            "library": named(&["forest"]),
                        },
                    ],
                },
            }))
            .expect("a session request from a position");
            let manager = GameSessionManager::new();
            let told = manager.create(request).expect("the session starts");
            let hoof = told.state.players[0].hand[0].instance_id.clone();
            let board = told.state.players[0]
                .battlefield
                .iter()
                .map(|permanent| permanent.instance_id.clone())
                .collect::<Vec<_>>();
            let answer = |view: &GameSessionView, mut submission: serde_json::Value| {
                submission["decisionId"] = json!(view.decision.as_ref().expect("a decision").id);
                submission["revision"] = json!(view.revision);
                let submission: SubmitGameSessionAction =
                    serde_json::from_value(submission).expect("a submission");
                manager.submit(&view.session_id, submission)
            };
            let payment = |view: &GameSessionView| {
                serde_json::to_value(view.playable_cards.as_ref().expect("told")).unwrap()["opened"]
                    ["payment"]
                    .clone()
            };
            let payers = |payment: &serde_json::Value| {
                payment["sources"]
                    .as_array()
                    .expect("sources")
                    .iter()
                    .map(|source| source["cardInstanceId"].as_str().unwrap().to_string())
                    .collect::<std::collections::BTreeSet<_>>()
            };

            let opened = answer(&told, json!({ "open": { "cardInstanceId": hoof } })).unwrap();
            let cast = opened
                .decision
                .as_ref()
                .unwrap()
                .options
                .iter()
                .find(|action| action.kind == crate::engine::ActionKind::CastSpell)
                .expect("the cast")
                .id
                .clone();
            let asked = answer(&opened, json!({ "pay": { "actionId": cast } })).unwrap();
            let start = payment(&asked);
            assert_eq!(start["cost"], "{5}{G}{G}{G}");
            // The Forests, the Druid and the Mystic.
            assert_eq!(payers(&start), board[..7].iter().cloned().collect());

            let druid = start["sources"]
                .as_array()
                .unwrap()
                .iter()
                .find(|source| source["cardInstanceId"] == json!(board[5]))
                .expect("the Druid can pay");
            assert_eq!(druid["taps"], 3);
            assert_eq!(druid["tappable"].as_array().unwrap().len(), 5);
            let step = format!(
                "{}={},{},{}",
                druid["actionId"].as_str().unwrap(),
                board[5],
                board[8],
                board[9]
            );
            let paid = answer(&asked, json!({ "pay": { "actionId": cast, "steps": [step] } }))
                .unwrap();
            let after = payment(&paid);
            assert_eq!(after["paid"], json!(["G", "G", "G"]));
            assert_eq!(after["costLeft"], "{5}");
            assert_eq!(
                after["steps"][0]["tapped"],
                json!([board[5], board[8], board[9]])
            );
            let mut left = board[..5].to_vec();
            left.push(board[6].clone());
            assert_eq!(payers(&after), left.into_iter().collect());
            // Nothing is tapped before the payment is whole.
            assert_eq!(paid.state.players[0], told.state.players[0]);
        })
        .expect("test worker starts")
        .join()
        .expect("test worker passes");
}

/// Goblin Charbelcher reveals seven cards, whose 5040 orders are not listed:
/// an answer that is not an order of them is refused, the question stands,
/// and any order is then accepted.
#[test]
fn seven_revealed_cards_go_to_the_bottom_in_the_order_submitted() {
    thread::Builder::new()
        .stack_size(HTTP_CONNECTION_STACK_SIZE)
        .spawn(|| {
            let belcher = oracle_definition(
                "goblin-charbelcher",
                "Goblin Charbelcher",
                "Artifact",
                "{3}, {T}: Reveal cards from the top of your library until you reveal a land card. Goblin Charbelcher deals damage equal to the number of nonland cards revealed this way to any target. If the revealed land card was a Mountain, Goblin Charbelcher deals double that damage instead. Put the revealed cards on the bottom of your library in any order.",
            );
            let field = oracle_definition("quiet-field", "Quiet Field", "Land", "{T}: Add {C}.");
            let relic = oracle_definition("quiet-relic", "Quiet Relic", "Artifact", "{T}: Add {C}.");
            let deck = |id: &str| crate::engine::PlayerDeck {
                cards: [
                    vec![belcher.clone()],
                    vec![field.clone(); 6],
                    vec![relic.clone(); 9],
                ]
                .concat(),
                id: id.to_string(),
                name: id.to_string(),
                starting_life: 20,
            };
            let setup = GameSetup {
                opening_hand_size: 7,
                players: vec![deck("one"), deck("two")],
                starting_player: 0,
            };
            let named = |id: &str, count: usize| vec![json!({ "definitionId": id }); count];
            let library = [
                named("quiet-relic", 6),
                named("quiet-field", 1),
                named("quiet-relic", 3),
            ]
            .concat();
            let battlefield =
                [named("goblin-charbelcher", 1), named("quiet-field", 3)].concat();
            let request: CreateGameSessionRequest = serde_json::from_value(json!({
                "setup": setup,
                "seed": 4_242,
                "gameMode": "free",
                "bestOf": 1,
                "humanPlayerIds": ["one", "two"],
                "maxTurns": 20,
                "waitTimeoutMs": 30_000,
                "position": {
                    "turnNumber": 3,
                    "activePlayerId": "one",
                    "step": "precombatMain",
                    "players": [
                        {
                            "playerId": "one",
                            "life": 20,
                            "battlefield": battlefield,
                            "library": library,
                        },
                        { "playerId": "two", "life": 20, "library": named("quiet-relic", 4) },
                    ],
                },
            }))
            .expect("a session request from a position");
            let manager = GameSessionManager::new();
            let view = manager.create(request).expect("the session starts");
            let view = submit_action(&manager, &view, |action| {
                action.label.contains("Goblin Charbelcher")
                    && action.targets.values().any(|target| {
                        matches!(target, crate::engine::TargetRef::Player { player_id } if player_id == "two")
                    })
            });
            let view = pass_until(&manager, view, |view| {
                view.decision.as_ref().is_some_and(|decision| {
                    decision.kind == crate::engine::DecisionKind::ResolutionChoice
                })
            });
            let decision = view.decision.clone().expect("the order is asked");
            let Some(crate::engine::DecisionChoice::CardOrder {
                card_instance_ids, ..
            }) = decision.choice.clone()
            else {
                panic!("Goblin Charbelcher asks for an order: {decision:?}");
            };
            assert_eq!(card_instance_ids.len(), 7);
            assert_eq!(decision.options.len(), 2);

            let submit = |cards: Vec<String>| {
                manager.submit(
                    &view.session_id,
                    SubmitGameSessionAction {
                        action_id: decision.options[0].id.clone(),
                        card_instance_ids: Some(cards),
                        card_name: None,
                        decision_id: decision.id.clone(),
                        open: None,
                        close: false,
                        pay: None,
                        number_value: None,
                        revision: view.revision,
                    },
                )
            };
            let mut repeated = card_instance_ids.clone();
            repeated[6] = repeated[0].clone();
            let mut foreign = card_instance_ids.clone();
            foreign[6] = view.state.players[1].library[0].instance_id.clone();
            for wrong in [card_instance_ids[..6].to_vec(), repeated, foreign] {
                assert!(submit(wrong).is_err());
            }

            let order = [3, 0, 6, 2, 5, 1, 4].map(|place: usize| card_instance_ids[place].clone());
            let after = submit(order.to_vec()).expect("any order is accepted");
            assert!(after.error.is_none(), "{:?}", after.error);
            assert_eq!(after.state.players[1].life, 14);
            // The bottom of a library is the start of its cards.
            let bottom = after.state.players[0].library[..7]
                .iter()
                .map(|card| card.instance_id.clone())
                .collect::<Vec<_>>();
            assert_eq!(bottom, order);
        })
        .expect("test worker starts")
        .join()
        .expect("test worker passes");
}
