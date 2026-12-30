//! `Tap N untapped permanents you control` as the cost of a mana ability:
//! the chosen ones are tapped, and the source only for its own `{T}`.
use super::*;
use crate::model::{PlayableCardInput, compile_playable_card};

const HERITAGE_DRUID: &str = "Tap three untapped Elves you control: Add {G}{G}{G}.";
const BIRCHLORE_RANGERS: &str = "Tap two untapped Elves you control: Add one mana of any color.";
const DRUM: &str = "{T}, Tap an untapped creature you control: Add one mana of any color.";

fn card(id: &str, name: &str, type_line: &str, text: &str) -> CardInstance {
    let definition = compile_playable_card(PlayableCardInput {
        id: id.to_string(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: type_line.contains("Creature").then(|| "1".to_string()),
        toughness: type_line.contains("Creature").then(|| "1".to_string()),
        oracle: OracleCardParseRequest {
            card_name: name.into(),
            type_line: type_line.into(),
            mana_cost: (type_line != "Land").then(|| "{G}".to_string()),
            oracle_text: (!text.is_empty()).then(|| text.to_string()),
            layout: None,
            faces: Vec::new(),
        },
    })
    .expect("the card compiles")
    .card;
    let mut card = test_instance(id, definition, "player-0");
    card.summoning_sick = false;
    card
}

fn elf(id: &str) -> CardInstance {
    card(id, "Test Elf", "Creature \u{2014} Elf Warrior", "")
}

fn board(battlefield: Vec<CardInstance>) -> GameEngine {
    let mut engine = test_engine(2);
    engine.state.active_player = 0;
    engine.state.priority_player = Some(0);
    engine.state.step = GameStep::PrecombatMain;
    engine.state.players[0].battlefield = battlefield;
    engine.state.players[0].hand.clear();
    engine.state.players[1].battlefield.clear();
    engine
        .admit_explicit_test_fixture_objects()
        .expect("fixture objects are admitted");
    engine
}

fn activations(engine: &GameEngine, source: &str) -> Vec<LegalAction> {
    engine
        .legal_priority_actions(0)
        .into_iter()
        .filter(|action| {
            action.kind == ActionKind::ActivateAbility
                && action.card_instance_id.as_deref() == Some(source)
        })
        .collect()
}

fn chosen(action: &LegalAction) -> Vec<&str> {
    let mut ids = action
        .targets
        .values()
        .map(|target| match target {
            TargetRef::Permanent { instance_id } => instance_id.as_str(),
            other => panic!("{other:?} is no permanent"),
        })
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids
}

fn tapped(engine: &GameEngine) -> Vec<&str> {
    let mut ids = engine.state.players[0]
        .battlefield
        .iter()
        .filter(|permanent| permanent.tapped)
        .map(|permanent| permanent.instance_id.as_str())
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids
}

fn druid_and_three_elves() -> Vec<CardInstance> {
    vec![
        card(
            "druid",
            "Heritage Druid",
            "Creature \u{2014} Elf Druid",
            HERITAGE_DRUID,
        ),
        elf("elf-1"),
        elf("elf-2"),
        elf("elf-3"),
    ]
}

/// Every activation offered taps exactly the Elves it names; none leaves.
fn assert_each_activation_taps_what_it_names(board_of: &dyn Fn() -> GameEngine, source: &str) {
    let already = tapped(&board_of())
        .into_iter()
        .map(ToOwned::to_owned)
        .collect::<Vec<_>>();
    let offered = activations(&board_of(), source);
    assert!(!offered.is_empty());
    for action in offered {
        let mut engine = board_of();
        let permanents = engine.state.players[0].battlefield.len();
        engine
            .apply_priority_action(&action, &mut EmeritusDecisionProvider)
            .expect("the ability is activated");
        let mut expected = chosen(&action);
        expected.extend(already.iter().map(String::as_str));
        expected.sort_unstable();
        assert_eq!(tapped(&engine), expected);
        assert_eq!(engine.state.players[0].battlefield.len(), permanents);
    }
}

#[test]
fn heritage_druid_taps_the_three_elves_chosen_and_itself_only_when_chosen() {
    let ready = || board(druid_and_three_elves());
    assert_eq!(activations(&ready(), "druid").len(), 4);
    assert_each_activation_taps_what_it_names(&ready, "druid");
    let mut engine = ready();
    let action = activations(&engine, "druid").remove(0);
    engine
        .apply_priority_action(&action, &mut EmeritusDecisionProvider)
        .expect("the ability is activated");
    assert_eq!(engine.state.players[0].mana_pool.len(), 3);
    // One untapped Elf is left: three more cannot be tapped.
    assert!(activations(&engine, "druid").is_empty());
}

/// CR 302.6: only `{T}` in the cost of a creature's own ability needs it to
/// have been under control since the turn began.
#[test]
fn heritage_druid_is_usable_while_it_or_the_elves_are_summoning_sick() {
    let sick = || {
        let mut battlefield = druid_and_three_elves();
        for permanent in &mut battlefield {
            permanent.summoning_sick = true;
        }
        board(battlefield)
    };
    assert_eq!(activations(&sick(), "druid").len(), 4);
    assert_each_activation_taps_what_it_names(&sick, "druid");
}

#[test]
fn a_tapped_heritage_druid_still_taps_three_other_elves_and_no_tapped_one() {
    let druid_tapped = || {
        let mut battlefield = druid_and_three_elves();
        battlefield[0].tapped = true;
        board(battlefield)
    };
    let offered = activations(&druid_tapped(), "druid");
    assert_eq!(offered.len(), 1);
    assert_eq!(chosen(&offered[0]), ["elf-1", "elf-2", "elf-3"]);
    assert_each_activation_taps_what_it_names(&druid_tapped, "druid");
    let mut battlefield = druid_and_three_elves();
    battlefield[0].tapped = true;
    battlefield[1].tapped = true;
    assert!(activations(&board(battlefield), "druid").is_empty());
}

#[test]
fn birchlore_rangers_taps_two_elves() {
    let ready = || {
        board(vec![
            card(
                "rangers",
                "Birchlore Rangers",
                "Creature \u{2014} Elf Druid Ranger",
                BIRCHLORE_RANGERS,
            ),
            elf("elf-1"),
            elf("elf-2"),
        ])
    };
    assert_each_activation_taps_what_it_names(&ready, "rangers");
}

/// With `{T}` too, the source and another creature are both tapped, and the
/// source cannot pay for both.
#[test]
fn a_tap_symbol_and_a_chosen_creature_tap_two_permanents() {
    for type_line in ["Artifact", "Creature \u{2014} Dryad", "Land"] {
        let source = || card("source", "Test Source", type_line, DRUM);
        assert!(activations(&board(vec![source()]), "source").is_empty());
        let mut engine = board(vec![source(), elf("elf-1")]);
        let offered = activations(&engine, "source");
        assert_eq!(offered.len(), 5, "{type_line}");
        assert!(offered.iter().all(|action| chosen(action) == ["elf-1"]));
        engine
            .apply_priority_action(&offered[0], &mut EmeritusDecisionProvider)
            .expect("the ability is activated");
        assert_eq!(tapped(&engine), ["elf-1", "source"], "{type_line}");
        assert_eq!(engine.state.players[0].mana_pool.len(), 1);
    }
}

/// The label and the prompt name what the cost does.
#[test]
fn a_cost_paid_with_chosen_objects_names_its_action() {
    let label = |type_line: &str, text: &str| {
        let engine = board(vec![
            card("source", "Test Source", type_line, text),
            elf("elf-1"),
            elf("elf-2"),
            elf("elf-3"),
        ]);
        let actions = activations(&engine, "source");
        let action = actions.first().expect("the ability is offered").clone();
        let request = EngineDecisionRequest {
            decided_by_player_id: None,
            id: "priority".to_string(),
            kind: DecisionKind::Priority,
            player_id: "player-0".to_string(),
            source_card: None,
            source_card_instance_id: None,
            choice: None,
            options: actions,
        };
        let prompts = GameEngine::offered_target_prompts(&engine.state, &request);
        let prompt = prompts
            .get(&action.id)
            .and_then(|prompts| prompts.values().next())
            .cloned()
            .unwrap_or_default();
        (action.label, prompt)
    };
    let creature = "Creature \u{2014} Elf Druid";
    for (type_line, text, expected, prompt) in [
        (
            creature,
            HERITAGE_DRUID,
            "Activate Test Source (tap 3 Elves): Add {G}{G}{G}",
            "To pay the cost: tap 3 Elves you control",
        ),
        (
            "Artifact",
            "Sacrifice a creature: Add {C}{C}.",
            "Activate Test Source (sacrifice a creature): Add {C}{C}",
            "To pay the cost: sacrifice a creature you control",
        ),
        (
            "Artifact",
            "Return a creature you control to its owner's hand: Add {G}.",
            "Activate Test Source (return a creature to hand): Add {G}",
            "To pay the cost: return a creature you control to hand",
        ),
        (
            "Artifact \u{2014} Vehicle",
            "Crew 2",
            "Activate Test Source",
            "To pay the cost: tap creatures you control with total power 2 or more",
        ),
    ] {
        assert_eq!(
            label(type_line, text),
            (expected.to_string(), prompt.to_string())
        );
    }
}
