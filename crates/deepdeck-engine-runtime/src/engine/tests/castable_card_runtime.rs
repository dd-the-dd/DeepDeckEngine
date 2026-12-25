//! What a card must have to be played at all: a card type (CR 205.2a) and,
//! to be cast from hand the ordinary way, a mana cost (CR 118.6, 202.1b).
use super::*;

fn cast_labels(cards: &[(&str, &str, &str)]) -> BTreeSet<String> {
    let mut engine = test_engine(2);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.players[0].hand = cards
        .iter()
        .map(|(id, type_line, mana_cost)| {
            let mut definition = test_definition(id, type_line);
            definition.mana_cost = (*mana_cost).to_string();
            test_instance(id, definition, "player-0")
        })
        .collect();
    engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| action.kind == ActionKind::CastSpell)
        .filter_map(|action| action.card_instance_id)
        .collect()
}

#[test]
fn a_card_without_a_mana_cost_is_not_cast_for_free() {
    assert_eq!(
        cast_labels(&[
            ("no-cost-artifact", "Artifact", ""),
            ("no-cost-creature", "Creature", ""),
            ("zero-artifact", "Artifact", "{0}"),
        ]),
        BTreeSet::from(["zero-artifact".to_string()])
    );
}

#[test]
fn a_land_is_never_cast() {
    assert_eq!(
        cast_labels(&[("island", "Basic Land — Island", "")]),
        BTreeSet::new()
    );
}

#[test]
fn a_game_does_not_start_with_cards_that_have_no_card_type() {
    let cards = |type_line: &str| {
        (0..7)
            .map(|index| test_definition(&format!("card-{index}"), type_line))
            .collect::<Vec<_>>()
    };
    let setup = |type_line: &str| -> GameSetup {
        serde_json::from_value(json!({
            "openingHandSize": 7,
            "players": [
                {"id": "a", "name": "Ana", "startingLife": 20, "cards": cards(type_line)},
                {"id": "b", "name": "Bo", "startingLife": 20, "cards": cards("Instant")},
            ],
        }))
        .unwrap()
    };
    assert!(GameEngine::new(setup("Sorcery"), 1).is_ok());
    let error = GameEngine::new(setup(""), 1).err().unwrap().to_string();
    assert!(error.contains("Ana") && error.contains("card-0"), "{error}");
}
