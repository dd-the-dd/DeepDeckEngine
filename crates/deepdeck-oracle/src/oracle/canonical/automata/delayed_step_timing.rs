use super::super::{MachineResult, OracleTokenCursor};
use super::DelayedTurnStep;

/// Whose turn supplies the step that wakes a delayed trigger (CR 603.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum DelayedStepTurnNode {
    /// `the next STEP`: the next such step of any player's turn.
    AnyTurn,
    /// `your next STEP`: the next such step of the controller's turn.
    ControllerTurn,
    /// `the next turn's STEP`: that step of the turn after this one, never a
    /// later step of the current turn.
    NextTurn,
    /// `this turn's next STEP` / `the next STEP this turn`: that step of the
    /// current turn only; the trigger ends with the turn when no such step
    /// comes (CR 603.7a).
    ThisTurn,
    /// `your next STEP this turn`: the controller's step of the current turn
    /// only.
    ControllerThisTurn,
    /// `the STEP on|of your next turn`: that step of the controller's next
    /// turn, never a step of the current turn.
    ControllerNextTurn,
    /// `the first STEP [of the game]`: that step of the game's first turn,
    /// whoever's turn it is (CR 500.1, 103.6b). Only a rule created before
    /// that turn ends ever sees it.
    FirstTurnOfGame,
    /// `your first STEP [of the game]` / `your first main phase of the
    /// game`: that step of the controller's first turn of the game.
    ControllerFirstTurnOfGame,
    /// `that turn's STEP` (CR 500.7): that step of the extra turn an earlier
    /// action of the same program created; the program lowering binds the
    /// antecedent turn (`effects/created_turn.rs`).
    CreatedTurn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct DelayedStepTimingNode {
    pub step: DelayedTurnStep,
    pub turn: DelayedStepTurnNode,
}

/// A program range whose actions are not performed now: resolving creates a
/// rule that performs them later, a delayed triggered ability at the stated
/// step or event (CR 603.7a) or a replacement (CR 614.1a). The sequence
/// parent owns the range; the rule node owns timing, event and lifetime.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct DelayedFrameNode {
    pub first_effect: usize,
    pub end_effect: usize,
    pub rule: super::EffectCreatedRuleNode,
    /// The sequence's conditional instruction whose `if` intervenes in this
    /// delayed trigger (CR 603.4): its range is exactly this frame's, and
    /// the lowering checks its condition when the trigger would trigger and
    /// as it resolves, never when the creating ability resolves.
    pub intervening: Option<usize>,
    /// The range is every action of the sentence that states its timing: a
    /// preposed `At the beginning of ..., ACTIONS.` or a trailing timing
    /// after the sentence's only action. An outcome sentence after it (`If
    /// you do|don't, ...`) restates the delayed instruction itself, so it
    /// belongs to the created trigger (CR 603.7, 608.2c).
    pub whole_sentence: bool,
    /// What a `the next time` prevention does besides (CR 615.5), stated by
    /// the sentence after it.
    pub rider: Option<super::CreatedPreventionRider>,
}

impl DelayedFrameNode {
    pub(in crate::oracle::canonical) fn shifted(self, offset: usize) -> Self {
        Self {
            first_effect: self.first_effect + offset,
            end_effect: self.end_effect + offset,
            ..self
        }
    }
}

