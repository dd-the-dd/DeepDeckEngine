//! Runtime proofs of the batch-18 event verbs: a player losing the game
//! observed by the players still in it (CR 104.3, 800.4a), the source's own
//! attachment states with the attached permanent bound (CR 701.3, 301.5c)
//! and a Vehicle becoming crewed (CR 702.122c).
use super::*;
use serde_json::json;

fn definition(id: &str, type_line: &str, rules: Vec<Value>) -> CardDefinition {
    CardDefinition {
        id: id.to_string(),
        name: id.to_string(),
        type_line: type_line.to_string(),
        mana_cost: "{1}".to_string(),
        power: Some("2".to_string()),
        toughness: Some("2".to_string()),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        rules,
    }
}

fn engine(players: usize) -> GameEngine {
    GameEngine::new(
        GameSetup {
            players: (0..players)
                .map(|index| PlayerDeck {
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                    cards: vec![definition("filler", "Instant", Vec::new()); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        1818,
    )
    .expect("event verb test setup is valid")
}

fn controller() -> Value {
    json!({ "kind": "controllerOf", "object": { "kind": "self" } })
}

fn draw_rule(event: Value) -> Value {
    json!({
        "kind": "triggeredAbility",
        "source": { "kind": "self" },
        "event": event,
        "effects": [{
            "kind": "drawCards",
            "player": controller(),
            "count": { "kind": "integer", "value": 1 },
        }],
    })
}

/// A permanent controlled and owned by `player`.
fn add(
    engine: &mut GameEngine,
    player: usize,
    id: &str,
    type_line: &str,
    rules: Vec<Value>,
) -> CardInstance {
    let mut card = card_instance(
        &format!("player-{player}"),
        &definition(id, type_line, rules),
        0,
    );
    card.instance_id = id.to_string();
    card.printed_definition = Some(card.definition.clone());
    engine.state.players[player].battlefield.push(card.clone());
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    card
}

fn triggered(engine: &GameEngine) -> Vec<&StackObject> {
    engine
        .state
        .stack
        .iter()
        .filter(|object| object.ability_kind.as_deref() == Some("triggeredAbility"))
        .collect()
}

fn decision<'a>(object: &'a StackObject, id: &str) -> Option<&'a str> {
    object.decisions.get(id).and_then(Value::as_str)
}

#[test]
fn a_player_losing_the_game_is_observed_by_the_players_still_in_it() {
    let mut engine = engine(3);
    let opponent_lost = json!({
        "kind": "playerLostGame",
        "player": { "kind": "opponentsOf", "player": controller() },
    });
    let any_lost = json!({ "kind": "playerLostGame", "player": { "kind": "eachPlayer" } });
    assert!(triggered_rule_supported(&draw_rule(opponent_lost.clone())));
    // An attribute the matcher does not evaluate is unsupported.
    let mut modified = opponent_lost.clone();
    modified["cause"] = json!("poison");
    assert!(!triggered_rule_supported(&draw_rule(modified)));
    add(
        &mut engine,
        0,
        "watcher",
        "Enchantment",
        vec![draw_rule(opponent_lost)],
    );
    // The eliminated player's own observer leaves the game with them.
    add(
        &mut engine,
        1,
        "loser-watcher",
        "Enchantment",
        vec![draw_rule(any_lost)],
    );
    engine.eliminate_players(GameEndReason::LifeTotal, vec!["player-1".to_string()]);
    let stack = triggered(&engine);
    assert_eq!(stack.len(), 1, "one observer outside the eliminated player");
    assert_eq!(stack[0].card.instance_id, "watcher");
    assert_eq!(decision(stack[0], "triggeringPlayerId"), Some("player-1"));
    assert!(engine.state.outcome.is_none(), "two players remain");
}

#[test]
fn an_equipment_becoming_unattached_binds_the_permanent_it_left() {
    let mut engine = engine(2);
    let unattached = json!({ "kind": "permanentUnattached", "object": { "kind": "self" } });
    assert!(triggered_rule_supported(&draw_rule(unattached.clone())));
    // Only the source's own state is observed.
    let observed_other = json!({
        "kind": "permanentUnattached",
        "object": { "kind": "permanents" },
    });
    assert!(!triggered_rule_supported(&draw_rule(observed_other)));
    add(&mut engine, 0, "host", "Creature", Vec::new());
    add(&mut engine, 0, "other-host", "Creature", Vec::new());
    add(
        &mut engine,
        0,
        "wargear",
        "Artifact - Equipment",
        vec![draw_rule(unattached)],
    );
    let (player, index) = engine
        .permanent_position("wargear")
        .expect("on the battlefield");
    engine.state.players[player].battlefield[index].attached_to = Some("host".to_string());
    // Attaching to the permanent it is already attached to changes nothing
    // (CR 701.3b).
    engine.publish_attachment_changed("wargear", Some("host"), Some("host"));
    assert!(triggered(&engine).is_empty());
    // Moving it to another creature unattaches it from the first.
    engine.publish_attachment_changed("wargear", Some("host"), Some("other-host"));
    let stack = triggered(&engine);
    assert_eq!(stack.len(), 1);
    assert_eq!(decision(stack[0], "triggeringPermanentId"), Some("host"));
}

#[test]
fn an_equipment_whose_host_leaves_becomes_unattached_from_it() {
    let mut engine = engine(2);
    add(&mut engine, 0, "host", "Creature", Vec::new());
    add(
        &mut engine,
        0,
        "graft",
        "Artifact - Equipment",
        vec![draw_rule(json!({
            "kind": "permanentUnattached",
            "object": { "kind": "self" },
        }))],
    );
    let (player, index) = engine
        .permanent_position("graft")
        .expect("on the battlefield");
    engine.state.players[player].battlefield[index].attached_to = Some("host".to_string());
    let (player, index) = engine
        .permanent_position("host")
        .expect("on the battlefield");
    engine.state.players[player].battlefield.remove(index);
    engine.handle_attachment_target_left("host");
    let (player, index) = engine
        .permanent_position("graft")
        .expect("still on the battlefield");
    assert_eq!(
        engine.state.players[player].battlefield[index].attached_to,
        None
    );
    let stack = triggered(&engine);
    assert_eq!(stack.len(), 1, "CR 301.5c: the Equipment became unattached");
    assert_eq!(decision(stack[0], "triggeringPermanentId"), Some("host"));
}

#[test]
fn an_attachment_host_filter_is_read_on_the_permanent_it_became_attached_to() {
    let mut engine = engine(2);
    let attached_to_artifact = json!({
        "kind": "permanentAttached",
        "object": { "kind": "self" },
        "host": { "where": { "kind": "cardTypeContains", "value": "Artifact" } },
    });
    assert!(triggered_rule_supported(&draw_rule(
        attached_to_artifact.clone()
    )));
    add(&mut engine, 0, "land", "Land", Vec::new());
    add(&mut engine, 0, "relic", "Artifact", Vec::new());
    add(
        &mut engine,
        0,
        "aura",
        "Enchantment - Aura",
        vec![draw_rule(attached_to_artifact)],
    );
    engine.publish_attachment_changed("aura", None, Some("land"));
    assert!(triggered(&engine).is_empty(), "a land is no artifact");
    engine.publish_attachment_changed("aura", Some("land"), Some("relic"));
    let stack = triggered(&engine);
    assert_eq!(stack.len(), 1);
    assert_eq!(decision(stack[0], "triggeringPermanentId"), Some("relic"));
}

#[test]
fn a_vehicle_becomes_crewed_when_its_crew_ability_resolves() {
    let mut engine = engine(2);
    let crewed = json!({ "kind": "permanentCrewed", "object": { "kind": "self" } });
    assert!(triggered_rule_supported(&draw_rule(crewed.clone())));
    add(
        &mut engine,
        0,
        "vehicle",
        "Artifact - Vehicle",
        vec![draw_rule(crewed)],
    );
    add(
        &mut engine,
        0,
        "other-vehicle",
        "Artifact - Vehicle",
        vec![draw_rule(
            json!({ "kind": "permanentCrewed", "object": { "kind": "self" } }),
        )],
    );
    engine.publish_source_crewed("vehicle");
    let stack = triggered(&engine);
    assert_eq!(stack.len(), 1, "only the crewed Vehicle's own ability");
    assert_eq!(stack[0].card.instance_id, "vehicle");
}
