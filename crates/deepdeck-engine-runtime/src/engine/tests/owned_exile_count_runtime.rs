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
    let target_id = rules[0]["declaration"]["decisions"][0]["id"]
        .as_str()
        .expect("one declared target")
        .to_string();
    stack.targets.insert(
        target_id,
        TargetRef::Permanent {
            instance_id: "wall".to_string(),
        },
    );
    execute_effects_at_resolution_start(
        &mut engine,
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

/// `Return all artifacts target player owns to their hand` (CR 108.3):
/// ownership decides, whoever controls the artifact.
#[test]
fn a_return_of_all_artifacts_a_player_owns_ignores_who_controls_them() {
    let recall = compile_playable_card(PlayableCardInput {
        id: "recall".to_string(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: None,
        toughness: None,
        oracle: OracleCardParseRequest {
            card_name: "Hurkyl's Recall".to_string(),
            type_line: "Instant".to_string(),
            mana_cost: Some("{1}{U}".to_string()),
            oracle_text: Some("Return all artifacts target player owns to their hand.".to_string()),
            layout: None,
            faces: Vec::new(),
        },
    })
    .expect("the card compiles");
    assert_eq!(recall.engine_status, "executable");

    let mut engine = test_engine(2);
    // Under the first player's control: their own artifact and a stolen one.
    let mut stolen = card("stolen", "Artifact", "player-1");
    stolen.controller = "player-0".to_string();
    engine.state.players[0].battlefield = vec![card("mine", "Artifact", "player-0"), stolen];
    // Under the second player's: a lent artifact, their own and a creature.
    let mut lent = card("lent", "Artifact", "player-0");
    lent.controller = "player-1".to_string();
    let mut bear = card("bear", "Creature — Bear", "player-1");
    bear.definition.power = Some("2".to_string());
    bear.definition.toughness = Some("2".to_string());
    engine.state.players[1].battlefield = vec![lent, card("theirs", "Artifact", "player-1"), bear];
    engine.state.players[0].hand = vec![test_instance("recall", recall.card, "player-0")];
    engine.state.players[1].hand.clear();
    engine.state.players[0].mana_pool = (0..2)
        .map(|_| FloatingMana {
            symbol: "U".to_string(),
            spend_restriction: None,
        })
        .collect();
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.step = GameStep::PrecombatMain;
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture admission");

    let cast = engine
        .legal_priority_actions(0)
        .into_iter()
        .find(|action| {
            action.kind == ActionKind::CastSpell
                && action.targets.values().any(|target| {
                    matches!(target, TargetRef::Player { player_id } if player_id == "player-1")
                })
        })
        .expect("the spell targets the second player");
    engine
        .apply_priority_action(&cast, &mut RandomAi::seeded(1))
        .expect("the spell is cast");
    engine
        .resolve_top_stack(&mut RandomAi::seeded(1))
        .expect("the spell resolves");

    let ids = |cards: &[CardInstance]| {
        cards
            .iter()
            .map(|card| card.definition.id.clone())
            .collect::<BTreeSet<_>>()
    };
    let set = |names: &[&str]| {
        names
            .iter()
            .map(|name| name.to_string())
            .collect::<BTreeSet<_>>()
    };
    let [first, second] = [0, 1].map(|player: usize| &engine.state.players[player]);
    assert_eq!(ids(&first.battlefield), set(&["mine"]));
    assert_eq!(ids(&second.battlefield), set(&["lent", "bear"]));
    assert!(first.hand.is_empty());
    assert_eq!(ids(&second.hand), set(&["stolen", "theirs"]));
}
