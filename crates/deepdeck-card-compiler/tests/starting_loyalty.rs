//! CR 306.5b: a planeswalker enters with loyalty counters equal to its
//! printed loyalty. The printed value is a card characteristic, not Oracle
//! text, so compilation states it as the `startingLoyalty` marker the engine
//! reads as the permanent enters.

use deepdeck_card_compiler::{
    PlayableCardInput, add_starting_loyalty_marker, compile_playable_card, starting_loyalty_marker,
};
use deepdeck_oracle::oracle::{OracleCardFace, OracleCardParseRequest};
use serde_json::{Value, json};

fn starting_loyalty(rules: &[Value]) -> Vec<Value> {
    rules
        .iter()
        .filter_map(|rule| rule.get("startingLoyalty").cloned())
        .collect()
}

#[test]
fn a_printed_planeswalker_loyalty_becomes_its_starting_loyalty() {
    assert_eq!(
        starting_loyalty_marker("Legendary Planeswalker — Vela", Some("4")),
        Some(json!({
            "kind": "rulesMarker",
            "text": "Starting loyalty",
            "startingLoyalty": { "kind": "integer", "value": 4 },
        }))
    );
    // A printed X is a loyalty of its own: the X chosen for the spell.
    assert_eq!(
        starting_loyalty_marker("Legendary Planeswalker — Vela", Some("X")).unwrap()["startingLoyalty"],
        json!({ "kind": "printedX" })
    );
    // A missing value, or a card that is no planeswalker, states no starting
    // loyalty.
    assert_eq!(
        starting_loyalty_marker("Legendary Planeswalker — Vela", None),
        None
    );
    assert_eq!(
        starting_loyalty_marker("Creature — Human Wizard", Some("4")),
        None
    );
}

#[test]
fn a_stated_starting_loyalty_or_transforming_faces_are_not_restated() {
    let mut stated = vec![json!({
        "kind": "rulesMarker",
        "startingLoyalty": { "kind": "integer", "value": 2 },
    })];
    add_starting_loyalty_marker(&mut stated, "Planeswalker — Vela", Some("5"));
    assert_eq!(
        starting_loyalty(&stated),
        vec![json!({ "kind": "integer", "value": 2 })]
    );

    let mut transforming = vec![json!({ "kind": "rulesMarker", "transformFaces": [] })];
    add_starting_loyalty_marker(&mut transforming, "Planeswalker — Vela", Some("5"));
    assert!(starting_loyalty(&transforming).is_empty());
}

#[test]
fn a_modal_double_faced_planeswalker_face_starts_with_its_printed_loyalty() {
    let face = |id: &str, name: &str, type_line: &str, loyalty: Option<&str>| OracleCardFace {
        id: id.to_string(),
        name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: Some("{2}{U}".to_string()),
        oracle_text: "Flying".to_string(),
        power: loyalty.is_none().then(|| "2".to_string()),
        toughness: loyalty.is_none().then(|| "2".to_string()),
        loyalty: loyalty.map(str::to_string),
    };
    let compile = |face_id: &str| {
        compile_playable_card(PlayableCardInput {
            id: "tidewalker".to_string(),
            face_id: Some(face_id.to_string()),
            is_token: false,
            is_game_piece: false,
            is_sideboard: false,
            power: None,
            toughness: None,
            oracle: OracleCardParseRequest {
                card_name: "Tide Drake // Vela, Tidewalker".to_string(),
                type_line: "Creature — Drake // Legendary Planeswalker — Vela".to_string(),
                mana_cost: None,
                oracle_text: None,
                layout: Some("modal_dfc".to_string()),
                faces: vec![
                    face("tidewalker:0", "Tide Drake", "Creature — Drake", None),
                    face(
                        "tidewalker:1",
                        "Vela, Tidewalker",
                        "Legendary Planeswalker — Vela",
                        Some("3"),
                    ),
                ],
            },
        })
        .expect("the card compiles")
        .card
    };

    let walker = compile("tidewalker:1");
    assert_eq!(
        starting_loyalty(&walker.rules),
        vec![json!({ "kind": "integer", "value": 3 })]
    );
    let creature = compile("tidewalker:0");
    assert!(starting_loyalty(&creature.rules).is_empty());
}
