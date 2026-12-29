//! `Spells and abilities PLAYERS control can't cause their controller to
//! ACTION` (CR 101.2): a prohibition on what an effect makes its own
//! controller do, whatever the effect.
//!
//! ```text
//! Prohibition := "spells" "and" "abilities" Controllers ("can't" | "cannot")
//!                "cause" "their" "controller" "to" Action "."
//! Controllers := "your" "opponents" "control" | "you" "control"
//! Action      := "search" "their" "library"
//! ```
//!
//! `their controller` is the controller of the spell or ability; any other
//! player it would act on (`can't cause you to ...`) is another relation and
//! stays unread, as does any other action.
use super::super::{MachineResult, OracleTokenCursor};

/// Whose spells and abilities the prohibition reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CauseControllers {
    Opponents,
    You,
}

/// What such an effect can't make its own controller do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CausedActionNode {
    /// CR 701.23: search their own library.
    SearchOwnLibrary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CausedActionProhibitionNode {
    pub controllers: CauseControllers,
    pub action: CausedActionNode,
}

fn word_is(cursor: &OracleTokenCursor<'_>, word: &str) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
}

/// `Ok(None)` when the sentence does not reach `can't cause their
/// controller`; the frame commits there.
pub(in crate::oracle::canonical) fn try_recognize_caused_action_prohibition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<CausedActionProhibitionNode>> {
    let checkpoint = cursor.checkpoint();
    let Some(controllers) = recognize_prefix(cursor) else {
        cursor.rollback(checkpoint);
        return Ok(None);
    };
    cursor.enter("static.caused-action.action");
    cursor.consume("to")?;
    cursor.consume_phrase(&["search", "their", "library"])?;
    cursor.enter("static.caused-action.terminator");
    cursor.consume(".")?;
    cursor.finish()?;
    Ok(Some(CausedActionProhibitionNode {
        controllers,
        action: CausedActionNode::SearchOwnLibrary,
    }))
}

fn recognize_prefix(cursor: &mut OracleTokenCursor<'_>) -> Option<CauseControllers> {
    cursor.enter("static.caused-action.claim");
    cursor
        .consume_phrase(&["spells", "and", "abilities"])
        .ok()?;
    let controllers = if word_is(cursor, "you") {
        cursor.consume_phrase(&["you", "control"]).ok()?;
        CauseControllers::You
    } else {
        cursor
            .consume_phrase(&["your", "opponents", "control"])
            .ok()?;
        CauseControllers::Opponents
    };
    let negation = ["can't", "can\u{2019}t", "cannot"]
        .into_iter()
        .find(|word| word_is(cursor, word))?;
    cursor.consume(negation).ok()?;
    cursor
        .consume_phrase(&["cause", "their", "controller"])
        .ok()?;
    Some(controllers)
}
