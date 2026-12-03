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
