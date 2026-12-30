//! Exploration copies of a game session: forks and imposed chance
//! (synthetic cards only).

use mtg_engine::engine::{
    ActionKind, CardDefinition, DecisionKind, GameSetup, GameStep, PlayerDeck,
};
use mtg_engine::http::route_json;
use mtg_engine::session::{
    CreateGameSessionRequest, ForkGameSessionRequest, GameSessionManager, GameSessionView,
    SubmitGameSessionAction,
};
use serde_json::{Value, json};

fn card(id: &str, name: &str, type_line: &str) -> CardDefinition {
    CardDefinition {
        id: id.to_string(),
        name: name.to_string(),
        type_line: type_line.to_string(),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        mana_cost: String::new(),
        power: None,
        toughness: None,
        rules: Vec::new(),
    }
}

fn setup() -> GameSetup {
    let deck = |id: &str| PlayerDeck {
        id: id.to_string(),
        name: id.to_string(),
        starting_life: 20,
        cards: vec![
            card("alpha", "Alpha Land", "Land"),
            card("alpha", "Alpha Land", "Land"),
            card("beta", "Beta Land", "Land"),
            card("beta", "Beta Land", "Land"),
            card("gamma", "Gamma Land", "Land"),
        ],
    };
    GameSetup {
        players: vec![deck("p1"), deck("p2")],
        opening_hand_size: 0,
        starting_player: 0,
    }
}

/// The first player's main phase; the second player's library holds one
/// Alpha (top), two Betas and one Gamma, and it draws next turn. Seats with
/// nothing but a pass skip their priority, so the first player holds a land.
fn request() -> CreateGameSessionRequest {
    let library = json!([
        { "definitionId": "alpha" }, { "definitionId": "beta" },
        { "definitionId": "beta" }, { "definitionId": "gamma" }
    ]);
    serde_json::from_value(json!({
        "setup": setup(),
        "seed": 3,
        "maxTurns": 3,
        "recordAnalytics": false,
        "humanPlayerIds": ["p1", "p2"],
        "position": {
            "turnNumber": 1,
            "activePlayerId": "p1",
            "step": "precombatMain",
            "players": [
                // A land to play keeps the first player's decision in turn 1.
                { "playerId": "p1", "life": 20, "library": library,
                  "hand": [{ "definitionId": "alpha" }] },
                { "playerId": "p2", "life": 20, "library": library }
            ]
        }
    }))
    .expect("the request deserializes")
}

fn answer(
    manager: &GameSessionManager,
    view: &GameSessionView,
    pick: impl Fn(&mtg_engine::engine::LegalAction) -> bool,
) -> GameSessionView {
    let decision = view
        .decision
        .as_ref()
        .expect("the session awaits a decision");
    let action = decision
        .options
        .iter()
        .find(|action| pick(action))
        .unwrap_or_else(|| panic!("no wanted action in {:?}", decision.options));
    manager
        .submit(
            &view.session_id,
            SubmitGameSessionAction {
                revision: view.revision,
                decision_id: decision.id.clone(),
                action_id: action.id.clone(),
                open: None,
                close: false,
                pay: None,
                number_value: None,
                card_instance_ids: None,
                card_name: None,
            },
        )
        .expect("an offered action resumes the session")
}

/// Passes every decision until `stop` holds or a chance decision appears.
fn pass_until(
    manager: &GameSessionManager,
    mut view: GameSessionView,
    stop: impl Fn(&GameSessionView) -> bool,
) -> GameSessionView {
    for _ in 0..60 {
        let Some(decision) = view.decision.as_ref() else {
            return view;
        };
        if stop(&view) || decision.kind == DecisionKind::Chance {
            return view;
        }
        view = answer(manager, &view, |action| {
            matches!(
                action.kind,
                ActionKind::PassPriority | ActionKind::FinishAttackers | ActionKind::FinishBlockers
            )
        });
    }
    panic!("the game did not reach the expected decision");
}

fn hand_names(view: &GameSessionView, player: usize) -> Vec<String> {
    view.state.players[player]
        .hand
        .iter()
        .map(|card| card.definition.name.clone())
        .collect()
}

fn in_second_players_turn(view: &GameSessionView) -> bool {
    view.state.turn_number == 2 && view.state.step != GameStep::Untap
}

