//! Runtime proofs of the `whose controller` relations of the shared object
//! query (batch 28):
//!
//! - `whose controller controls an Island` (Dwarven Sea Clan, CR 108.4):
//!   an anchor permanent shares the candidate's controller;
//! - `whose controller was dealt [combat] damage by this creature this
//!   turn` (Steel Hellkite, CR 120.1, 510.2): a damage record of this turn
//!   names an anchor as the source and the candidate's controller as the
//!   damaged player.

use super::super::*;
use serde_json::json;

fn definition(id: &str, type_line: &str) -> CardDefinition {
    CardDefinition {
        id: id.to_string(),
        name: id.to_string(),
        type_line: type_line.to_string(),
        mana_cost: "{1}".to_string(),
        power: Some("2".to_string()),
        toughness: Some("2".to_string()),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        rules: Vec::new(),
    }
}

fn engine() -> GameEngine {
    GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|i| PlayerDeck {
                    id: format!("player-{i}"),
                    name: format!("Player {i}"),
                    starting_life: 20,
                    cards: vec![definition("filler", "Creature \u{2014} Bear"); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        2828,
    )
    .unwrap()
}

/// Puts a permanent of `type_line` onto `player`'s battlefield.
fn permanent(engine: &mut GameEngine, player: usize, id: &str, type_line: &str) -> CardInstance {
    let mut card = engine.state.players[player].library[0].clone();
    card.instance_id = id.to_string();
    card.definition = definition(id, type_line).into();
    card.printed_definition = None;
    card.flags.clear();
    card.counters.clear();
    card.controller = format!("player-{player}");
    engine.state.players[player].battlefield.push(card.clone());
    card
}

fn view(card: &CardInstance) -> runtime_object_filter::ObjectFilterView<'_> {
    runtime_object_filter::ObjectFilterView::Permanent(card)
}

#[test]
fn controller_controls_anchor_reads_the_anchor_controller_on_the_battlefield() {
    let mut engine = engine();
    let island = permanent(&mut engine, 1, "island", "Basic Land \u{2014} Island");
    let theirs = permanent(&mut engine, 1, "theirs", "Creature \u{2014} Bear");
    let mine = permanent(&mut engine, 0, "mine", "Creature \u{2014} Bear");
    let unprepared = json!({
        "kind": "controllerControlsAnchor",
        "object": { "kind": "self" },
    });
    assert!(object_relation_eval::relation_atom_supported(&unprepared));
    let prepared = json!({
        "kind": "controllerControlsAnchor",
        "object": { "kind": "self" },
        "anchorIds": [island.instance_id],
    });
    assert!(engine.eval_object_relation(&prepared, view(&theirs)));
    // A creature of the player who controls no anchor is not related.
    assert!(!engine.eval_object_relation(&prepared, view(&mine)));
    // An anchor that left the battlefield has no controller (CR 108.4).
    engine.state.players[1]
        .battlefield
        .retain(|card| card.instance_id != "island");
    assert!(!engine.eval_object_relation(&prepared, view(&theirs)));
    // An unprepared atom never matches.
    assert!(!engine.eval_object_relation(&unprepared, view(&theirs)));
}

#[test]
fn controller_damage_history_reads_this_turns_player_damage_from_the_anchor() {
    let mut engine = engine();
    let hellkite = permanent(
        &mut engine,
        0,
        "hellkite",
        "Artifact Creature \u{2014} Dragon",
    );
    let theirs = permanent(&mut engine, 1, "theirs", "Artifact");
    let mine = permanent(&mut engine, 0, "mine", "Artifact");
    let any = json!({
        "kind": "controllerDealtDamageByAnchorThisTurn",
        "object": { "kind": "self" },
        "anchorIds": [hellkite.instance_id],
    });
    let combat = json!({
        "kind": "controllerDealtCombatDamageByAnchorThisTurn",
        "object": { "kind": "self" },
        "anchorIds": ["hellkite"],
    });
    assert!(!engine.eval_object_relation(&any, view(&theirs)));
    engine.record_event(
        "damageDealt",
        Some("player-1".to_string()),
        None,
        json!({ "amount": 3, "combat": false, "source": "hellkite" }),
    );
    assert!(engine.eval_object_relation(&any, view(&theirs)));
    // Noncombat damage does not satisfy the combat relation (CR 510.2).
    assert!(!engine.eval_object_relation(&combat, view(&theirs)));
    // The damaged player is the candidate's controller, not anyone else.
    assert!(!engine.eval_object_relation(&any, view(&mine)));
    engine.record_event(
        "damageDealt",
        Some("player-1".to_string()),
        None,
        json!({ "amount": 4, "combat": true, "source": "hellkite" }),
    );
    assert!(engine.eval_object_relation(&combat, view(&theirs)));
    // Damage to a permanent is not damage to its controller.
    engine.record_event(
        "damageDealt",
        None,
        Some("mine".to_string()),
        json!({ "amount": 2, "combat": true, "source": "hellkite" }),
    );
    assert!(!engine.eval_object_relation(&combat, view(&mine)));
    // A record of an earlier turn is not this turn's history.
    engine.state.turn_number += 1;
    assert!(!engine.eval_object_relation(&any, view(&theirs)));
}
