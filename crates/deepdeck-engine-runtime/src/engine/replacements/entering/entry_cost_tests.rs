use super::super::super::*;

struct FirstOption;
impl DecisionProvider for FirstOption {
    fn choose(&mut self, _: &GameState, _: &EngineDecisionRequest) -> Result<usize, EngineError> {
        Ok(0)
    }
}

fn definition(id: &str, types: &str) -> CardDefinition {
    serde_json::from_value(json!({"id":id,"name":id,"typeLine":types,"manaCost":""})).unwrap()
}

fn engine() -> GameEngine {
    GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|n| PlayerDeck {
                    id: format!("player-{n}"),
                    name: format!("Player {n}"),
                    starting_life: 20,
                    cards: vec![definition("filler", "Basic Land — Island"); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        615,
    )
    .unwrap()
}

/// `If this land would enter, sacrifice a Swamp instead. If you do, put
/// this land onto the battlefield. If you don't, put it into its owner's
/// graveyard.` as the parser lowers it.
fn lake_of_the_dead(optional: bool) -> CardInstance {
    let mut definition = definition("lake", "Land");
    definition.rules = vec![json!({
        "kind":"replacementEffect",
        "source":{"kind":"self"},
        "event":{"kind":"wouldEnterBattlefield","object":{"kind":"self"}},
        "decisions":[{
            "id":"entryCost",
            "kind":"payEntryCost",
            "cost":{"kind":"sacrificePermanent","where":{"kind":"subtypeContains","value":"Swamp"}},
            "optional":optional,
        }],
        "replacement":[{
            "kind":"conditional",
            "condition":{"kind":"costWasPaid","decisionId":"entryCost","value":false},
            "then":[{"kind":"replaceEntryDestination","destination":"graveyard"}],
            "else":[],
        }],
    })];
    card_instance("player-0", &definition, 40)
}

fn swamp(engine: &mut GameEngine) -> String {
    let card = card_instance("player-0", &definition("swamp", "Basic Land — Swamp"), 41);
    let id = card.instance_id.clone();
    engine.state.players[0].battlefield.push(card);
    // A sacrificed permanent is an admitted battlefield incarnation.
    engine.admit_explicit_test_fixture_objects().unwrap();
    id
}

#[test]
fn the_lowered_entry_cost_rule_is_supported() {
    let lake = lake_of_the_dead(false);
    assert!(
        lake.definition
            .printed_rules()
            .iter()
            .all(replacement_rule_supported)
    );
}

#[test]
fn an_unpaid_entry_cost_sends_the_land_to_its_owners_graveyard() {
    let mut engine = engine();
    let mut lake = lake_of_the_dead(false);
    engine
        .apply_enter_replacements_allowing_replaced_entry(&mut lake, &mut FirstOption)
        .unwrap();
    assert_eq!(lake.flags.get("enterGraveyardInstead"), Some(&true));
}

#[test]
fn a_paid_entry_cost_sacrifices_the_swamp_and_keeps_the_entry() {
    let mut engine = engine();
    let swamp_id = swamp(&mut engine);
    let mut lake = lake_of_the_dead(false);
    engine
        .apply_enter_replacements_allowing_replaced_entry(&mut lake, &mut FirstOption)
        .unwrap();
    assert_ne!(lake.flags.get("enterGraveyardInstead"), Some(&true));
    assert!(engine.state.players[0].battlefield.is_empty());
    assert!(
        engine.state.players[0]
            .graveyard
            .iter()
            .any(|card| card.instance_id == swamp_id)
    );
}

#[test]
fn an_entry_path_that_cannot_move_the_object_rejects_a_replaced_entry() {
    let mut engine = engine();
    let mut lake = lake_of_the_dead(false);
    let error = engine
        .apply_enter_replacements(&mut lake, &mut FirstOption)
        .unwrap_err();
    assert!(error.to_string().contains("cannot move it there"));
}

fn stack_object(engine: &GameEngine) -> StackObject {
    StackObject {
        id: "stack:entry-cost".into(),
        controller: "player-0".into(),
        card: engine.state.players[0].library[0].clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("spellAbility".into()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    }
}

/// `put it onto the battlefield` from `zone` through the shared card move.
fn put_onto_battlefield(engine: &mut GameEngine, lake_id: &str) {
    let stack = stack_object(engine);
    let mut bindings = BTreeMap::from([(
        "chosen".to_string(),
        RuntimeBinding::Objects(vec![lake_id.to_string()]),
    )]);
    engine
        .execute_effects(
            &json!([{
                "kind": "moveCards",
                "cards": {"kind": "boundObjects", "binding": "chosen"},
                "to": {
                    "kind": "battlefield",
                    "player": {"kind": "controllerOf", "object": {"kind": "self"}},
                    "tapped": false,
                },
            }]),
            &stack,
            &mut bindings,
            &mut BTreeMap::new(),
            &mut FirstOption,
        )
        .expect("a replaced entry on a card move is not an engine error");
}

/// CR 614.1c, 614.12: an entry cost applies on every path a card enters
/// by, not only casting or a land play. Unpaid, the card goes to its
/// owner's graveyard instead, from a hand or from a graveyard.
#[test]
fn an_unpaid_entry_cost_on_a_card_move_puts_the_card_into_its_owners_graveyard() {
    for zone in ["hand", "graveyard"] {
        let mut engine = engine();
        let lake = lake_of_the_dead(false);
        let lake_id = lake.instance_id.clone();
        match zone {
            "hand" => engine.state.players[0].hand.push(lake),
            _ => engine.state.players[0].graveyard.push(lake),
        }
        engine.admit_explicit_test_fixture_objects().unwrap();
        put_onto_battlefield(&mut engine, &lake_id);
        assert!(engine.permanent_position(&lake_id).is_none(), "{zone}");
        assert!(
            engine.state.players[0]
                .graveyard
                .iter()
                .any(|card| card.instance_id == lake_id),
            "{zone}: in its owner's graveyard"
        );
        assert!(engine.state.players[0].hand.is_empty(), "{zone}");
        let replaced = engine
            .state
            .events
            .iter()
            .any(|event| event.kind == "permanentEntryReplaced");
        assert!(replaced, "{zone}: the replaced entry is recorded");
    }
}

/// The same move keeps the entry when the cost is paid.
#[test]
fn a_paid_entry_cost_on_a_card_move_keeps_the_entry() {
    let mut engine = engine();
    swamp(&mut engine);
    let lake = lake_of_the_dead(false);
    let lake_id = lake.instance_id.clone();
    engine.state.players[0].graveyard.push(lake);
    engine.admit_explicit_test_fixture_objects().unwrap();
    put_onto_battlefield(&mut engine, &lake_id);
    assert!(engine.permanent_position(&lake_id).is_some());
}

/// A token whose entry is replaced by the graveyard is never created on
/// the battlefield (CR 111.7, 704.5d).
#[test]
fn a_token_whose_entry_is_replaced_is_not_created() {
    let mut engine = engine();
    let mut token = lake_of_the_dead(false);
    token.definition.is_token = true;
    assert!(
        !engine
            .apply_enter_replacements_to_token(&mut token, &mut FirstOption)
            .unwrap()
    );
    assert!(!token.flags.contains_key("enterGraveyardInstead"));
}
