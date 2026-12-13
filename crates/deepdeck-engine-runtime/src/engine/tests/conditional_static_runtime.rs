//! A static ability's `condition` (CR 611.3a, "as long as") is evaluated
//! continuously with the source and controller: each query re-reads the
//! current game state, so the effect appears and disappears with it.
use super::*;

fn conditional_rule(condition: Value) -> Value {
    json!({
        "kind": "staticAbility",
        "source": { "kind": "self" },
        "activeWhile": {
            "kind": "inZone",
            "object": { "kind": "self" },
            "zone": { "kind": "battlefield" },
        },
        "condition": condition,
        "modifiers": [
            {
                "kind": "modifyPowerToughness",
                "objects": { "kind": "self" },
                "power": 1,
                "toughness": 0,
            },
            { "kind": "grantKeyword", "objects": { "kind": "self" }, "keyword": "flying" },
        ],
    })
}

fn engine_with_source(condition: Value) -> GameEngine {
    let mut engine = test_engine(2);
    let mut definition = test_definition("conditional-source", "Creature - Test");
    definition.rules = vec![conditional_rule(condition)];
    engine.state.players[0].battlefield.push(test_instance(
        "conditional-source",
        definition,
        "player-0",
    ));
    engine
}

fn source_state(engine: &GameEngine) -> (bool, i32) {
    let source = engine.state.players[0].battlefield[0].clone();
    let power =
        GameEngine::effective_power_toughness(&engine.state)[&source.instance_id].current_power;
    (
        engine.permanent_has_effective_keyword(&source, "flying"),
        power,
    )
}

#[test]
fn graveyard_count_condition_toggles_keyword_and_power_with_the_state() {
    let mut engine = engine_with_source(json!({
        "kind": "compare",
        "operator": ">=",
        "left": {
            "kind": "countCards",
            "zone": { "kind": "graveyard", "player": { "kind": "controllerOf", "object": { "kind": "self" } } },
            "where": null,
        },
        "right": { "kind": "integer", "value": 2 },
    }));
    assert_eq!(source_state(&engine), (false, 2), "condition not yet met");

    for id in ["card-a", "card-b"] {
        engine.state.players[0].graveyard.push(test_instance(
            id,
            test_definition(id, "Sorcery"),
            "player-0",
        ));
    }
    assert_eq!(
        source_state(&engine),
        (true, 3),
        "condition met: both modifiers apply"
    );

    engine.state.players[0].graveyard.pop();
    assert_eq!(
        source_state(&engine),
        (false, 2),
        "condition lapses: nothing is latched"
    );
}

#[test]
fn source_state_condition_is_evaluated_on_the_source_permanent() {
    let mut engine = engine_with_source(json!({
        "kind": "not",
        "operand": { "kind": "isTapped", "object": { "kind": "self" } },
    }));
    assert_eq!(source_state(&engine), (true, 3), "untapped source");
    engine.state.players[0].battlefield[0].tapped = true;
    assert_eq!(source_state(&engine), (false, 2), "tapped source");
}

