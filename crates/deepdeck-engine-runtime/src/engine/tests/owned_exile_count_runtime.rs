//! `CARDS you own in exile and in your graveyard` (CR 108.3, 404.2, 406.1):
//! the count reads the cards one player owns in both zones, never an
//! opponent's, and a face-down exiled card has no type to match (CR 406.3a).
use super::parsed_card_support::{Wanted, parsed_rules, put_permanent, stack_for};
use super::*;

const BOLT: &str = "Owned Bolt deals damage to target creature equal to the total number of instant and sorcery cards you own in exile and in your graveyard.";

fn damage_after(prepare: impl FnOnce(&mut GameEngine)) -> i32 {
    let rules = parsed_rules("Owned Bolt", "Sorcery", "{1}{U}{R}", BOLT);
    let mut engine = test_engine(2);
    put_permanent(&mut engine, 1, "wall", "Creature — Wall", Vec::new());
    engine.state.players[1].battlefield[0].definition.toughness = Some("9".to_string());
    prepare(&mut engine);
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture admission");
    let spell = test_instance("bolt", test_definition("bolt", "Sorcery"), "player-0");
    let mut stack = stack_for(spell, "spellAbility");
    let target_id = rules[0]["targets"][0]["id"]
        .as_str()
        .expect("one declared target")
        .to_string();
    stack.targets.insert(
        target_id,
        TargetRef::Permanent {
            instance_id: "wall".to_string(),
        },
    );
    designate_fixture_targets(&engine, &mut stack);
    engine
        .execute_effects(
            &rules[0]["effects"],
            &stack,
            &mut BTreeMap::new(),
            &mut BTreeMap::new(),
            &mut Wanted::default(),
        )
        .expect("the lowered program executes");
    engine.state.players[1].battlefield[0].damage_marked
}

fn card(id: &str, type_line: &str, owner: &str) -> CardInstance {
    test_instance(id, test_definition(id, type_line), owner)
}

#[test]
fn the_count_adds_the_cards_owned_in_exile_and_in_the_graveyard() {
    let damage = damage_after(|engine| {
        let player = &mut engine.state.players[0];
        player
            .exile
            .push(card("exiled-instant", "Instant", "player-0"));
        player
            .exile
            .push(card("exiled-bear", "Creature — Bear", "player-0"));
        player
            .graveyard
            .push(card("buried-sorcery", "Sorcery", "player-0"));
        player
            .graveyard
            .push(card("buried-land", "Land", "player-0"));
    });
    assert_eq!(damage, 2);
}

#[test]
fn an_opponents_exiled_and_buried_cards_are_not_counted() {
    let damage = damage_after(|engine| {
        let opponent = &mut engine.state.players[1];
        opponent
            .exile
            .push(card("their-exiled", "Instant", "player-1"));
        opponent
            .graveyard
            .push(card("their-buried", "Sorcery", "player-1"));
    });
    assert_eq!(damage, 0);
}

#[test]
fn a_face_down_exiled_card_has_no_type_to_count() {
    let damage = damage_after(|engine| {
        let mut hidden = card("hidden", "Instant", "player-0");
        hidden.flags.insert("faceDown".to_string(), true);
        engine.state.players[0].exile.push(hidden);
        engine.state.players[0]
            .exile
            .push(card("visible", "Instant", "player-0"));
    });
    assert_eq!(damage, 1);
}