/// Whether the cursor stands on `at the beginning of`, the introducer of a
/// delayed step timing inside an effect program.
pub(in crate::oracle::canonical) fn delayed_step_timing_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let phrase = |words: &[&str]| {
        words.iter().enumerate().all(|(offset, word)| {
            cursor
                .peek_ahead(offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
    };
    phrase(&["at", "the", "beginning", "of"])
        || phrase(&["at", "end", "of", "combat"])
        || (phrase(&["at", "this"]) && this_turns_next_end_of_combat(cursor, 1))
}

/// `this turn's next end of combat` at `offset` (CR 511.2): the end of
/// combat step of this turn's next combat phase.
fn this_turns_next_end_of_combat(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    let word = |at: usize, expected: &str| {
        cursor
            .peek_ahead(offset + at)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    word(0, "this")
        && cursor
            .peek_ahead(offset + 1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("turn's") || raw == "turn\u{2019}s")
        && word(2, "next")
        && word(3, "end")
        && word(4, "of")
        && word(5, "combat")
}

/// Reads `at the beginning of {the|your} next [turn's] STEP [this turn]`,
/// `at the beginning of the STEP {on|of} your next turn` or `at the
/// beginning of {the|your} first STEP [of the game]`.
pub(in crate::oracle::canonical) fn recognize_delayed_step_timing(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<DelayedStepTimingNode> {
    cursor.enter("delayed-step.timing.introducer");
    // `at this turn's next end of combat`: the next end of combat step of
    // this turn; it never waits for another turn (CR 511.2, 603.7a).
    if this_turns_next_end_of_combat(cursor, 1) {
        cursor.consume_phrase(&["at", "this"])?;
        let possessive = cursor.peek().expect("checked possessive turn").to_string();
        cursor.consume(&possessive)?;
        cursor.consume_phrase(&["next", "end", "of", "combat"])?;
        return Ok(DelayedStepTimingNode {
            step: DelayedTurnStep::EndOfCombat,
            turn: DelayedStepTurnNode::ThisTurn,
        });
    }
    // `at end of combat`: the next end of combat step, this combat's when
    // one is in progress (CR 511.2, 603.7a).
    if cursor
        .peek_ahead(1)
        .is_some_and(|raw| raw.eq_ignore_ascii_case("end"))
    {
        cursor.consume_phrase(&["at", "end", "of", "combat"])?;
        return Ok(DelayedStepTimingNode {
            step: DelayedTurnStep::EndOfCombat,
            turn: DelayedStepTurnNode::AnyTurn,
        });
    }
    cursor.consume_phrase(&["at", "the", "beginning", "of"])?;
    cursor.enter("delayed-step.timing.turn");
    let turn = match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
        Some("the") => {
            cursor.consume("the")?;
            DelayedStepTurnNode::AnyTurn
        }
        Some("your") => {
            cursor.consume("your")?;
            DelayedStepTurnNode::ControllerTurn
        }
        // `that turn's STEP`: a step of the turn an earlier action created.
        Some("that") if possessive_turn_at(cursor, 1) => {
            cursor.enter("delayed-step.timing.created-turn");
            cursor.consume("that")?;
            let possessive = cursor.peek().expect("checked possessive turn").to_string();
            cursor.consume(&possessive)?;
            cursor.enter("delayed-step.timing.created-turn.step");
            let step = recognize_turn_step(cursor)?;
            return Ok(DelayedStepTimingNode {
                step,
                turn: DelayedStepTurnNode::CreatedTurn,
            });
        }
        _ => return Err(cursor.fail("`the next`, `your next` or `that turn's`")),
    };
    // `the first upkeep`, `your first upkeep`, `your first main phase of
    // the game` (CR 500.1): the step of the first turn of the game, or of
    // the controller's first turn. `first main phase` alone names the
    // precombat main phase of a turn (CR 505.1a), so with a main phase the
    // game is written.
    if word_at(cursor, 0, "first") && game_ordinal_step_follows(cursor) {
        cursor.enter("delayed-step.timing.game-ordinal");
        let step = if word_at(cursor, 1, "main") {
            recognize_turn_step(cursor)?
        } else {
            cursor.consume("first")?;
            cursor.enter("delayed-step.timing.game-ordinal.step");
            recognize_turn_step(cursor)?
        };
        cursor.enter("delayed-step.timing.game-ordinal.scope");
        if word_at(cursor, 0, "of") && word_at(cursor, 1, "the") && word_at(cursor, 2, "game") {
            cursor.consume_phrase(&["of", "the", "game"])?;
        }
        return Ok(DelayedStepTimingNode {
            step,
            turn: match turn {
                DelayedStepTurnNode::AnyTurn => DelayedStepTurnNode::FirstTurnOfGame,
                _ => DelayedStepTurnNode::ControllerFirstTurnOfGame,
            },
        });
    }
    // `the STEP on|of your next turn` (CR 500.1): the step names its turn
    // after it.
    if turn == DelayedStepTurnNode::AnyTurn && !word_at(cursor, 0, "next") {
        cursor.enter("delayed-step.timing.step");
        let step = recognize_turn_step(cursor)?;
        cursor.enter("delayed-step.timing.following-turn");
        if !(word_at(cursor, 0, "on") || word_at(cursor, 0, "of")) {
            return Err(cursor.fail("`on your next turn` or `of your next turn`"));
        }
        let relation = cursor.peek().expect("checked relation").to_string();
        cursor.consume(&relation)?;
        cursor.consume_phrase(&["your", "next", "turn"])?;
        return Ok(DelayedStepTimingNode {
            step,
            turn: DelayedStepTurnNode::ControllerNextTurn,
        });
    }
    cursor.enter("delayed-step.timing.next");
    cursor.consume("next")?;
    // `the next turn's STEP`: the step of the following turn (CR 500.1).
    let turn = if turn == DelayedStepTurnNode::AnyTurn && possessive_turn_at(cursor, 0) {
        cursor.enter("delayed-step.timing.next-turn");
        let possessive = cursor.peek().expect("checked possessive turn").to_string();
        cursor.consume(&possessive)?;
        DelayedStepTurnNode::NextTurn
    } else {
        turn
    };
    cursor.enter("delayed-step.timing.step");
    let step = recognize_turn_step(cursor)?;
    // `the next STEP this turn`: that step of the current turn only
    // (CR 603.7a).
    if word_at(cursor, 0, "this") && word_at(cursor, 1, "turn") {
        cursor.enter("delayed-step.timing.this-turn");
        let turn = match turn {
            DelayedStepTurnNode::AnyTurn => DelayedStepTurnNode::ThisTurn,
            DelayedStepTurnNode::ControllerTurn => DelayedStepTurnNode::ControllerThisTurn,
            _ => return Err(cursor.fail("`this turn` after the next step of any or your turn")),
        };
        cursor.consume_phrase(&["this", "turn"])?;
        return Ok(DelayedStepTimingNode { step, turn });
    }
    Ok(DelayedStepTimingNode { step, turn })
}

/// At `first` after `the` / `your`: a step of the first turn of the game.
/// A step without a turn ordinal of its own (`first upkeep`, `first end
/// step`) is the game's first one; `first main phase` names the precombat
/// main phase of a turn unless `of the game` follows it.
fn game_ordinal_step_follows(cursor: &OracleTokenCursor<'_>) -> bool {
    if word_at(cursor, 1, "main") {
        return word_at(cursor, 2, "phase")
            && word_at(cursor, 3, "of")
            && word_at(cursor, 4, "the")
            && word_at(cursor, 5, "game");
    }
    ["upkeep", "draw", "end", "combat"]
        .iter()
        .any(|step| word_at(cursor, 1, step))
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

fn possessive_turn_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case("turn's") || raw == "turn\u{2019}s")
}

/// One step or phase of a turn (CR 500.1): `upkeep`, `draw step`, `end
/// step`, `combat [phase]` (its beginning of combat step, CR 507) and
/// `[precombat | first | postcombat | second] main phase` (CR 505.1a).
fn recognize_turn_step(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<DelayedTurnStep> {
    let lowered = cursor.peek().map(str::to_ascii_lowercase);
    match lowered.as_deref() {
        Some("upkeep") => {
            cursor.consume("upkeep")?;
            Ok(DelayedTurnStep::Upkeep)
        }
        Some("end") => {
            cursor.consume_phrase(&["end", "step"])?;
            Ok(DelayedTurnStep::EndStep)
        }
        Some("draw") => {
            cursor.consume_phrase(&["draw", "step"])?;
            Ok(DelayedTurnStep::Draw)
        }
        Some("combat") => {
            cursor.consume("combat")?;
            if word_at(cursor, 0, "phase") {
                cursor.consume("phase")?;
            }
            Ok(DelayedTurnStep::BeginCombat)
        }
        Some("main") => {
            cursor.consume_phrase(&["main", "phase"])?;
            Ok(DelayedTurnStep::MainPhase)
        }
        Some(ordinal @ ("precombat" | "first" | "postcombat" | "second")) => {
            let step = if matches!(ordinal, "precombat" | "first") {
                DelayedTurnStep::PrecombatMain
            } else {
                DelayedTurnStep::PostcombatMain
            };
            let raw = cursor.peek().expect("checked ordinal").to_string();
            cursor.consume(&raw)?;
            cursor.consume_phrase(&["main", "phase"])?;
            Ok(step)
        }
        _ => Err(cursor.fail("`upkeep`, `draw step`, `combat`, a main phase or `end step`")),
    }
}

#[cfg(test)]
#[path = "delayed_step_timing_tests.rs"]
mod tests;
