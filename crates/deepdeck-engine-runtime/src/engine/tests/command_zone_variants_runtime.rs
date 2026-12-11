//! Runtime proof of the command-zone variants (CR 901 Planechase, CR 904
//! Archenemy) on rules compiled from Oracle text by the production
//! compiler: planar and scheme cards stay out of the library, chaos fires
//! each face-up plane's chaos ability once, planeswalking publishes the
//! `away from` abilities before the `to` abilities, a non-ongoing scheme
//! leaves once its abilities left the stack, and an ongoing scheme stays
//! until it is abandoned.
use super::*;
use crate::engine::command_zone::PlanarDieFace;
use crate::engine::object_identity::existing_object_identity_of;
use deepdeck_engine_state::VariantDeck;

fn compile(name: &str, type_line: &str, layout: &str, oracle_text: &str) -> CardDefinition {
    let parsed = parse_oracle_card(OracleCardParseRequest {
        card_name: name.to_string(),
        type_line: type_line.to_string(),
        mana_cost: None,
        oracle_text: Some(oracle_text.to_string()),
        layout: Some(layout.to_string()),
        faces: Vec::new(),
    });
    assert_eq!(parsed.status, "canonical", "{:#?}", parsed.abilities);
    let rules = parsed
        .abilities
        .iter()
        .map(|ability| ability.rule.clone().expect("canonical rule"))
        .collect::<Vec<_>>();
    for rule in &rules {
        assert!(rule_is_executable(rule), "{rule:#}");
        assert_eq!(rule["triggerZone"], "command", "{rule:#}");
    }
    CardDefinition {
        id: name.to_string(),
        name: name.to_string(),
        type_line: type_line.to_string(),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        mana_cost: String::new(),
        power: None,
        toughness: None,
        rules,
    }
}

fn filler() -> CardDefinition {
    CardDefinition {
        id: "filler".to_string(),
        name: "filler".to_string(),
        type_line: "Instant".to_string(),
        is_commander: false,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        mana_cost: "{1}".to_string(),
        power: None,
        toughness: None,
        rules: Vec::new(),
    }
}

fn engine_with(variant_cards: Vec<CardDefinition>) -> GameEngine {
    GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|index| PlayerDeck {
                    id: format!("player-{index}"),
                    name: format!("Player {index}"),
                    starting_life: 20,
                    cards: std::iter::repeat_n(filler(), 12)
                        .chain(if index == 0 {
                            variant_cards.clone()
                        } else {
                            Vec::new()
                        })
                        .collect(),
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        7,
    )
    .unwrap()
}

fn chaos_plane() -> CardDefinition {
    compile(
        "Probe Chaos Plane",
        "Plane \u{2014} Probe",
        "planar",
        "Whenever chaos ensues, create a Food token.",
    )
}

fn stack_sources(engine: &GameEngine) -> Vec<String> {
    engine
        .state
        .stack
        .iter()
        .map(|object| object.card.definition.name.clone())
        .collect()
}

#[test]
fn planar_and_scheme_cards_stay_out_of_the_library_and_a_plane_starts_face_up() {
    let scheme = compile(
        "Probe Scheme",
        "Scheme",
        "scheme",
        "When you set this scheme in motion, draw a card.",
    );
    let engine = engine_with(vec![chaos_plane(), scheme]);
    let player = &engine.state.players[0];
    assert_eq!(player.library.len(), 12);
    assert!(player.command_zone.is_empty());
    let variants = &engine.state.command_zone_variants;
    assert_eq!(variants.face_up_planar_cards.len(), 1);
    assert_eq!(
        variants.face_up_planar_cards[0].definition.name,
        "Probe Chaos Plane"
    );
    assert_eq!(variants.scheme_decks[0].cards.len(), 1);
}

#[test]
fn chaos_fires_each_face_up_plane_chaos_ability_once() {
    let mut engine = engine_with(vec![chaos_plane()]);
    assert!(engine.state.stack.is_empty());
    engine.apply_planar_die_face("player-0", PlanarDieFace::Chaos);
    assert_eq!(
        stack_sources(&engine),
        vec!["Probe Chaos Plane".to_string()]
    );
    // A blank face triggers no chaos ability.
    engine.state.stack.clear();
    engine.apply_planar_die_face("player-0", PlanarDieFace::Blank);
    assert!(engine.state.stack.is_empty());
}

#[test]
fn planeswalking_publishes_away_from_before_to() {
    let away = compile(
        "Probe Away Plane",
        "Plane \u{2014} Probe",
        "planar",
        "When you planeswalk away from here, draw a card.",
    );
    let to = compile(
        "Probe To Plane",
        "Plane \u{2014} Probe",
        "planar",
        "When you planeswalk to this plane, draw a card.",
    );
    let mut engine = engine_with(Vec::new());
    let mut away = card_instance("player-0", &away, 100);
    engine
        .assign_new_object_incarnation(&mut away)
        .expect("the face-up plane is an object");
    let face_up_identity = existing_object_identity_of(&away).unwrap();
    let to = card_instance("player-0", &to, 101);
    engine.state.command_zone_variants.face_up_planar_cards = vec![away];
    engine.state.command_zone_variants.planar_decks = vec![VariantDeck {
        owner_id: "player-0".to_string(),
        cards: vec![to],
    }];
    engine.planeswalk("player-0");
    assert_eq!(
        stack_sources(&engine),
        vec!["Probe Away Plane".to_string(), "Probe To Plane".to_string()]
    );
    let kinds = engine
        .state
        .events
        .iter()
        .map(|event| event.kind.as_str())
        .filter(|kind| kind.starts_with("planeswalked"))
        .collect::<Vec<_>>();
    assert_eq!(kinds, vec!["planeswalkedAwayFrom", "planeswalkedTo"]);
    let variants = &engine.state.command_zone_variants;
    assert_eq!(
        variants.face_up_planar_cards[0].definition.name,
        "Probe To Plane"
    );
    assert_eq!(
        variants.planar_decks[0].cards[0].definition.name,
        "Probe Away Plane"
    );
    // CR 400.7: the plane put on the bottom is a new object.
    let bottom_identity = existing_object_identity_of(&variants.planar_decks[0].cards[0]).unwrap();
    assert!(bottom_identity.is_some());
    assert_ne!(bottom_identity, face_up_identity);
}

