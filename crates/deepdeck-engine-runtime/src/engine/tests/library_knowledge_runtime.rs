//! What a player knows about a library's order (CR 401.2): the player who
//! looked at cards and put them back in an order they chose keeps knowing
//! those cards and where they are; an opponent who did not see the new order
//! forgets; a shuffle or an unseen change forgets.
use super::*;

/// Puts every ordered collection back reversed, sends `bottom` to the bottom
/// of a scry, and keeps or shuffles the library when asked.
struct Arranger {
    bottom: Vec<&'static str>,
    shuffle: bool,
}

impl DecisionProvider for Arranger {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let wanted = if self.shuffle {
            "Shuffle the library"
        } else {
            "Keep the current order"
        };
        request
            .options
            .iter()
            .position(|action| action.label.contains(wanted))
            .ok_or_else(|| EngineError::new(format!("unexpected choice: {request:?}")))
    }

    fn choose_card_instance_ids(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<Vec<String>, EngineError> {
        match request.choice.as_ref() {
            Some(DecisionChoice::CardOrder {
                card_instance_ids, ..
            }) => Ok(card_instance_ids.iter().rev().cloned().collect()),
            Some(DecisionChoice::CardSelection {
                candidate_card_instance_ids,
                ..
            }) => Ok(candidate_card_instance_ids
                .iter()
                .filter(|id| self.bottom.contains(&id.as_str()))
                .cloned()
                .collect()),
            choice => Err(EngineError::new(format!(
                "unexpected card choice: {choice:?}"
            ))),
        }
    }
}

fn engine_with_library() -> GameEngine {
    let mut engine = test_engine(2);
    // Bottom first: `top` is the top card.
    engine.state.players[0].library = ["deep-1", "deep-2", "third", "second", "top"]
        .into_iter()
        .map(|id| test_instance(id, test_definition(id, "Sorcery"), "player-0"))
        .collect();
    engine
}

fn source(controller: &str, card: &str) -> StackObject {
    StackObject {
        id: format!("stack:{card}"),
        controller: controller.to_string(),
        card: test_instance(card, test_definition(card, "Sorcery"), controller),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "targetPlayer".to_string(),
            TargetRef::Player {
                player_id: "player-0".to_string(),
            },
        )]),
    }
}

fn spell_effects(name: &str, oracle: &str) -> Value {
    Value::Array(
        no_lands_rules(name, "Sorcery", Some("{U}"), oracle)
            .into_iter()
            .flat_map(|rule| rule["effects"].as_array().cloned().unwrap_or_default())
            .collect(),
    )
}

fn resolve(engine: &mut GameEngine, controller: &str, effects: &Value, provider: &mut Arranger) {
    execute_effects_at_resolution_start(
        engine,
        effects,
        &source(controller, "library-knowledge-source"),
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        provider,
    )
    .expect("the library instruction resolves");
}

