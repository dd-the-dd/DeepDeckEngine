//! Runtime proof of a collection loop variable (CR 608.2c): `For each
//! creature you control, create a token that's a copy of that creature.`
//! The collection is fixed before the first pass, each member is bound in
//! turn, and the copies the loop creates are not themselves iterated.
use super::super::*;

struct FirstOptionProvider;

impl DecisionProvider for FirstOptionProvider {
    fn choose(
        &mut self,
        _state: &GameState,
        _request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        Ok(0)
    }
}

fn definition(id: &str, types: &str) -> CardDefinition {
    serde_json::from_value(
        json!({"id":id,"name":id,"typeLine":types,"manaCost":"{1}","power":"2","toughness":"2"}),
    )
    .unwrap()
}

fn engine() -> GameEngine {
    let mut engine = GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|n| PlayerDeck {
                    id: format!("player-{n}"),
                    name: format!("Player {n}"),
                    starting_life: 20,
                    cards: vec![definition("filler", "Basic Land - Island"); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        2214,
    )
    .unwrap();
    engine.state.players[0].battlefield.push(card_instance(
        "player-0",
        &definition("executor", "Sorcery"),
        801,
    ));
    for (player, name, seed) in [(0, "Bear", 802), (0, "Elk", 803), (1, "Opposing Wolf", 804)] {
        engine.state.players[player].battlefield.push(card_instance(
            &format!("player-{player}"),
            &definition(name, "Creature - Beast"),
            seed,
        ));
    }
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture construction precedes references");
    engine
}

fn copy_loop() -> Value {
    json!({"kind":"forEachObject",
        "objects":{"kind":"eachPermanent","where":{"kind":"cardTypeContains","value":"Creature"},
            "player":{"kind":"controllerOf","object":{"kind":"self"}}},
        "bind":"iteratedMember0",
        "effects":[{"kind":"createTokens","quantity":{"kind":"integer","value":1},
            "token":{"kind":"copyOf","object":{"kind":"boundValue","id":"iteratedMember0"},"except":[]}}]})
}

#[test]
fn each_collection_member_is_copied_once_and_copies_are_not_iterated() {
    let mut engine = engine();
    let rule = json!({"kind":"spellAbility","source":{"kind":"self"},"effects":[copy_loop()]});
    assert!(rule_is_executable(&rule));
    engine
        .execute_canonical_rule(
            CanonicalRuleExecution {
                controller_id: "player-0".to_string(),
                source_definition_id: "executor".to_string(),
                rule,
                decisions: BTreeMap::new(),
                targets: BTreeMap::new(),
            },
            &mut FirstOptionProvider,
        )
        .unwrap();
    let names = |player: usize, tokens: bool| {
        let mut names: Vec<String> = engine.state.players[player]
            .battlefield
            .iter()
            .filter(|card| card.definition.is_token == tokens)
            .map(|card| card.definition.name.clone())
            .collect();
        names.sort();
        names
    };
    assert_eq!(names(0, true), vec!["Bear".to_string(), "Elk".to_string()]);
    assert!(
        names(1, true).is_empty(),
        "an opponent's creature is outside the collection"
    );
}

/// A loop variable is only readable inside its frame: outside the loop the
/// binding is absent, so a reader of it fails instead of picking a member.
#[test]
fn the_loop_variable_is_not_executable_outside_its_frame() {
    let rule = json!({"kind":"spellAbility","source":{"kind":"self"},"effects":[copy_loop(),
        {"kind":"createTokens","quantity":{"kind":"integer","value":1},
            "token":{"kind":"copyOf","object":{"kind":"boundValue","id":"iteratedMember0"},"except":[]}}]});
    let mut engine = engine();
    let result = engine.execute_canonical_rule(
        CanonicalRuleExecution {
            controller_id: "player-0".to_string(),
            source_definition_id: "executor".to_string(),
            rule,
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
        },
        &mut FirstOptionProvider,
    );
    let copies = engine.state.players[0]
        .battlefield
        .iter()
        .filter(|card| card.definition.is_token)
        .count();
    assert!(
        result.is_err() || copies == 2,
        "no third copy of an unbound member"
    );
}
