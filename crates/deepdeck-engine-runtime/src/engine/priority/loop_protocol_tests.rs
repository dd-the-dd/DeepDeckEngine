//! Loop-shortcut protocol (CR 732.2): an Aluren + Whitemane Lion loop that
//! mills the opponent once per iteration. The shortcut is offered after two
//! identical iterations, reaches the same state as manual play, and stops
//! at a defender's breakpoint or at any decision the loop body did not make.

use super::super::*;
use crate::model::{PlayableCardInput, compile_playable_card};
use crate::oracle::OracleCardParseRequest;

const LION: &str = "player-0:Whitemane Lion:1";

fn compiled(
    name: &str,
    type_line: &str,
    mana: &str,
    text: &str,
    pt: Option<&str>,
) -> CardDefinition {
    compile_playable_card(PlayableCardInput {
        id: name.to_string(),
        face_id: None,
        is_token: false,
        is_game_piece: false,
        is_sideboard: false,
        power: pt.map(|value| value.split('/').next().unwrap().to_string()),
        toughness: pt.map(|value| value.split('/').nth(1).unwrap().to_string()),
        oracle: OracleCardParseRequest {
            card_name: name.into(),
            type_line: type_line.into(),
            mana_cost: (!mana.is_empty()).then(|| mana.into()),
            oracle_text: Some(text.into()),
            layout: None,
            faces: Vec::new(),
        },
    })
    .unwrap_or_else(|error| panic!("{name}: {error}"))
    .card
}

/// What the defender has besides its library.
#[derive(Clone, Copy)]
enum Defender {
    /// Nothing: it is never asked during the loop.
    Idle,
    /// A Treasure per opposing creature entering, and a 4-mana instant it
    /// cannot cast yet. With `mountain` it can already cast Shock, so it is
    /// asked (and passes) in every iteration.
    TreasureHoarder { mountain: bool },
}

fn loop_board(defender: Defender) -> GameEngine {
    let filler = compiled("Wastes", "Basic Land", "", "({T}: Add {C}.)", None);
    let mut engine = GameEngine::new(
        GameSetup {
            players: (0..2)
                .map(|n| PlayerDeck {
                    id: format!("player-{n}"),
                    name: format!("Player {n}"),
                    starting_life: 20,
                    cards: vec![filler.clone(); 20],
                })
                .collect(),
            opening_hand_size: 0,
            starting_player: 0,
        },
        7,
    )
    .unwrap();
    engine.state.step = GameStep::PrecombatMain;
    engine.state.active_player = 0;
    let aluren = compiled(
        "Aluren",
        "Enchantment",
        "{2}{G}{G}",
        "Any player may cast creature spells with mana value 3 or less without paying their mana costs and as though they had flash.",
        None,
    );
    let mill = compiled(
        "Mill Engine",
        "Enchantment",
        "{2}{U}",
        "Whenever a creature you control enters, each opponent mills a card.",
        None,
    );
    let lion = compiled(
        "Whitemane Lion",
        "Creature — Cat",
        "{1}{W}",
        "Flash\nWhen this creature enters, return a creature you control to its owner's hand.",
        Some("2/2"),
    );
    engine.state.players[0].battlefield = vec![
        card_instance("player-0", &aluren, 2),
        card_instance("player-0", &mill, 3),
    ];
    engine.state.players[0].hand = vec![card_instance("player-0", &lion, 1)];
    if let Defender::TreasureHoarder { mountain } = defender {
        let tithe = compiled(
            "Treasure Tithe",
            "Enchantment",
            "{1}{R}",
            "Whenever a creature an opponent controls enters, you create a Treasure token.",
            None,
        );
        let big_bolt = compiled(
            "Big Bolt",
            "Instant",
            "{3}{R}",
            "Big Bolt deals 4 damage to any target.",
            None,
        );
        engine.state.players[1].battlefield = vec![card_instance("player-1", &tithe, 4)];
        engine.state.players[1].hand = vec![card_instance("player-1", &big_bolt, 5)];
        if mountain {
            let mountain = compiled(
                "Mountain",
                "Basic Land — Mountain",
                "",
                "({T}: Add {R}.)",
                None,
            );
            let shock = compiled(
                "Shock",
                "Instant",
                "{R}",
                "Shock deals 2 damage to any target.",
                None,
            );
            engine.state.players[1]
                .battlefield
                .push(card_instance("player-1", &mountain, 6));
            engine.state.players[1]
                .hand
                .push(card_instance("player-1", &shock, 7));
        }
    }
    engine.admit_explicit_test_fixture_objects().unwrap();
    engine
}

