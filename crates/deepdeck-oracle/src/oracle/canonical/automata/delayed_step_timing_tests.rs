use crate::oracle::canonical::OracleTokenCursor;
use crate::oracle::syntax::recognize_entities;

use super::super::DelayedTurnStep;
use super::{
    DelayedStepTimingNode, DelayedStepTurnNode, delayed_step_timing_starts,
    recognize_delayed_step_timing,
};

#[test]
fn step_and_turn_owner_are_independent_axes() {
    for (text, step, turn) in [
        (
            "at the beginning of the next end step",
            DelayedTurnStep::EndStep,
            DelayedStepTurnNode::AnyTurn,
        ),
        (
            "at the beginning of the next upkeep",
            DelayedTurnStep::Upkeep,
            DelayedStepTurnNode::AnyTurn,
        ),
        (
            "at the beginning of your next upkeep",
            DelayedTurnStep::Upkeep,
            DelayedStepTurnNode::ControllerTurn,
        ),
        (
            "at the beginning of your next end step",
            DelayedTurnStep::EndStep,
            DelayedStepTurnNode::ControllerTurn,
        ),
    ] {
        let tokens = recognize_entities(text);
        let mut cursor = OracleTokenCursor::new("delayed-timing-test", &tokens);
        assert!(delayed_step_timing_starts(&cursor), "{text}");
        assert_eq!(
            recognize_delayed_step_timing(&mut cursor).expect(text),
            DelayedStepTimingNode { step, turn }
        );
        cursor.finish().expect("the timing is consumed");
    }
}

#[test]
fn steps_phases_and_turn_scopes_compose() {
    for (text, step, turn) in [
        (
            "at the beginning of the next combat",
            DelayedTurnStep::BeginCombat,
            DelayedStepTurnNode::AnyTurn,
        ),
        (
            "at the beginning of the next combat phase this turn",
            DelayedTurnStep::BeginCombat,
            DelayedStepTurnNode::ThisTurn,
        ),
        (
            "at the beginning of your next main phase",
            DelayedTurnStep::MainPhase,
            DelayedStepTurnNode::ControllerTurn,
        ),
        (
            "at the beginning of your next first main phase",
            DelayedTurnStep::PrecombatMain,
            DelayedStepTurnNode::ControllerTurn,
        ),
        (
            "at the beginning of your next main phase this turn",
            DelayedTurnStep::MainPhase,
            DelayedStepTurnNode::ControllerThisTurn,
        ),
        (
            "at the beginning of the next postcombat main phase",
            DelayedTurnStep::PostcombatMain,
            DelayedStepTurnNode::AnyTurn,
        ),
        (
            "at the beginning of your next draw step",
            DelayedTurnStep::Draw,
            DelayedStepTurnNode::ControllerTurn,
        ),
        (
            "at the beginning of the end step on your next turn",
            DelayedTurnStep::EndStep,
            DelayedStepTurnNode::ControllerNextTurn,
        ),
        (
            "at the beginning of the upkeep of your next turn",
            DelayedTurnStep::Upkeep,
            DelayedStepTurnNode::ControllerNextTurn,
        ),
    ] {
        let tokens = recognize_entities(text);
        let mut cursor = OracleTokenCursor::new("delayed-timing-test", &tokens);
        assert!(delayed_step_timing_starts(&cursor), "{text}");
        assert_eq!(
            recognize_delayed_step_timing(&mut cursor).expect(text),
            DelayedStepTimingNode { step, turn },
            "{text}"
        );
        cursor.finish().expect("the timing is consumed");
    }
}

#[test]
fn other_steps_and_turn_references_fail_explicitly() {
    for (text, state) in [
        (
            "at the beginning of the next cleanup step",
            "delayed-step.timing.step",
        ),
        (
            "at the beginning of each end step",
            "delayed-step.timing.turn",
        ),
        (
            "at the beginning of the end step",
            "delayed-step.timing.following-turn",
        ),
        (
            "at the beginning of the end step of that player's next turn",
            "delayed-step.timing.following-turn",
        ),
        (
            "at the beginning of the next turn's end step this turn",
            "delayed-step.timing.this-turn",
        ),
    ] {
        let tokens = recognize_entities(text);
        let mut cursor = OracleTokenCursor::new("delayed-timing-test", &tokens);
        let failure = recognize_delayed_step_timing(&mut cursor).expect_err(text);
        assert_eq!(failure.state, state, "{text}");
    }
    // `at end of combat` is the end of combat step (CR 511).
    let tokens = recognize_entities("at end of combat");
    let mut cursor = OracleTokenCursor::new("delayed-timing-test", &tokens);
    assert!(delayed_step_timing_starts(&cursor));
    let timing = recognize_delayed_step_timing(&mut cursor).expect("end of combat");
    assert_eq!(timing.step, DelayedTurnStep::EndOfCombat);
    assert_eq!(timing.turn, DelayedStepTurnNode::AnyTurn);
}

#[test]
fn first_steps_of_the_game_are_game_ordinal_timings() {
    for (text, step, turn) in [
        (
            "at the beginning of the first upkeep",
            DelayedTurnStep::Upkeep,
            DelayedStepTurnNode::FirstTurnOfGame,
        ),
        (
            "at the beginning of your first upkeep",
            DelayedTurnStep::Upkeep,
            DelayedStepTurnNode::ControllerFirstTurnOfGame,
        ),
        (
            "at the beginning of your first main phase of the game",
            DelayedTurnStep::PrecombatMain,
            DelayedStepTurnNode::ControllerFirstTurnOfGame,
        ),
        // A previously unused combination: the game-ordinal turn composed
        // with another step of the shared step vocabulary.
        (
            "at the beginning of the first end step of the game",
            DelayedTurnStep::EndStep,
            DelayedStepTurnNode::FirstTurnOfGame,
        ),
    ] {
        let tokens = recognize_entities(text);
        let mut cursor = OracleTokenCursor::new("delayed-timing-test", &tokens);
        assert!(delayed_step_timing_starts(&cursor), "{text}");
        assert_eq!(
            recognize_delayed_step_timing(&mut cursor).expect(text),
            DelayedStepTimingNode { step, turn },
            "{text}"
        );
        cursor.finish().expect("the timing is consumed");
    }
}

#[test]
fn a_main_phase_ordinal_of_a_turn_is_not_a_game_ordinal() {
    // `your first main phase` names the precombat main phase of each of
    // the controller's turns (CR 505.1a): no `next` anchors it, so it is
    // no delayed timing.
    let tokens = recognize_entities("at the beginning of your first main phase");
    let mut cursor = OracleTokenCursor::new("delayed-timing-test", &tokens);
    let failure = recognize_delayed_step_timing(&mut cursor).expect_err("no anchor");
    assert_eq!(failure.state, "delayed-step.timing.next");
    // `the first main phase of your next turn` keeps its next-turn reading.
    let tokens = recognize_entities("at the beginning of the first main phase of your next turn");
    let mut cursor = OracleTokenCursor::new("delayed-timing-test", &tokens);
    let timing = recognize_delayed_step_timing(&mut cursor).expect("next turn");
    assert_eq!(timing.step, DelayedTurnStep::PrecombatMain);
    assert_eq!(timing.turn, DelayedStepTurnNode::ControllerNextTurn);
}