/// The cards `viewer` knows in player-0's library, as recorded (top first).
fn known(engine: &GameEngine, viewer: &str) -> Option<Vec<String>> {
    engine
        .state
        .rule_modifiers
        .iter()
        .find(|modifier| {
            value_kind(modifier) == Some("knownLibraryCards")
                && modifier["playerId"] == "player-0"
                && modifier["viewerId"] == viewer
        })
        .map(|modifier| {
            modifier["cardInstanceIds"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
}

/// Player-0's library, top first.
fn library_top_first(engine: &GameEngine) -> Vec<String> {
    engine.state.players[0]
        .library
        .iter()
        .rev()
        .map(|card| card.instance_id.clone())
        .collect()
}

fn opponent_knows_the_top_card(engine: &mut GameEngine) {
    engine.state.rule_modifiers.push(json!({
        "kind": "knownLibraryCards",
        "playerId": "player-0",
        "viewerId": "player-1",
        "cardInstanceIds": ["top"],
    }));
}

const PONDER: &str = "Look at the top three cards of your library, then put them back in any order. You may shuffle.\nDraw a card.";

#[test]
fn ponder_keeps_the_arrangers_knowledge_of_the_cards_it_put_back() {
    let mut engine = engine_with_library();
    opponent_knows_the_top_card(&mut engine);
    let effects = spell_effects("Ponder", PONDER);
    let mut provider = Arranger {
        bottom: Vec::new(),
        shuffle: false,
    };
    resolve(&mut engine, "player-0", &effects, &mut provider);

    let library = library_top_first(&engine);
    assert_eq!(library.len(), 4, "Ponder drew one card");
    assert_eq!(&library[2..], ["deep-2", "deep-1"]);
    assert_ne!(
        library[..2],
        ["second", "third"],
        "the two cards left on top were reordered"
    );
    // The drawn card left the knowledge; the two cards still on top are
    // known to their arranger in their new order.
    assert_eq!(known(&engine, "player-0").as_deref(), Some(&library[..2]));
    assert_eq!(
        known(&engine, "player-1"),
        None,
        "the opponent did not see the new order"
    );
}

#[test]
fn ponder_forgets_the_cards_when_its_controller_shuffles() {
    let mut engine = engine_with_library();
    let effects = spell_effects("Ponder", PONDER);
    let mut provider = Arranger {
        bottom: Vec::new(),
        shuffle: true,
    };
    resolve(&mut engine, "player-0", &effects, &mut provider);

    assert_eq!(engine.state.players[0].library.len(), 4);
    assert_eq!(known(&engine, "player-0"), None);
}

#[test]
fn scry_keeps_the_knowledge_of_cards_kept_on_top_and_sent_to_the_bottom() {
    for bottom in [Vec::new(), vec!["second"]] {
        let mut engine = engine_with_library();
        opponent_knows_the_top_card(&mut engine);
        let effects = spell_effects("Scry Source", "Scry 2.");
        let mut provider = Arranger {
            bottom: bottom.clone(),
            shuffle: false,
        };
        resolve(&mut engine, "player-0", &effects, &mut provider);

        let library = library_top_first(&engine);
        let expected = if bottom.is_empty() {
            library[..2].to_vec()
        } else {
            assert_eq!(library[0], "top");
            assert_eq!(library[4], "second");
            vec!["top".to_string(), "second".to_string()]
        };
        assert_eq!(known(&engine, "player-0"), Some(expected), "{bottom:?}");
        assert_eq!(known(&engine, "player-1"), None, "{bottom:?}");
    }
}

#[test]
fn an_opponents_unseen_reorder_or_addition_forgets_the_owners_knowledge() {
    let target_library = json!({
        "kind": "library",
        "player": { "kind": "chosenTarget", "id": "targetPlayer" },
    });
    let mut on_top = target_library.clone();
    on_top["position"] = json!("top");
    let opponent_reorder = json!([
        {
            "kind": "lookAtTopCards",
            "zone": target_library,
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "count": { "kind": "integer", "value": 2 },
            "bind": "looked",
        },
        {
            "kind": "chooseOrder",
            "id": "order",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "objects": { "kind": "boundObjects", "binding": "looked" },
        },
        {
            "kind": "moveCards",
            "cards": { "kind": "decisionResult", "decisionId": "order" },
            "to": on_top,
            "order": { "kind": "decisionOrder", "decisionId": "order" },
        },
    ]);
    let scry = spell_effects("Scry Source", "Scry 2.");
    let mut provider = Arranger {
        bottom: Vec::new(),
        shuffle: false,
    };

    let mut engine = engine_with_library();
    resolve(&mut engine, "player-0", &scry, &mut provider);
    assert!(known(&engine, "player-0").is_some());
    resolve(&mut engine, "player-1", &opponent_reorder, &mut provider);
    assert_eq!(
        known(&engine, "player-0"),
        None,
        "the owner did not see the opponent's order"
    );
    let library = library_top_first(&engine);
    assert_eq!(
        known(&engine, "player-1").as_deref(),
        Some(&library[..2]),
        "the opponent arranged the cards it looked at"
    );

    let mut engine = engine_with_library();
    engine.state.players[0].hand.push(test_instance(
        "hand-card",
        test_definition("hand-card", "Sorcery"),
        "player-0",
    ));
    resolve(&mut engine, "player-0", &scry, &mut provider);
    let addition = json!([{
        "kind": "moveCards",
        "cards": { "kind": "boundObjects", "binding": "added" },
        "to": on_top,
    }]);
    let mut bindings = BTreeMap::from([(
        "added".to_string(),
        RuntimeBinding::Objects(vec!["hand-card".to_string()]),
    )]);
    execute_effects_at_resolution_start(
        &mut engine,
        &addition,
        &source("player-1", "addition-source"),
        &mut bindings,
        &mut BTreeMap::new(),
        &mut provider,
    )
    .expect("the card is put on top of the library");
    assert_eq!(library_top_first(&engine)[0], "hand-card");
    assert_eq!(known(&engine, "player-0"), None);
}

/// Answers every order with the places of the cards it was given.
struct GivenOrder {
    places: Vec<usize>,
    asked: Vec<EngineDecisionRequest>,
}

impl DecisionProvider for GivenOrder {
    fn choose(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Err(EngineError::new(format!("unexpected choice: {request:?}")))
    }

    fn choose_card_instance_ids(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<Vec<String>, EngineError> {
        self.asked.push(request.clone());
        let Some(DecisionChoice::CardOrder {
            card_instance_ids, ..
        }) = request.choice.as_ref()
        else {
            return Err(EngineError::new("unexpected card choice"));
        };
        Ok(self
            .places
            .iter()
            .map(|place| card_instance_ids[*place].clone())
            .collect())
    }
}

/// Looks at the top `count` cards of a library of `count + 2` and puts them
/// back in the order of `places`; the library, top first.
fn looked_and_ordered(
    count: usize,
    places: Vec<usize>,
) -> (Result<Vec<String>, EngineError>, Vec<EngineDecisionRequest>) {
    let mut engine = test_engine(2);
    engine.state.players[0].library = (0..count + 2)
        .rev()
        .map(|index| {
            let id = format!("card-{index}");
            test_instance(&id, test_definition(&id, "Sorcery"), "player-0")
        })
        .collect();
    let own_library = json!({
        "kind": "library",
        "player": { "kind": "controllerOf", "object": { "kind": "self" } },
    });
    let mut on_top = own_library.clone();
    on_top["position"] = json!("top");
    let effects = json!([
        {
            "kind": "lookAtTopCards",
            "zone": own_library,
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "count": { "kind": "integer", "value": count },
            "bind": "looked",
        },
        {
            "kind": "chooseOrder",
            "id": "order",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "objects": { "kind": "boundObjects", "binding": "looked" },
        },
        {
            "kind": "moveCards",
            "cards": { "kind": "decisionResult", "decisionId": "order" },
            "to": on_top,
            "order": { "kind": "decisionOrder", "decisionId": "order" },
        },
    ]);
    let mut provider = GivenOrder {
        places,
        asked: Vec::new(),
    };
    let resolved = execute_effects_at_resolution_start(
        &mut engine,
        &effects,
        &source("player-0", "order-source"),
        &mut BTreeMap::new(),
        &mut BTreeMap::new(),
        &mut provider,
    );
    (resolved.map(|_| library_top_first(&engine)), provider.asked)
}

/// The order of many cards is asked, never enumerated: the answer is any
/// order of exactly these cards.
#[test]
fn any_number_of_cards_is_put_back_in_the_order_given() {
    // (coprime steps: neither the given order nor its reverse)
    for (count, step, listed) in [(5, 2, 120), (6, 5, 2), (7, 3, 2), (60, 7, 2)] {
        let places = (0..count)
            .map(|index| (index * step + 1) % count)
            .collect::<Vec<_>>();
        let (library, asked) = looked_and_ordered(count, places.clone());
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].options.len(), listed, "{count} cards");
        let Some(DecisionChoice::CardOrder {
            card_instance_ids,
            prompt,
            ..
        }) = asked[0].choice.as_ref()
        else {
            panic!("an order is asked");
        };
        assert_eq!(prompt.contains("only two of them"), listed == 2, "{prompt}");
        let mut expected = places
            .iter()
            .map(|place| card_instance_ids[*place].clone())
            .collect::<Vec<_>>();
        expected.extend([format!("card-{count}"), format!("card-{}", count + 1)]);
        assert_eq!(library.expect("the order is legal"), expected);
    }
}

#[test]
fn an_order_with_a_missing_or_repeated_card_is_refused() {
    for places in [vec![0, 1, 2, 3, 4, 5], vec![0, 1, 2, 3, 4, 5, 5]] {
        let (library, _) = looked_and_ordered(7, places);
        assert!(library.is_err());
    }
}
