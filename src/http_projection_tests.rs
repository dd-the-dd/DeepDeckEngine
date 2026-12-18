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
            chosen_values: BTreeMap::new(),
            decision: None,
            error: None,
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
