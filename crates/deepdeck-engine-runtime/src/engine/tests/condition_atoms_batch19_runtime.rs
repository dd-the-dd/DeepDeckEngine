//! Runtime evaluation of the batch-19 condition atoms: a departed target's
//! last-known colors and this-turn damage history (CR 608.2h), any player's
//! main or combat phase (CR 505.1, 506.1) and the game's first turn (CR
//! 103.8).
use super::*;

fn departure_stack_object() -> StackObject {
    StackObject {
        id: "stack:departure".to_string(),
        controller: "player-0".to_string(),
        card: test_instance(
            "departure-source",
            test_definition("departure-source", "Sorcery"),
            "player-0",
        ),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: None,
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([(
            "target-0".to_string(),
            TargetRef::Permanent {
                instance_id: "departed-creature".to_string(),
            },
        )]),
    }
}

fn departed(filter: Value) -> Value {
    let condition = json!({
        "kind": "departedObjectMatches",
        "object": { "kind": "chosenTarget", "id": "target-0" },
        "where": filter,
    });
    assert!(event_history::departed_object_condition_supported(
        &condition
    ));
    condition
}

fn engine_with_green_creature() -> GameEngine {
    let mut engine = test_engine(2);
    let mut definition = test_definition("departed-creature", "Creature - Spider");
    definition.mana_cost = "{1}{G}".to_string();
    engine.state.players[1].battlefield.push(test_instance(
        "departed-creature",
        definition,
        "player-1",
    ));
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

fn holds(engine: &GameEngine, condition: &Value) -> bool {
    engine.runtime_condition_value(
        condition,
        &departure_stack_object(),
        &BTreeMap::new(),
        &BTreeMap::new(),
    )
}

/// Gloomlance (`Destroy target creature. If that creature was green or
/// white, ...`): the departed creature answers the colors it had on the
/// battlefield, not the colors of the card in its new zone.
#[test]
fn a_departed_target_answers_its_last_known_colors() {
    let mut engine = engine_with_green_creature();
    let green_or_white = departed(json!({
        "kind": "or",
        "operands": [
            { "kind": "colorContains", "value": "Green" },
            { "kind": "colorContains", "value": "White" },
        ],
    }));
    let blue = departed(json!({ "kind": "colorContains", "value": "Blue" }));
    let not_blue = departed(json!({ "kind": "colorDoesNotContain", "value": "Blue" }));
    engine
        .move_permanent_to_graveyard("departed-creature", "destroyed")
        .expect("the creature is destroyed");
    assert!(engine.permanent_position("departed-creature").is_none());
    assert!(holds(&engine, &green_or_white));
    assert!(!holds(&engine, &blue));
    assert!(holds(&engine, &not_blue));
    assert!(
        !state_condition_atoms::departure_record_atom_supported(
            &json!({ "kind": "colorContains", "value": "Purple" })
        ),
        "an unknown color name is refused"
    );
}

/// Sold Out (`Exile target creature. If it was dealt damage this turn,
/// ...`): the departure keeps the turn's damage history of the permanent,
/// both as recipient and as source.
#[test]
fn a_departed_target_answers_its_damage_history_of_this_turn() {
    let mut engine = engine_with_green_creature();
    let was_dealt = departed(json!({ "kind": "wasDealtDamageThisTurn" }));
    let dealt = departed(json!({ "kind": "dealtDamageThisTurn" }));
    engine.record_event(
        "damageDealt",
        None,
        Some("departed-creature".to_string()),
        json!({ "amount": 0, "combat": false, "source": "someone-else" }),
    );
    engine.record_event(
        "damageDealt",
        Some("player-0".to_string()),
        None,
        json!({ "amount": 2, "combat": true, "source": "departed-creature" }),
    );
    engine
        .return_permanent_to_hand("departed-creature")
        .expect("the creature is bounced");
    assert!(
        !holds(&engine, &was_dealt),
        "prevented (zero) damage is not damage dealt"
    );
    assert!(holds(&engine, &dealt));

    let mut engine = engine_with_green_creature();
    engine.record_event(
        "damageDealt",
        None,
        Some("departed-creature".to_string()),
        json!({ "amount": 3, "combat": false, "source": "someone-else" }),
    );
    engine
        .move_permanent_to_graveyard("departed-creature", "destroyed")
        .expect("the creature is destroyed");
    assert!(holds(&engine, &was_dealt));
    assert!(!holds(&engine, &dealt));
}

/// Sokenzan (`If it's a main phase, ...`): any player's main phase is the
/// two main-phase steps; a combat step is not.
#[test]
fn any_main_phase_is_read_on_the_current_step() {
    let mut engine = test_engine(2);
    let main_phase = json!({
        "kind": "duringSteps",
        "steps": ["precombatMain", "postcombatMain"],
    });
    assert!(condition_supported(&main_phase));
    let stack_object = departure_stack_object();
    for (step, expected) in [
        (GameStep::PrecombatMain, true),
        (GameStep::PostcombatMain, true),
        (GameStep::DeclareAttackers, false),
        (GameStep::Upkeep, false),
    ] {
        engine.state.step = step;
        // The phase belongs to whichever player is active.
        engine.state.active_player = 1;
        assert_eq!(
            engine.runtime_condition_value(
                &main_phase,
                &stack_object,
                &BTreeMap::new(),
                &BTreeMap::new()
            ),
            expected
        );
    }
}

/// Necropotence Avatar (`if it's not the first turn of the game, ...`).
#[test]
fn the_first_turn_of_the_game_is_turn_one() {
    let mut engine = test_engine(2);
    let first_turn = json!({ "kind": "isFirstTurnOfGame" });
    let not_first_turn = json!({ "kind": "not", "operand": first_turn.clone() });
    assert!(condition_supported(&first_turn));
    assert!(condition_supported(&not_first_turn));
    let stack_object = departure_stack_object();
    let value = |engine: &GameEngine, condition: &Value| {
        engine.runtime_condition_value(condition, &stack_object, &BTreeMap::new(), &BTreeMap::new())
    };
    engine.state.turn_number = 1;
    assert!(value(&engine, &first_turn));
    assert!(!value(&engine, &not_first_turn));
    engine.state.turn_number = 2;
    assert!(!value(&engine, &first_turn));
    assert!(value(&engine, &not_first_turn));
}
