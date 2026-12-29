//! `As SOURCE transforms into FACE, you get an emblem` (CR 701.27, 114):
//! performed as the permanent turns to that face, without the stack.
use super::*;

const BACK: &str = "Super Nova \u{2014} As this creature transforms into Loud Master, you get an emblem with \"Whenever a creature dies, target opponent loses 1 life and you gain 1 life.\"";

fn face(id: &str, name: &str, type_line: &str, text: &str) -> OracleCardFace {
    OracleCardFace {
        id: id.to_string(),
        name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: (id == "front").then(|| "{2}{B}".to_string()),
        oracle_text: text.to_string(),
        power: Some("3".to_string()),
        toughness: Some("3".to_string()),
        loyalty: None,
    }
}

fn transforming_engine() -> GameEngine {
    let definition = compile_playable_card(PlayableCardInput {
        id: "pupil".to_string(),
        face_id: Some("front".to_string()),
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: Some("3".to_string()),
        toughness: Some("3".to_string()),
        oracle: OracleCardParseRequest {
            card_name: "Quiet Pupil // Loud Master".to_string(),
            type_line: "Creature \u{2014} Human // Creature \u{2014} Angel".to_string(),
            mana_cost: None,
            oracle_text: None,
            layout: Some("transform".to_string()),
            faces: vec![
                face(
                    "front",
                    "Quiet Pupil",
                    "Creature \u{2014} Human",
                    "Whenever this creature attacks, transform this creature.",
                ),
                face("back", "Loud Master", "Creature \u{2014} Angel", BACK),
            ],
        },
    })
    .expect("the double-faced card compiles")
    .card;
    let mut engine = test_engine(2);
    engine.state.players[0]
        .battlefield
        .push(test_instance("pupil", definition, "player-0"));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

fn transform(engine: &mut GameEngine) {
    let card = engine.state.players[0].battlefield[0].clone();
    let effects = json!([{ "kind": "transformPermanent", "object": { "kind": "self" } }]);
    let ability = StackObject {
        id: "stack:transform".to_string(),
        controller: "player-0".to_string(),
        card,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    execute_effects_at_resolution_start(
        engine,
        &effects,
        &ability,
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut EmeritusDecisionProvider,
    )
    .expect("the permanent transforms");
}

fn emblems(engine: &GameEngine) -> Vec<&Value> {
    engine
        .state
        .rule_modifiers
        .iter()
        .filter(|modifier| value_kind(modifier) == Some("commandZoneEmblem"))
        .collect()
}

#[test]
fn the_emblem_is_got_with_the_transformation_and_each_time() {
    let mut engine = transforming_engine();
    assert!(emblems(&engine).is_empty());
    transform(&mut engine);
    assert_eq!(
        engine.state.players[0].battlefield[0].definition.name,
        "Loud Master"
    );
    assert_eq!(emblems(&engine).len(), 1);
    assert!(
        engine.state.stack.is_empty(),
        "nothing was put on the stack"
    );
    // Turning back to the front face is not `transforms into Loud Master`.
    transform(&mut engine);
    assert_eq!(
        engine.state.players[0].battlefield[0].definition.name,
        "Quiet Pupil"
    );
    assert_eq!(emblems(&engine).len(), 1);
    transform(&mut engine);
    assert_eq!(emblems(&engine).len(), 2);
}

#[test]
fn only_a_program_of_the_sources_own_transformation_is_executable() {
    let rule = |event: Value, replacement: Value| {
        json!({
            "kind": "replacementEffect",
            "source": { "kind": "self" },
            "event": event,
            "replacement": replacement,
        })
    };
    let own = json!({ "kind": "wouldTransform", "object": { "kind": "self" } });
    let draw = json!([{
        "kind": "drawCards",
        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
        "count": { "kind": "integer", "value": 1 },
    }]);
    assert!(rule_is_executable(&rule(own.clone(), draw.clone())));
    assert!(!rule_is_executable(&rule(own.clone(), json!([]))));
    assert!(!rule_is_executable(&rule(
        own,
        json!([{ "kind": "notAnEffect" }])
    )));
    assert!(!rule_is_executable(&rule(
        json!({ "kind": "wouldTransform", "object": { "kind": "anyPermanent" } }),
        draw
    )));
}