/// Player 0 casts the Lion `casts` times when asked with an empty stack (proposing a shortcut
/// of `shortcut` iterations at the first offer); player 1 always passes.
#[derive(Default)]
struct LoopScript {
    casts: usize,
    casts_made: usize,
    shortcut: Option<i32>,
    accept: Option<i32>,
    breakpoints: Vec<&'static str>,
    offers: usize,
    proposed: bool,
    /// The defender's priority options and Treasure count, per decision.
    defender_priority_options: Vec<(Vec<String>, usize)>,
}

impl DecisionProvider for LoopScript {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let find = |wanted: &dyn Fn(&LegalAction) -> bool| request.options.iter().position(wanted);
        if let Some(DecisionChoice::OptionSelection { decision_id, .. }) = &request.choice
            && decision_id == "loopShortcutBreakpoints"
        {
            let wanted = json!(self.breakpoints);
            return Ok(
                find(&|option| option.decisions["loopShortcutBreakpoints"] == wanted)
                    .expect("every breakpoint subset is an option"),
            );
        }
        let pass = find(&|option| option.kind == ActionKind::PassPriority);
        if request.kind != DecisionKind::Priority {
            return Ok(0);
        }
        if request.player_id == "player-1" {
            let treasures = state.players[1]
                .battlefield
                .iter()
                .filter(|card| card.definition.name == "Treasure")
                .count();
            self.defender_priority_options.push((
                request
                    .options
                    .iter()
                    .map(|option| option.label.clone())
                    .collect(),
                treasures,
            ));
            return Ok(pass.unwrap());
        }
        if let Some(index) = find(&|option| option.kind == ActionKind::ProposeLoopShortcut) {
            self.offers += 1;
            if self.shortcut.is_some() && !self.proposed {
                self.proposed = true;
                return Ok(index);
            }
        }
        if self.casts_made < self.casts
            && state.stack.is_empty()
            && let Some(index) = find(&|option| {
                option.kind == ActionKind::CastSpell
                    && option.card_instance_id.as_deref() == Some(LION)
            })
        {
            self.casts_made += 1;
            return Ok(index);
        }
        Ok(pass.unwrap())
    }

    fn choose_number(
        &mut self,
        _state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        let Some(DecisionChoice::NumberSelection {
            decision_id,
            minimum,
            maximum,
            ..
        }) = &request.choice
        else {
            return Err(EngineError::new("not a number decision"));
        };
        Ok(match decision_id.as_str() {
            "loopShortcutIterations" => self.shortcut.unwrap_or(*minimum),
            "loopShortcutAcceptedIterations" => self.accept.unwrap_or(*maximum).min(*maximum),
            // The legacy single-action repetition prompt: allow them all.
            _ => *maximum,
        })
    }
}

fn spells_cast(engine: &GameEngine) -> usize {
    engine
        .state
        .events
        .iter()
        .filter(|event| event.kind == "spellCast")
        .count()
}

fn shortcut_summary(engine: &GameEngine) -> Value {
    engine
        .state
        .events
        .iter()
        .find(|event| event.kind == "loopShortcutCompleted")
        .map(|event| event.detail.clone())
        .expect("the shortcut leaves one summary event")
}

/// The game state without its event history, which also holds the
/// shortcut's own negotiation and summary events.
fn state_digest(engine: &GameEngine) -> String {
    let mut state = serde_json::to_value(&engine.state).unwrap();
    state.as_object_mut().unwrap().remove("events");
    state.to_string()
}

