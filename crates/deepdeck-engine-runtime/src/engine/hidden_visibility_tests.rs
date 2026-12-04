use super::super::*;
use super::{
    face_down_look_modifier_supported, grant_card_visibility_supported, look_at_cards_supported,
    look_at_face_down_supported,
};

fn definition(id: &str, type_line: &str) -> CardDefinition {
    CardDefinition {
        id: id.to_string(),
        name: id.to_string(),
        type_line: type_line.to_string(),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        mana_cost: "{2}".to_string(),
        power: Some("2".to_string()),
        toughness: Some("2".to_string()),
        rules: Vec::new(),
    }
}

fn engine(players: usize) -> GameEngine {
    let filler = definition("filler", "Basic Land - Island");
    GameEngine::new(
        GameSetup {
            players: (0..players)
                .map(|index| PlayerDeck {
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                    cards: vec![filler.clone(); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        708,
    )
    .expect("hidden visibility test setup is valid")
}

fn stack_object(controller: &str) -> StackObject {
    StackObject {
        id: "stack:face-down-look".to_string(),
        controller: controller.to_string(),
        card: card_instance(controller, &definition("look-source", "Creature - Bird"), 0),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

/// A face-down 2/2 of `controller`; returns its id.
fn put_face_down(engine: &mut GameEngine, controller: &str) -> String {
    let mut card = card_instance(
        controller,
        &definition("hidden-dragon", "Creature - Dragon"),
        7,
    );
    card.flags.insert("faceDown".to_string(), true);
    let id = card.instance_id.clone();
    let index = engine.player_index(controller).expect("controller exists");
    engine.state.players[index].battlefield.push(card);
    id
}

fn look(engine: &mut GameEngine, viewer_controller: &str, looked: &str) {
    let bindings = BTreeMap::from([(
        "looked".to_string(),
        RuntimeBinding::Objects(vec![looked.to_string()]),
    )]);
    engine
        .look_at_face_down_permanents(
            &json!({
                "kind": "lookAtFaceDownPermanents",
                "objects": {"kind": "boundObjects", "binding": "looked"},
                "viewer": {"kind": "abilityController"},
            }),
            &stack_object(viewer_controller),
            &bindings,
            &BTreeMap::new(),
        )
        .expect("the look resolves");
}

/// CR 708.5: the controller always sees its face-down permanent; a look
/// grants its front face to the looking player only, never to the others.
#[test]
fn face_down_look_grants_visibility_to_the_viewer_only() {
    let mut engine = engine(3);
    let hidden = put_face_down(&mut engine, "player-1");
    assert!(engine.face_down_permanent_visible_to("player-1", &hidden));
    assert!(!engine.face_down_permanent_visible_to("player-0", &hidden));
    assert!(!engine.face_down_permanent_visible_to("player-2", &hidden));
    look(&mut engine, "player-0", &hidden);
    assert!(engine.face_down_permanent_visible_to("player-0", &hidden));
    assert!(!engine.face_down_permanent_visible_to("player-2", &hidden));
    assert!(engine.state.events.iter().any(|event| {
        event.kind == "faceDownPermanentLookedAt"
            && event.player_id.as_deref() == Some("player-0")
            && event.card_instance_id.as_deref() == Some(hidden.as_str())
    }));
    // A second look records the same knowledge once.
    look(&mut engine, "player-0", &hidden);
    assert_eq!(
        engine
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| value_kind(modifier) == Some("knownFaceDownPermanent"))
            .count(),
        1
    );
}

/// A permanent that is not face down hides nothing and a look at it records
/// no knowledge; a look ends with its face-down object (CR 400.7, 708.8).
#[test]
fn face_up_permanents_record_nothing_and_stale_looks_are_forgotten() {
    let mut engine = engine(2);
    let hidden = put_face_down(&mut engine, "player-1");
    look(&mut engine, "player-0", &hidden);
    let index = engine.player_index("player-1").expect("player-1 exists");
    engine.state.players[index].battlefield[0]
        .flags
        .remove("faceDown");
    assert!(engine.face_down_permanent_visible_to("player-0", &hidden));
    engine.forget_stale_face_down_looks();
    assert!(
        !engine
            .state
            .rule_modifiers
            .iter()
            .any(|modifier| value_kind(modifier) == Some("knownFaceDownPermanent"))
    );
    // Turned face down again: the earlier look no longer reveals it.
    engine.state.players[index].battlefield[0]
        .flags
        .insert("faceDown".to_string(), true);
    assert!(!engine.face_down_permanent_visible_to("player-0", &hidden));
    // A look at a face-up permanent learns nothing.
    engine.state.players[index].battlefield[0]
        .flags
        .remove("faceDown");
    look(&mut engine, "player-0", &hidden);
    assert!(
        !engine
            .state
            .rule_modifiers
            .iter()
            .any(|modifier| value_kind(modifier) == Some("knownFaceDownPermanent"))
    );
}

/// The card-name suggestions a player sees omit a face-down permanent's
/// name until that player looked at it.
#[test]
fn name_suggestions_follow_face_down_visibility() {
    let mut engine = engine(2);
    let hidden = put_face_down(&mut engine, "player-1");
    let creature = json!({"kind": "cardTypeContains", "value": "Creature"});
    let names = engine.visible_card_name_suggestions("player-0", &creature, "");
    assert!(!names.contains(&"hidden-dragon".to_string()));
    look(&mut engine, "player-0", &hidden);
    let names = engine.visible_card_name_suggestions("player-0", &creature, "");
    assert!(names.contains(&"hidden-dragon".to_string()));
}

#[test]
fn face_down_look_validation_requires_a_viewer_and_objects() {
    let effect = json!({
        "kind": "lookAtFaceDownPermanents",
        "objects": {"kind": "chosenTargets", "id": "targetLookedPermanent"},
        "viewer": {"kind": "abilityController"},
    });
    assert!(look_at_face_down_supported(&effect));
    assert!(effect_supported(&effect));
    let mut population = effect.clone();
    population["viewer"] = json!({"kind": "eachPlayer"});
    assert!(!look_at_face_down_supported(&population));
    let mut missing = effect;
    missing["objects"] = json!({"kind": "unknownObjects"});
    assert!(!look_at_face_down_supported(&missing));
}

fn exile_face_down(engine: &mut GameEngine, owner: &str) -> String {
    let mut card = card_instance(owner, &definition("hidden-spell", "Sorcery"), 11);
    card.flags.insert("faceDown".to_string(), true);
    let id = card.instance_id.clone();
    let index = engine.player_index(owner).expect("owner exists");
    engine.state.players[index].exile.push(card);
    id
}

fn grant(engine: &mut GameEngine, viewer_controller: &str, card: &str, duration: Value) {
    let bindings = BTreeMap::from([(
        "exiledCards".to_string(),
        RuntimeBinding::Objects(vec![card.to_string()]),
    )]);
    engine
        .grant_card_visibility(
            &json!({
                "kind": "grantCardVisibility",
                "cards": {"kind": "boundObjects", "binding": "exiledCards"},
                "viewer": {"kind": "abilityController"},
                "duration": duration,
            }),
            &stack_object(viewer_controller),
            &bindings,
            &BTreeMap::new(),
        )
        .expect("the grant resolves");
}

fn exiled<'a>(engine: &'a GameEngine, owner: &str, card: &str) -> &'a CardInstance {
    let index = engine.player_index(owner).expect("owner exists");
    engine.state.players[index]
        .exile
        .iter()
        .find(|candidate| candidate.instance_id == card)
        .expect("the card is in exile")
}

/// `You may look at those cards for as long as they remain exiled` (CR
/// 406.3): only the viewer sees the face-down exiled card, only while it
/// stays in exile; an opponent's library card exiled face down never leaks
/// to its owner or anyone else.
#[test]
fn exiled_card_visibility_is_granted_to_the_viewer_while_it_remains_exiled() {
    let mut engine = engine(3);
    let hidden = exile_face_down(&mut engine, "player-1");
    for viewer in ["player-0", "player-1", "player-2"] {
        assert!(!engine.exiled_card_visible_to(viewer, exiled(&engine, "player-1", &hidden)));
    }
    grant(
        &mut engine,
        "player-0",
        &hidden,
        json!({"kind": "whileInExile"}),
    );
    let card = exiled(&engine, "player-1", &hidden).clone();
    assert!(engine.exiled_card_visible_to("player-0", &card));
    assert!(!engine.exiled_card_visible_to("player-1", &card));
    assert!(!engine.exiled_card_visible_to("player-2", &card));
    // The card leaves exile: the grant does not follow the new object.
    let index = engine.player_index("player-1").expect("player-1 exists");
    let moved = engine.state.players[index]
        .exile
        .pop()
        .expect("one exiled card");
    engine.state.players[index].graveyard.push(moved);
    assert!(!engine.exiled_card_visible_to("player-0", &card));
}

/// `You may look at and play that card this turn`: the look ends with the
/// turn.
#[test]
fn exiled_card_visibility_this_turn_expires_after_the_turn() {
    let mut engine = engine(2);
    let hidden = exile_face_down(&mut engine, "player-0");
    grant(
        &mut engine,
        "player-0",
        &hidden,
        json!({"kind": "untilEndOfCurrentTurn"}),
    );
    let card = exiled(&engine, "player-0", &hidden).clone();
    assert!(engine.exiled_card_visible_to("player-0", &card));
    engine.state.turn_number += 1;
    assert!(!engine.exiled_card_visible_to("player-0", &card));
    assert!(grant_card_visibility_supported(&json!({
        "kind": "grantCardVisibility",
        "cards": {"kind": "boundObjects", "binding": "exiledCards"},
        "viewer": {"kind": "abilityController"},
        "duration": {"kind": "whileInExile"},
    })));
    assert!(!grant_card_visibility_supported(&json!({
        "kind": "grantCardVisibility",
        "cards": {"kind": "boundObjects", "binding": "exiledCards"},
        "viewer": {"kind": "eachPlayer"},
        "duration": {"kind": "whileInExile"},
    })));
    assert!(!grant_card_visibility_supported(&json!({
        "kind": "grantCardVisibility",
        "cards": {"kind": "boundObjects", "binding": "exiledCards"},
        "viewer": {"kind": "abilityController"},
        "duration": {"kind": "permanent"},
    })));
}

/// `You may look at face-down creatures you don't control any time` (CR
/// 708.5): the static grant follows the source's controller and its
/// selector; it ends when the source leaves the battlefield.
#[test]
fn static_face_down_look_follows_its_source_controller() {
    let mut engine = engine(3);
    let hidden = put_face_down(&mut engine, "player-1");
    let mut keeper_definition = definition("lens-keeper", "Creature - Human");
    keeper_definition.rules = vec![json!({
        "kind": "staticAbility",
        "source": {"kind": "self"},
        "activeWhile": {"kind": "inZone", "object": {"kind": "self"}, "zone": {"kind": "battlefield"}},
        "modifiers": [{
            "kind": "lookAtFaceDownAnyTime",
            "player": {"kind": "abilityController"},
            "objects": {
                "kind": "permanents",
                "where": {"kind": "hasDesignation", "designation": "faceDown"},
                "controller": {"kind": "opponentsOf", "player": {"kind": "abilityController"}},
            },
        }],
    })];
    assert!(face_down_look_modifier_supported(
        &keeper_definition.rules[0]["modifiers"][0]
    ));
    let keeper = card_instance("player-0", &keeper_definition, 3);
    let index = engine.player_index("player-0").expect("player-0 exists");
    engine.state.players[index].battlefield.push(keeper);
    assert!(engine.face_down_permanent_visible_to("player-0", &hidden));
    assert!(!engine.face_down_permanent_visible_to("player-2", &hidden));
    engine.state.players[index].battlefield.pop();
    assert!(!engine.face_down_permanent_visible_to("player-0", &hidden));
}

fn put_in_hand(engine: &mut GameEngine, owner: &str, id: &str) -> String {
    let card = card_instance(owner, &definition(id, "Creature - Bear"), 13);
    let instance_id = card.instance_id.clone();
    let index = engine.player_index(owner).expect("owner exists");
    engine.state.players[index].hand.push(card);
    instance_id
}

fn look_at_cards(engine: &mut GameEngine, viewer_controller: &str, cards: &[String]) {
    let bindings = BTreeMap::from([(
        "lookedHand".to_string(),
        RuntimeBinding::Objects(cards.to_vec()),
    )]);
    engine
        .look_at_cards(
            &json!({
                "kind": "lookAtCards",
                "cards": {"kind": "boundObjects", "binding": "lookedHand"},
                "viewer": {"kind": "abilityController"},
            }),
            &stack_object(viewer_controller),
            &bindings,
            &BTreeMap::new(),
        )
        .expect("the look resolves");
}

fn known_hand_cards(engine: &GameEngine, owner: &str, viewer: &str) -> Vec<String> {
    engine
        .state
        .rule_modifiers
        .iter()
        .filter(|modifier| {
            value_kind(modifier) == Some("knownHandCards")
                && modifier["playerId"].as_str() == Some(owner)
                && modifier["viewerId"].as_str() == Some(viewer)
        })
        .flat_map(|modifier| {
            modifier["cardInstanceIds"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .filter_map(|value| value.as_str().map(ToOwned::to_owned))
        .collect()
}

/// `Look at all creature cards in target player's hand` (CR 402.3): the
/// viewer learns exactly the bound hand cards, never the rest of the hand,
/// and no other player learns anything.
#[test]
fn hand_card_look_grants_knowledge_of_the_looked_cards_to_the_viewer_only() {
    let mut engine = engine(3);
    let creature = put_in_hand(&mut engine, "player-1", "looked-bear");
    let other = put_in_hand(&mut engine, "player-1", "unlooked-bear");
    look_at_cards(&mut engine, "player-0", std::slice::from_ref(&creature));
    assert_eq!(
        known_hand_cards(&engine, "player-1", "player-0"),
        vec![creature.clone()]
    );
    assert!(!known_hand_cards(&engine, "player-1", "player-0").contains(&other));
    assert!(known_hand_cards(&engine, "player-1", "player-2").is_empty());
    assert!(engine.state.events.iter().any(|event| {
        event.kind == "cardsLookedAt" && event.player_id.as_deref() == Some("player-0")
    }));
    // A second look records the same knowledge once.
    look_at_cards(&mut engine, "player-0", std::slice::from_ref(&creature));
    assert_eq!(known_hand_cards(&engine, "player-1", "player-0").len(), 1);
}

/// `Exile ... face down. Look at those cards.` (CR 406.3): the viewer sees
/// the face-down exiled card while it stays exiled; a look at the viewer's
/// own hand records nothing.
#[test]
fn exiled_card_look_grants_visibility_and_own_hand_look_records_nothing() {
    let mut engine = engine(2);
    let hidden = exile_face_down(&mut engine, "player-0");
    let own = put_in_hand(&mut engine, "player-0", "own-bear");
    look_at_cards(&mut engine, "player-0", &[hidden.clone(), own]);
    let card = exiled(&engine, "player-0", &hidden).clone();
    assert!(engine.exiled_card_visible_to("player-0", &card));
    assert!(!engine.exiled_card_visible_to("player-1", &card));
    assert!(known_hand_cards(&engine, "player-0", "player-0").is_empty());
}

#[test]
fn card_look_validation_requires_a_viewer_and_cards() {
    let valid = json!({
        "kind": "lookAtCards",
        "cards": {"kind": "boundObjects", "binding": "lookedHand"},
        "viewer": {"kind": "abilityController"},
    });
    assert!(look_at_cards_supported(&valid));
    let mut missing = valid.clone();
    missing["viewer"] = Value::Null;
    assert!(!look_at_cards_supported(&missing));
    let mut unknown = valid;
    unknown["cards"] = json!({"kind": "unknownObjects"});
    assert!(!look_at_cards_supported(&unknown));
}