#[test]
fn a_changed_copy_leaves_the_original_equal_to_its_snapshot() {
    let manager = GameSessionManager::new();
    let original = manager.create(request()).expect("the session starts");
    let snapshot = serde_json::to_value(&original).unwrap();

    let copy = manager
        .fork(
            &original.session_id,
            ForkGameSessionRequest {
                impose_chance: false,
            },
        )
        .expect("a session awaiting a decision can be copied");
    assert_ne!(copy.session_id, original.session_id);
    assert_eq!(copy.state, original.state);
    assert_eq!(copy.decision, original.decision);

    // The copy plays into the next turn and draws.
    let copy = pass_until(&manager, copy, in_second_players_turn);
    assert_eq!(copy.state.turn_number, 2);
    assert_eq!(
        hand_names(&copy, 1),
        ["Alpha Land"],
        "a plain copy draws the top card"
    );

    let unchanged = manager.view(&original.session_id).unwrap();
    assert_eq!(serde_json::to_value(&unchanged).unwrap(), snapshot);

    // The original still plays on its own, and a copy is discarded cheaply.
    answer(&manager, &unchanged, |action| {
        action.kind == ActionKind::PassPriority
    });
    manager
        .remove(&copy.session_id)
        .expect("a copy can be discarded");
    assert!(manager.view(&copy.session_id).is_err());
}

#[test]
fn a_copy_of_a_copy_replays_its_inputs() {
    let manager = GameSessionManager::new();
    let original = manager.create(request()).expect("the session starts");
    let first = manager
        .fork(&original.session_id, ForkGameSessionRequest::default())
        .unwrap();
    let advanced = answer(&manager, &first, |action| {
        action.kind == ActionKind::PassPriority
    });
    let second = manager
        .fork(&advanced.session_id, ForkGameSessionRequest::default())
        .expect("a copy that received inputs can be copied");
    assert_eq!(second.state, advanced.state);
    assert_eq!(second.decision, advanced.decision);
}

#[test]
fn an_imposed_draw_gives_the_named_card() {
    let manager = GameSessionManager::new();
    let original = manager.create(request()).expect("the session starts");
    let copy = manager
        .fork(&original.session_id, ForkGameSessionRequest::default())
        .unwrap();

    let view = pass_until(&manager, copy, |_| false);
    let decision = view.decision.as_ref().expect("a decision is pending");
    assert_eq!(decision.kind, DecisionKind::Chance);
    assert_eq!(decision.player_id, "p2");
    let outcomes = decision
        .options
        .iter()
        .map(|action| {
            (
                action.decisions["chanceOutcome"]
                    .as_str()
                    .unwrap()
                    .to_string(),
                action.decisions["chanceWeight"].as_u64().unwrap(),
                action.decisions["chanceTotal"].as_u64().unwrap(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        outcomes,
        [
            ("Alpha Land".to_string(), 1, 4),
            ("Beta Land".to_string(), 2, 4),
            ("Gamma Land".to_string(), 1, 4),
        ],
        "the decision lists the library's composition"
    );

    // Gamma is the bottom card: only an imposed draw can give it.
    let drawn = answer(&manager, &view, |action| {
        action.decisions["chanceOutcome"] == json!("Gamma Land")
    });
    assert_eq!(hand_names(&drawn, 1), ["Gamma Land"]);
    assert_eq!(drawn.state.players[1].library.len(), 3);
    // The original never left its decision.
    assert_eq!(
        manager.view(&original.session_id).unwrap().state,
        original.state
    );
}

#[test]
fn a_normal_game_draws_without_imposed_chance() {
    let manager = GameSessionManager::new();
    let original = manager.create(request()).expect("the session starts");
    let view = pass_until(&manager, original, in_second_players_turn);
    assert_ne!(
        view.decision.as_ref().map(|decision| decision.kind.clone()),
        Some(DecisionKind::Chance)
    );
    assert_eq!(
        hand_names(&view, 1),
        ["Alpha Land"],
        "the draw takes the top card"
    );
}

#[test]
fn the_http_view_carries_a_state_fingerprint_shared_by_its_copy() {
    let created = route_json(
        "POST",
        "/game/sessions",
        &serde_json::to_string(&request()).unwrap(),
    );
    assert_eq!(created.status, 200, "{}", created.body);
    let created: Value = serde_json::from_str(&created.body).unwrap();
    let session_id = created["sessionId"].as_str().unwrap();
    let fingerprint = created["stateFingerprint"].as_str().unwrap().to_string();
    assert_eq!(fingerprint.len(), 16);

    let copy = route_json("POST", &format!("/game/sessions/{session_id}/fork"), "");
    assert_eq!(copy.status, 200, "{}", copy.body);
    let copy: Value = serde_json::from_str(&copy.body).unwrap();
    assert_eq!(copy["stateFingerprint"], json!(fingerprint));
    let copy_id = copy["sessionId"].as_str().unwrap();

    let deleted = route_json("DELETE", &format!("/game/sessions/{copy_id}"), "");
    assert_eq!(deleted.status, 200);
    let original = route_json("GET", &format!("/game/sessions/{session_id}"), "");
    let original: Value = serde_json::from_str(&original.body).unwrap();
    assert_eq!(original["stateFingerprint"], json!(fingerprint));
    route_json("DELETE", &format!("/game/sessions/{session_id}"), "");
}
