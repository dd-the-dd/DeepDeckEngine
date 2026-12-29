use super::*;

fn action(id: &str, kind: ActionKind) -> LegalAction {
    LegalAction {
        id: id.to_string(),
        kind,
        player_id: "player-1".to_string(),
        label: id.to_string(),
        card_instance_id: None,
        payment_sources: Vec::new(),
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
        target_order: Vec::new(),
        attacker_id: None,
        blocker_id: None,
    }
}

#[test]
fn agent_facing_decisions_exclude_ui_only_combat_revisions() {
    let request = EngineDecisionRequest {
        decided_by_player_id: None,
        id: "attackers:1".to_string(),
        kind: DecisionKind::Attackers,
        player_id: "player-1".to_string(),
        source_card: None,
        source_card_instance_id: None,
        choice: None,
        options: vec![
            action("attack", ActionKind::DeclareAttacker),
            action("cancel", ActionKind::CancelAttacker),
            action("finish", ActionKind::FinishAttackers),
        ],
    };

    let agent_request = request.agent_facing();

    assert_eq!(request.options.len(), 3);
    assert_eq!(agent_request.options.len(), 2);
    assert!(
        agent_request
            .options
            .iter()
            .all(|action| action.kind != ActionKind::CancelAttacker)
    );
}

#[test]
fn card_data_color_identity_becomes_one_commander_identity_marker() {
    let commander: CardDefinition = serde_json::from_value(serde_json::json!({
        "id": "commander", "name": "Commander", "typeLine": "Legendary Creature",
        "isCommander": true, "colorIdentity": ["W", "G"], "rules": [],
    }))
    .unwrap();
    assert_eq!(commander.rules, vec![color_identity_marker(["G", "W"])]);
    assert_eq!(
        commander.rules[0]["colorIdentity"],
        serde_json::json!(["W", "G"])
    );
    // A serialized definition already carries its marker: no duplicate.
    let round_trip: CardDefinition =
        serde_json::from_value(serde_json::to_value(&commander).unwrap()).unwrap();
    assert_eq!(round_trip, commander);
    // Identity is not color (CR 105 vs 903.4): other cards keep their rules.
    let land: CardDefinition = serde_json::from_value(serde_json::json!({
        "id": "bayou", "name": "Dual", "typeLine": "Land", "colorIdentity": ["B", "G"],
    }))
    .unwrap();
    assert!(land.rules.is_empty());
}
