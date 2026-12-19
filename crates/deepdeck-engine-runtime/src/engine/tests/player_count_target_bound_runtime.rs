//! `Any number of target players` bounds its targets by the players in the
//! game (CR 115.1, 601.2c): the count is read while the ability is declared,
//! not only once it resolves.
use super::*;

fn any_number_of_target_players(maximum: Value) -> Value {
    json!({
        "kind": "activatedAbility",
        "source": { "kind": "self" },
        "costs": [{ "kind": "tap", "object": { "kind": "self" } }],
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [{
                "kind": "chooseTargets",
                "id": "targetPlayer",
                "candidates": { "kind": "players" },
                "minimum": 0,
                "maximum": maximum,
            }],
        },
        "effects": [{
            "kind": "drawCards",
            "count": { "kind": "integer", "value": 1 },
            "player": { "kind": "controllerOf", "object": { "kind": "self" } },
        }],
    })
}

fn activations(maximum: Value) -> usize {
    let mut definition = test_definition("player-pointer", "Creature \u{2014} Cleric");
    definition.rules = vec![any_number_of_target_players(maximum)];
    let mut engine = test_engine(2);
    engine.state.players[0]
        .battlefield
        .push(test_instance("pointer", definition, "player-0"));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| action.kind == ActionKind::ActivateAbility)
        .count()
}

#[test]
fn any_number_of_target_players_is_bounded_by_the_players_in_the_game() {
    let literal = activations(json!(2));
    assert!(literal > 0, "a literal bound of two players is offered");
    assert_eq!(
        activations(json!({ "kind": "countPlayers" })),
        literal,
        "with two players, `countPlayers` offers the same target sets as 2"
    );
}