#[test]
fn a_planeswalker_roll_puts_the_planeswalking_ability_on_the_stack() {
    let away = compile(
        "Probe Away Plane",
        "Plane \u{2014} Probe",
        "planar",
        "When you planeswalk away from here, draw a card.",
    );
    let to = compile(
        "Probe To Plane",
        "Plane \u{2014} Probe",
        "planar",
        "When you planeswalk to this plane, draw a card.",
    );
    let mut engine = engine_with(Vec::new());
    engine.state.command_zone_variants.face_up_planar_cards =
        vec![card_instance("player-0", &away, 100)];
    engine.state.command_zone_variants.planar_decks = vec![VariantDeck {
        owner_id: "player-0".to_string(),
        cards: vec![card_instance("player-0", &to, 101)],
    }];
    // Only the planar controller's roll triggers it (CR 311.7: `you`).
    engine.apply_planar_die_face("player-1", PlanarDieFace::Planeswalk);
    assert!(engine.state.stack.is_empty());
    engine.apply_planar_die_face("player-0", PlanarDieFace::Planeswalk);
    // CR 901.9c, 603.3: the ability waits on the stack under the roller's
    // control; the old plane stays face up while players may respond.
    assert_eq!(stack_sources(&engine), vec!["Probe Away Plane".to_string()]);
    assert_eq!(engine.state.stack[0].controller, "player-0");
    assert_eq!(
        engine.state.command_zone_variants.face_up_planar_cards[0]
            .definition
            .name,
        "Probe Away Plane"
    );
    assert!(
        !engine
            .state
            .events
            .iter()
            .any(|event| event.kind.starts_with("planeswalked"))
    );
    // It planeswalks only when it resolves.
    engine
        .resolve_top_stack(&mut EmeritusDecisionProvider)
        .expect("the planeswalking ability resolves");
    assert_eq!(
        engine.state.command_zone_variants.face_up_planar_cards[0]
            .definition
            .name,
        "Probe To Plane"
    );
    assert_eq!(
        stack_sources(&engine),
        vec!["Probe Away Plane".to_string(), "Probe To Plane".to_string()]
    );
}

#[test]
fn a_non_ongoing_scheme_leaves_and_an_ongoing_scheme_stays_until_abandoned() {
    let scheme = compile(
        "Probe Scheme",
        "Scheme",
        "scheme",
        "When you set this scheme in motion, draw a card.",
    );
    let ongoing = compile(
        "Probe Ongoing Scheme",
        "Ongoing Scheme",
        "scheme",
        "At the beginning of your upkeep, draw a card, then abandon this scheme.",
    );
    let mut engine = engine_with(Vec::new());
    engine.state.command_zone_variants.scheme_decks = vec![VariantDeck {
        owner_id: "player-0".to_string(),
        cards: vec![
            card_instance("player-0", &scheme, 100),
            card_instance("player-0", &ongoing, 101),
        ],
    }];
    engine.set_archenemy_scheme_in_motion();
    assert_eq!(stack_sources(&engine), vec!["Probe Scheme".to_string()]);
    // The scheme waits while its ability is on the stack (CR 314.6).
    engine.check_command_zone_state_based_actions();
    assert_eq!(engine.state.command_zone_variants.face_up_schemes.len(), 1);
    engine.state.stack.clear();
    engine.check_command_zone_state_based_actions();
    assert!(
        engine
            .state
            .command_zone_variants
            .face_up_schemes
            .is_empty()
    );
    engine.set_archenemy_scheme_in_motion();
    engine.check_command_zone_state_based_actions();
    let face_up = engine.state.command_zone_variants.face_up_schemes.clone();
    assert_eq!(face_up.len(), 1);
    assert_eq!(face_up[0].definition.name, "Probe Ongoing Scheme");
    let abandon = StackObject {
        id: "abandon".to_string(),
        controller: "player-0".to_string(),
        card: face_up[0].clone(),
        cant_be_countered: false,
        exile_on_leave_stack: false,
        ability_kind: Some("triggeredAbility".to_string()),
        ability_rule: None,
        decisions: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    engine
        .execute_command_zone_effect(
            &json!({"kind": "abandonScheme", "scheme": {"kind": "self"}}),
            &abandon,
        )
        .unwrap();
    assert!(
        engine
            .state
            .command_zone_variants
            .face_up_schemes
            .is_empty()
    );
    let deck = &engine.state.command_zone_variants.scheme_decks[0].cards;
    assert_eq!(deck.last().unwrap().definition.name, "Probe Ongoing Scheme");
    // CR 400.7: the abandoned scheme on the bottom is a new object.
    let bottom_identity = existing_object_identity_of(deck.last().unwrap()).unwrap();
    assert!(bottom_identity.is_some());
    assert_ne!(
        bottom_identity,
        existing_object_identity_of(&face_up[0]).unwrap()
    );
}
