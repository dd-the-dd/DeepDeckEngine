//! `exile that card until this creature leaves the battlefield` (CR 610.3)
//! for a card exiled from a hand or a library: the shared `moveCards` exile
//! links the card to the source incarnation, and the linked-return service
//! puts it back into the zone it came from when that source leaves (CR
//! 610.3c). Kitesail Freebooter / Brain Maggot evidence at the primitive.
use super::*;

struct NoChoices;
impl DecisionProvider for NoChoices {
    fn choose(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Err(EngineError::new("a linked card return needs no choice"))
    }
}

fn definition(id: &str, kind: &str) -> CardDefinition {
    serde_json::from_value(json!({"id":id,"name":id,"typeLine":kind,"manaCost":"{1}"})).unwrap()
}

fn card(id: &str, kind: &str, owner: &str) -> CardInstance {
    let mut result = card_instance(owner, &definition(id, kind), 0);
    result.instance_id = id.to_string();
    result.controller = owner.to_string();
    result
}

/// The source on player-0's battlefield, the captive card in `zone` of
/// player-1, and the trigger of the source on the stack.
fn setup(zone: &str) -> (GameEngine, StackObject) {
    let filler = definition("filler", "Basic Land — Plains");
    let mut engine = GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|index| PlayerDeck {
                    id: format!("player-{index}"),
                    name: format!("Player{index}"),
                    starting_life: 20,
                    cards: vec![filler.clone(); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        610,
    )
    .unwrap();
    let mut source = card("source", "Artifact Creature — Faerie Pirate", "player-0");
    engine.prepare_battlefield_entry_identity(&mut source);
    engine.state.players[0].battlefield.push(source.clone());
    let captive = card("captive", "Sorcery", "player-1");
    match zone {
        "hand" => engine.state.players[1].hand.push(captive),
        "library" => engine.state.players[1].library.insert(0, captive),
        _ => engine.state.players[1].graveyard.push(captive),
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture construction precedes references");
    let stack = StackObject {
        id: "stack:until-exile".into(),
        controller: "player-0".into(),
        card: source,
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".into()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    (engine, stack)
}

fn exile_until_source_leaves() -> Value {
    json!([{
        "kind": "moveCards",
        "cards": {"kind": "boundObjects", "binding": "chosenCard"},
        "to": {
            "kind": "exile",
            "player": {"kind": "ownerOf", "object": {"kind": "candidate"}},
            "faceDown": false,
        },
        "until": {"kind": "sourceLeavesBattlefield"},
    }])
}

fn run(engine: &mut GameEngine, stack: &StackObject) {
    let mut bindings = BTreeMap::from([(
        "chosenCard".to_string(),
        RuntimeBinding::Objects(vec!["captive".to_string()]),
    )]);
    engine
        .execute_effects(
            &exile_until_source_leaves(),
            stack,
            &mut bindings,
            &mut BTreeMap::new(),
            &mut NoChoices,
        )
        .unwrap();
}

fn in_zone(engine: &GameEngine, player: usize, zone: &str) -> bool {
    let player = &engine.state.players[player];
    let cards = match zone {
        "hand" => &player.hand,
        "exile" => &player.exile,
        "graveyard" => &player.graveyard,
        _ => &player.library,
    };
    cards.iter().any(|card| card.instance_id == "captive")
}

#[test]
fn the_until_exile_is_a_supported_move_only_for_a_face_up_exile() {
    assert!(effect_supported(&exile_until_source_leaves()[0]));
    let mut face_down = exile_until_source_leaves()[0].clone();
    face_down["to"]["faceDown"] = json!(true);
    assert!(!effect_supported(&face_down));
    let mut to_hand = exile_until_source_leaves()[0].clone();
    to_hand["to"] =
        json!({"kind":"hand","player":{"kind":"ownerOf","object":{"kind":"candidate"}}});
    assert!(!effect_supported(&to_hand));
}

#[test]
fn a_card_exiled_from_a_hand_returns_to_that_hand_when_the_source_leaves() {
    for (zone, departure) in [
        ("hand", "hand"),
        ("hand", "graveyard"),
        ("graveyard", "exile"),
    ] {
        let (mut engine, stack) = setup(zone);
        run(&mut engine, &stack);
        assert!(in_zone(&engine, 1, "exile"), "{zone}: exiled");
        assert!(!in_zone(&engine, 1, zone), "{zone}: left its zone");
        match departure {
            "hand" => engine.return_permanent_to_hand("source").unwrap(),
            "graveyard" => engine
                .move_permanent_to_graveyard("source", "test")
                .unwrap(),
            _ => engine.exile_permanent("source").unwrap(),
        }
        assert!(engine.has_pending_linked_exile_returns());
        assert!(
            engine.state.stack.is_empty(),
            "no return trigger uses the stack"
        );
        engine
            .check_state_based_actions_with_provider(Some(&mut NoChoices))
            .unwrap();
        assert!(
            in_zone(&engine, 1, zone),
            "{zone}: returned to its owner's {zone}"
        );
        assert!(!in_zone(&engine, 1, "exile"));
        assert!(engine.permanent_position("captive").is_none());
    }
}

#[test]
fn a_source_that_already_left_exiles_nothing() {
    let (mut engine, stack) = setup("hand");
    engine.return_permanent_to_hand("source").unwrap();
    engine
        .check_state_based_actions_with_provider(Some(&mut NoChoices))
        .unwrap();
    run(&mut engine, &stack);
    assert!(in_zone(&engine, 1, "hand"));
    assert!(!engine.has_pending_linked_exile_returns());
}

#[test]
fn a_card_exiled_from_a_library_has_no_return_writer_and_fails_explicitly() {
    let (mut engine, stack) = setup("library");
    run(&mut engine, &stack);
    assert!(in_zone(&engine, 1, "exile"));
    engine.return_permanent_to_hand("source").unwrap();
    assert!(engine.drain_linked_exile_returns(&mut NoChoices).is_err());
}