#[test]
fn accepted_shortcut_reaches_the_state_of_the_same_manual_iterations() {
    let mut manual = loop_board(Defender::Idle);
    let mut manual_script = LoopScript {
        casts: 8,
        ..LoopScript::default()
    };
    manual.run_priority_window(&mut manual_script).unwrap();
    assert_eq!(spells_cast(&manual), 8);
    assert_eq!(manual.state.players[1].graveyard.len(), 8);
    // Offered from the third checkpoint on, after two identical iterations.
    assert_eq!(manual_script.offers, 7);

    let mut shortcut = loop_board(Defender::Idle);
    let mut script = LoopScript {
        casts: 2,
        shortcut: Some(6),
        ..LoopScript::default()
    };
    shortcut.run_priority_window(&mut script).unwrap();
    assert!(script.proposed);
    let summary = shortcut_summary(&shortcut);
    assert_eq!(summary["stopReason"], "completed", "{summary}");
    assert_eq!(summary["performedIterations"], 6);
    assert_eq!(
        summary["negotiation"]["responses"][0]["breakpoints"],
        json!([])
    );
    assert_eq!(spells_cast(&shortcut), 8);
    assert_eq!(state_digest(&shortcut), state_digest(&manual));
}

#[test]
fn defender_graveyard_breakpoint_stops_after_the_first_mill() {
    let mut engine = loop_board(Defender::Idle);
    let mut script = LoopScript {
        casts: 2,
        shortcut: Some(6),
        breakpoints: vec!["cardToGraveyard"],
        ..LoopScript::default()
    };
    engine.run_priority_window(&mut script).unwrap();
    let summary = shortcut_summary(&engine);
    assert_eq!(summary["stopReason"], "breakpoint", "{summary}");
    assert_eq!(summary["breakpoint"]["kind"], "cardToGraveyard");
    assert_eq!(summary["performedIterations"], 1);
    assert_eq!(spells_cast(&engine), 3);
}

#[test]
fn new_legal_action_breakpoint_gives_the_defender_priority_once_it_can_cast() {
    let mut engine = loop_board(Defender::TreasureHoarder { mountain: true });
    let mut script = LoopScript {
        casts: 2,
        shortcut: Some(10),
        breakpoints: vec!["newLegalAction"],
        ..LoopScript::default()
    };
    engine.run_priority_window(&mut script).unwrap();
    let summary = shortcut_summary(&engine);
    assert_eq!(summary["stopReason"], "breakpoint", "{summary}");
    assert_eq!(summary["breakpoint"]["playerId"], "player-1");
    assert_eq!(summary["breakpoint"]["kind"], "newLegalAction");
    assert_eq!(summary["performedIterations"], 0, "{summary}");
    // The defender gets priority at the first decision where its third
    // Treasure (two from the manual iterations, one from the replay) makes
    // the instant castable, and never saw it before.
    let first_castable = script
        .defender_priority_options
        .iter()
        .position(|(labels, _)| labels.iter().any(|label| label.contains("Big Bolt")))
        .expect("the defender is offered the instant");
    assert_eq!(script.defender_priority_options[first_castable].1, 3);
    assert!(
        script.defender_priority_options[..first_castable]
            .iter()
            .all(|(_, treasures)| *treasures < 3)
    );
}

#[test]
fn a_decision_the_body_did_not_make_stops_the_shortcut() {
    // No breakpoint: the defender is never asked during the body, so the
    // priority decision its fourth Treasure creates is a divergence.
    let mut engine = loop_board(Defender::TreasureHoarder { mountain: false });
    let mut script = LoopScript {
        casts: 2,
        shortcut: Some(10),
        ..LoopScript::default()
    };
    engine.run_priority_window(&mut script).unwrap();
    let summary = shortcut_summary(&engine);
    assert_eq!(summary["stopReason"], "divergence", "{summary}");
    assert!(summary["performedIterations"].as_u64().unwrap() < 10);
    let (labels, treasures) = script
        .defender_priority_options
        .first()
        .expect("the defender is asked once it can act");
    assert!(labels.iter().any(|label| label.contains("Big Bolt")));
    assert_eq!(*treasures, 4);
}

#[test]
fn defender_may_shorten_the_shortcut_to_nothing() {
    let mut engine = loop_board(Defender::Idle);
    let mut script = LoopScript {
        casts: 2,
        shortcut: Some(6),
        accept: Some(0),
        ..LoopScript::default()
    };
    engine.run_priority_window(&mut script).unwrap();
    let summary = shortcut_summary(&engine);
    assert_eq!(summary["stopReason"], "shortened", "{summary}");
    assert_eq!(spells_cast(&engine), 2);
}
