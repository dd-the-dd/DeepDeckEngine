//! Runtime proof of a damage history read for one recipient named by its
//! identity (`the damage already dealt to it this turn`, `the damage dealt
//! to target opponent this turn`, CR 120.3): the turn's `damageDealt`
//! records of that one permanent or player are totalled by amount; records
//! of another recipient, of an earlier turn, or of the other combat kind
//! are not.

use super::*;
use serde_json::json;

fn definition(id: &str) -> CardDefinition {
    CardDefinition {
        id: id.to_string(),
        name: id.to_string(),
        type_line: "Creature \u{2014} Dwarf".to_string(),
        mana_cost: "{2}{R}{R}".to_string(),
        power: Some("1".to_string()),
        toughness: Some("1".to_string()),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        rules: Vec::new(),
    }
}

/// A two-player game with the reading source and two damaged permanents.
fn game() -> (GameEngine, String, String) {
    let mut engine = GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|i| PlayerDeck {
                    id: format!("player-{i}"),
                    name: format!("Player {i}"),
                    starting_life: 20,
                    cards: vec![definition("filler"); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        25120,
    )
    .unwrap();
    let mut ids = Vec::new();
    for (index, (owner, name)) in [(0, "source"), (1, "victim"), (1, "bystander")]
        .into_iter()
        .enumerate()
    {
        let mut card = card_instance(&format!("player-{owner}"), &definition(name), 90 + index);
        engine.prepare_battlefield_entry_identity(&mut card);
        ids.push(card.instance_id.clone());
        engine.state.players[owner].battlefield.push(card);
    }
    (engine, ids[1].clone(), ids[2].clone())
}

fn stack_with_target(engine: &GameEngine, target: TargetRef) -> StackObject {
    StackObject {
        id: "history-reader".into(),
        controller: "player-0".into(),
        card: engine.state.players[0].battlefield[0].clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("activatedAbility".into()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::from([("operandTarget0at6".to_string(), target)]),
    }
}

fn permanent_damage(engine: &mut GameEngine, id: &str, amount: i32, combat: bool) {
    engine.record_event(
        "damageDealt",
        None,
        Some(id.to_string()),
        json!({ "amount": amount, "combat": combat }),
    );
}

fn player_damage(engine: &mut GameEngine, player: &str, amount: i32) {
    engine.record_event(
        "damageDealt",
        Some(player.to_string()),
        None,
        json!({ "amount": amount, "combat": false }),
    );
}

fn received(object_or_player: (&str, Value)) -> Value {
    let mut count = json!({
        "kind": "countEventsThisTurn",
        "event": "damageDealt",
        "measure": "amount",
        "where": Value::Null,
    });
    count[object_or_player.0] = object_or_player.1;
    count
}

fn chosen() -> Value {
    json!({ "kind": "chosenTarget", "id": "operandTarget0at6" })
}

#[test]
fn a_targeted_permanent_totals_only_its_own_damage_of_this_turn() {
    let (mut engine, victim, bystander) = game();
    permanent_damage(&mut engine, &victim, 7, false);
    engine.state.turn_number += 1;
    permanent_damage(&mut engine, &victim, 2, true);
    permanent_damage(&mut engine, &bystander, 5, false);
    permanent_damage(&mut engine, &victim, 3, false);
    player_damage(&mut engine, "player-1", 4);
    let expression = received(("object", chosen()));
    assert!(event_history_supported(&expression));
    let stack = stack_with_target(
        &engine,
        TargetRef::Permanent {
            instance_id: victim.clone(),
        },
    );
    assert_eq!(
        engine.runtime_event_history_count(&expression, &stack, &BTreeMap::new()),
        Some(5)
    );
    // The same target with a combat restriction reads only that kind.
    let mut combat = expression.clone();
    combat["detail"] = json!({ "combat": true });
    assert_eq!(
        engine.runtime_event_history_count(&combat, &stack, &BTreeMap::new()),
        Some(2)
    );
}

#[test]
fn an_unresolved_or_non_permanent_object_reference_is_no_count() {
    let (mut engine, victim, _) = game();
    permanent_damage(&mut engine, &victim, 3, false);
    let expression = received(("object", chosen()));
    // A player chosen for the slot is no permanent recipient.
    let stack = stack_with_target(
        &engine,
        TargetRef::Player {
            player_id: "player-1".into(),
        },
    );
    assert_eq!(
        engine.runtime_event_history_count(&expression, &stack, &BTreeMap::new()),
        None
    );
    // Outside a resolving stack object no target resolves.
    let source = engine.state.players[0].battlefield[0].clone();
    assert_eq!(
        engine.event_history_count(&expression, "player-0", Some(&source)),
        None
    );
    // An unknown object reference is refused at the support boundary.
    assert!(!event_history_supported(&received((
        "object",
        json!({ "kind": "someUnknownObject" })
    ))));
}

#[test]
fn a_targeted_player_totals_only_the_damage_dealt_to_that_player() {
    let (mut engine, victim, _) = game();
    player_damage(&mut engine, "player-1", 4);
    player_damage(&mut engine, "player-1", 2);
    player_damage(&mut engine, "player-0", 9);
    permanent_damage(&mut engine, &victim, 3, false);
    let expression = received(("player", chosen()));
    assert!(event_history_supported(&expression));
    let stack = stack_with_target(
        &engine,
        TargetRef::Player {
            player_id: "player-1".into(),
        },
    );
    assert_eq!(
        engine.runtime_event_history_count(&expression, &stack, &BTreeMap::new()),
        Some(6)
    );
}
