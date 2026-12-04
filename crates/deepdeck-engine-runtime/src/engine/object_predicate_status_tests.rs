//! Object-state adjectives read from the game rather than the definition:
//! `goaded` (CR 701.15b), `transformed` (CR 712.3), `face-up` (CR 708.2,
//! 406.3), `double-faced` (CR 712.1) and `suspended` (CR 702.62b). The
//! permanent atoms are read by both permanent evaluators; the card-instance
//! atoms are bound per instance before a definition view reads the filter.

use super::super::{CardDefinition, GameSetup, PlayerDeck, card_instance};
use super::*;
use serde_json::{Value, json};

fn definition(id: &str, type_line: &str, rules: Value) -> CardDefinition {
    serde_json::from_value(json!({
        "id": id,
        "name": id,
        "typeLine": type_line,
        "manaCost": "{1}",
        "power": "2",
        "toughness": "2",
        "rules": rules,
    }))
    .expect("synthetic definition deserializes")
}

fn suspend_rules() -> Value {
    json!([{ "kind": "keywordAbility", "ability": { "kind": "suspend", "count": 3, "cost": "{R}" } }])
}

fn double_faced_rules() -> Value {
    json!([{ "kind": "rulesMarker", "transformFaces": [
        { "name": "front", "typeLine": "Creature - Human" },
        { "name": "back", "typeLine": "Creature - Werewolf" },
    ]}])
}

fn engine() -> GameEngine {
    let land: CardDefinition =
        serde_json::from_value(json!({"id":"land","name":"Land","typeLine":"Land","rules":[]}))
            .unwrap();
    let mut engine = GameEngine::new(
        GameSetup {
            opening_hand_size: 0,
            starting_player: 0,
            players: (0..2)
                .map(|index| PlayerDeck {
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                    cards: vec![land.clone(); 4],
                })
                .collect(),
        },
        702,
    )
    .unwrap();
    for (id, rules) in [("plain", json!([])), ("werewolf", double_faced_rules())] {
        let mut creature = card_instance("player-1", &definition(id, "Creature - Human", rules), 0);
        creature.instance_id = id.to_string();
        engine.state.players[1].battlefield.push(creature);
    }
    for (id, rules, time) in [
        ("suspended", suspend_rules(), 2),
        ("countless", suspend_rules(), 0),
        ("timeless", json!([]), 2),
    ] {
        let mut card = card_instance("player-0", &definition(id, "Sorcery", rules), 0);
        card.instance_id = id.to_string();
        if time > 0 {
            card.counters.insert("time".to_string(), time);
        }
        engine.state.players[0].exile.push(card);
    }
    engine
}

fn permanent<'a>(engine: &'a GameEngine, id: &str) -> &'a CardInstance {
    engine
        .state
        .players
        .iter()
        .flat_map(|player| player.battlefield.iter())
        .find(|card| card.instance_id == id)
        .expect("synthetic permanent")
}

/// The status through both permanent evaluators.
fn status(engine: &GameEngine, id: &str, kind: &str) -> bool {
    let filter = json!({ "kind": kind });
    let card = permanent(engine, id);
    let effective = engine.permanent_matches_effective_filter(card, &filter);
    assert_eq!(
        effective,
        engine.permanent_state_matches(card, &filter),
        "both evaluators read the same status for {id} {kind}"
    );
    effective
}

#[test]
fn goaded_follows_the_goad_record_of_the_permanent() {
    let mut engine = engine();
    assert!(!status(&engine, "plain", IS_GOADED));
    engine.goad_permanent("plain", "player-0");
    assert!(status(&engine, "plain", IS_GOADED));
    assert!(!status(&engine, "werewolf", IS_GOADED));
}

#[test]
fn transformed_face_up_and_double_faced_read_the_permanent() {
    let mut engine = engine();
    assert!(!status(&engine, "werewolf", IS_TRANSFORMED));
    assert!(status(&engine, "werewolf", IS_DOUBLE_FACED));
    assert!(!status(&engine, "plain", IS_DOUBLE_FACED));
    assert!(status(&engine, "plain", IS_FACE_UP));
    let player = &mut engine.state.players[1];
    player.battlefield[1]
        .flags
        .insert("transformed".to_string(), true);
    player.battlefield[0]
        .flags
        .insert("faceDown".to_string(), true);
    assert!(status(&engine, "werewolf", IS_TRANSFORMED));
    assert!(!status(&engine, "plain", IS_FACE_UP));
}

#[test]
fn suspended_needs_exile_a_time_counter_and_suspend() {
    let engine = engine();
    assert_eq!(
        engine.card_instance_status_matches("suspended", IS_SUSPENDED),
        Some(true)
    );
    // CR 702.62b: no time counter, or no suspend ability, is not suspended.
    assert_eq!(
        engine.card_instance_status_matches("countless", IS_SUSPENDED),
        Some(false)
    );
    assert_eq!(
        engine.card_instance_status_matches("timeless", IS_SUSPENDED),
        Some(false)
    );
    // A permanent is not a card outside the battlefield.
    assert_eq!(
        engine.card_instance_status_matches("plain", IS_SUSPENDED),
        None
    );
}

#[test]
fn binding_turns_instance_status_into_constants_and_keeps_face_up_for_permanents() {
    let engine = engine();
    let filter = json!({ "kind": "and", "operands": [
        { "kind": "cardTypeContains", "value": "Sorcery" },
        { "kind": IS_SUSPENDED },
    ]});
    let bound = engine.bind_card_instance_status_leaves("suspended", &filter);
    assert_eq!(
        bound.as_ref()["operands"][1],
        json!({ "kind": "and", "operands": [] })
    );
    let bound = engine.bind_card_instance_status_leaves("timeless", &filter);
    assert_eq!(
        bound.as_ref()["operands"][1],
        json!({ "kind": "or", "operands": [] })
    );
    // A permanent is never suspended; its face-up status stays for the
    // permanent view.
    let bound = engine.bind_card_instance_status_leaves("plain", &filter);
    assert_eq!(
        bound.as_ref()["operands"][1],
        json!({ "kind": "or", "operands": [] })
    );
    let face_up = json!({ "kind": IS_FACE_UP });
    assert_eq!(
        engine
            .bind_card_instance_status_leaves("plain", &face_up)
            .as_ref(),
        &face_up
    );
    let plain = json!({ "kind": "cardTypeContains", "value": "Sorcery" });
    assert!(matches!(
        engine.bind_card_instance_status_leaves("suspended", &plain),
        std::borrow::Cow::Borrowed(_)
    ));
}

#[test]
fn double_faced_is_a_definition_atom() {
    let werewolf = definition("werewolf", "Creature - Human", double_faced_rules());
    let plain = definition("plain", "Creature - Human", json!([]));
    let filter = json!({ "kind": IS_DOUBLE_FACED });
    assert!(super::super::object_predicate::definition_atom_supported(
        &filter
    ));
    assert!(super::super::matches_card_filter(&werewolf, &filter));
    assert!(!super::super::matches_card_filter(&plain, &filter));
}