#[test]
fn controller_event_history_condition_counts_only_the_current_turn() {
    let mut engine = engine_with_source(json!({
        "kind": "compare",
        "operator": ">=",
        "left": {
            "kind": "countEventsThisTurn",
            "event": "cardDrawn",
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
            "where": null,
        },
        "right": { "kind": "integer", "value": 1 },
    }));
    assert_eq!(source_state(&engine), (false, 2));
    engine.state.players[0].library.push(test_instance(
        "drawn-card",
        test_definition("drawn-card", "Land"),
        "player-0",
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .draw_cards("player-0", 1)
        .expect("controller draws a card");
    assert_eq!(source_state(&engine), (true, 3));
    engine.state.turn_number += 1;
    assert_eq!(
        source_state(&engine),
        (false, 2),
        "history of an earlier turn does not count"
    );
}

/// The compiled static of a creature with printed `power`/`toughness`.
fn compiled_creature(id: &str, type_line: &str, power: &str, rule: &str) -> CardDefinition {
    serde_json::from_value(json!({
        "id": id, "name": id, "typeLine": type_line,
        "power": power, "toughness": power,
        "rules": [serde_json::from_str::<Value>(rule).expect("compiled rule is JSON")],
    }))
    .expect("compiled definition is valid")
}

fn current_stats(engine: &GameEngine, id: &str) -> (i32, i32) {
    let stats = &GameEngine::effective_power_toughness(&engine.state)[id];
    (stats.current_power, stats.current_toughness)
}

// Dragon's Rage Channeler as compiled from its Oracle text (delirium, CR 611.3a).
const DELIRIUM_RULE: &str = r#"{"activeWhile":{"kind":"inZone","object":{"kind":"self"},"zone":{"kind":"battlefield"}},"condition":{"kind":"compare","left":{"kind":"countDistinctCardTypes","zone":{"kind":"graveyard","player":{"kind":"controllerOf","object":{"kind":"self"}}}},"operator":">=","right":{"kind":"integer","value":4}},"kind":"staticAbility","modifiers":[{"kind":"modifyPowerToughness","objects":{"kind":"self"},"power":{"kind":"integer","value":2},"toughness":{"kind":"integer","value":2}},{"keyword":"flying","kind":"grantKeyword","objects":{"kind":"self"}},{"kind":"attackEachCombatIfAble","object":{"kind":"self"}}],"source":{"kind":"self"}}"#;
// The Construct token as compiled from its Oracle text.
const CONSTRUCT_RULE: &str = r#"{"activeWhile":{"kind":"inZone","object":{"kind":"self"},"zone":{"kind":"battlefield"}},"kind":"staticAbility","modifiers":[{"kind":"modifyPowerToughness","objects":{"kind":"self"},"power":{"kind":"countPermanents","player":{"kind":"controllerOf","object":{"kind":"self"}},"where":{"kind":"cardTypeContains","value":"Artifact"}},"toughness":{"kind":"countPermanents","player":{"kind":"controllerOf","object":{"kind":"self"}},"where":{"kind":"cardTypeContains","value":"Artifact"}}}],"source":{"kind":"self"}}"#;

#[test]
fn delirium_grows_the_creature_with_four_card_types_in_its_graveyard() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield.push(test_instance(
        "channeler",
        compiled_creature("channeler", "Creature - Human Shaman", "1", DELIRIUM_RULE),
        "player-0",
    ));
    for (id, type_line) in [
        ("bolt", "Instant"),
        ("ponder", "Sorcery"),
        ("forest", "Land"),
    ] {
        engine.state.players[0].graveyard.push(test_instance(
            id,
            test_definition(id, type_line),
            "player-0",
        ));
    }
    assert_eq!(
        current_stats(&engine, "channeler"),
        (1, 1),
        "three card types: no delirium"
    );

    engine.state.players[1].graveyard.push(test_instance(
        "opposing-relic",
        test_definition("opposing-relic", "Artifact"),
        "player-1",
    ));
    assert_eq!(
        current_stats(&engine, "channeler"),
        (1, 1),
        "an opponent's graveyard does not count"
    );

    engine.state.players[0].graveyard.push(test_instance(
        "bauble",
        test_definition("bauble", "Artifact"),
        "player-0",
    ));
    assert_eq!(
        current_stats(&engine, "channeler"),
        (3, 3),
        "four card types: +2/+2"
    );
}

#[test]
fn a_construct_counts_every_artifact_its_controller_controls() {
    let mut engine = test_engine(2);
    engine.state.players[0].battlefield.push(test_instance(
        "construct",
        compiled_creature(
            "construct",
            "Token Artifact Creature - Construct",
            "0",
            CONSTRUCT_RULE,
        ),
        "player-0",
    ));
    assert_eq!(
        current_stats(&engine, "construct"),
        (1, 1),
        "the Construct is an artifact itself"
    );

    engine.state.players[0].battlefield.push(test_instance(
        "relic",
        test_definition("relic", "Artifact"),
        "player-0",
    ));
    engine.state.players[1].battlefield.push(test_instance(
        "opposing-relic",
        test_definition("opposing-relic", "Artifact"),
        "player-1",
    ));
    assert_eq!(
        current_stats(&engine, "construct"),
        (2, 2),
        "only its controller's artifacts count"
    );
}
