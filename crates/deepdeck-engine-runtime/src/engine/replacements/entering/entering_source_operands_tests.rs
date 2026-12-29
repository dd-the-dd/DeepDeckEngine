//! The entering object's cast record bound into its copy choice (CR
//! 601.2h, 614.12, 707.9).
use super::super::super::super::*;

fn definition(id: &str, types: &str, mana_cost: &str) -> CardDefinition {
    serde_json::from_value(
        json!({"id":id,"name":id,"typeLine":types,"manaCost":mana_cost,"power":"1","toughness":"1"}),
    )
    .unwrap()
}

fn engine() -> GameEngine {
    GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|n| PlayerDeck {
                    id: format!("player-{n}"),
                    name: format!("Player {n}"),
                    starting_life: 20,
                    cards: vec![definition("filler", "Basic Land — Island", ""); 12],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        707,
    )
    .unwrap()
}

/// The `where` of the copy choice the compiler emits for Mockingbird.
const FILTER: &str = r#"{"kind":"and","operands":[
    {"kind":"cardTypeContains","value":"Creature"},
    {"kind":"compare","operator":"<=",
     "left":{"kind":"manaValueOf","object":{"kind":"candidate"}},
     "right":{"kind":"manaSpentToCast","spell":{"kind":"self"}}}]}"#;

fn entering_bird(spent: usize) -> CardInstance {
    let mut card = card_instance(
        "player-0",
        &definition("bird", "Creature — Bird", "{X}{U}"),
        70,
    );
    card.flags.insert("wasCast".to_string(), true);
    card.flags.insert("manaSpentRecorded".to_string(), true);
    for threshold in 1..=spent {
        card.flags
            .insert(format!("manaSpent:total:{threshold}"), true);
    }
    card
}

#[test]
fn the_copy_choice_compares_candidates_with_the_mana_spent_on_the_entering_object() {
    let mut engine = engine();
    let cheap = card_instance(
        "player-1",
        &definition("cheap", "Creature — Elf", "{1}{G}"),
        71,
    );
    let costly = card_instance(
        "player-1",
        &definition("costly", "Creature — Giant", "{4}{R}"),
        72,
    );
    engine.state.players[1].battlefield = vec![cheap.clone(), costly.clone()];
    let filter: Value = serde_json::from_str(FILTER).unwrap();
    let bound = engine
        .entering_source_bound_filter(&entering_bird(3), &filter)
        .expect("the entering object has a cast record");
    assert!(engine.permanent_state_matches(&cheap, &bound));
    assert!(!engine.permanent_state_matches(&costly, &bound));
    // Put onto the battlefield without being cast: no mana was spent (CR
    // 601.2h), so only a mana value 0 permanent qualifies.
    let uncast = card_instance(
        "player-0",
        &definition("bird", "Creature — Bird", "{X}{U}"),
        73,
    );
    let bound = engine
        .entering_source_bound_filter(&uncast, &filter)
        .unwrap();
    assert!(!engine.permanent_state_matches(&cheap, &bound));
}

#[test]
fn a_cast_entering_object_without_its_record_is_an_error() {
    let engine = engine();
    let mut card = entering_bird(0);
    card.flags.remove("manaSpentRecorded");
    let filter: Value = serde_json::from_str(FILTER).unwrap();
    assert!(engine.entering_source_bound_filter(&card, &filter).is_err());
}
