use super::super::super::super::{MachineResult, OracleTokenCursor};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CollectionSelectionMethod {
    #[default]
    Choice,
    Random,
}

/// Recognizes the postfix Oracle modifier `at random`. Its absence preserves
/// ordinary player choice. Candidate collection, cardinality, and destination
/// remain independent responsibilities of the parent effect.
pub(in crate::oracle::canonical::automata) fn recognize_postfix_selection_method(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CollectionSelectionMethod> {
    cursor.enter("selection-method.start");
    if !cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("at"))
    {
        cursor.enter("selection-method.choice");
        return Ok(CollectionSelectionMethod::Choice);
    }

    cursor.enter("selection-method.random.relation");
    cursor.consume("at")?;
    cursor.enter("selection-method.random.mode");
    cursor.consume("random")?;
    cursor.enter("selection-method.complete");
    Ok(CollectionSelectionMethod::Random)
}

/// Optional explicit chooser marker `of their choice`: the player performing
/// the action makes the selection (CR 101.4 order is owned by the parent's
/// iteration). Absence has the same meaning for actions whose actor always
/// chooses, so the marker contributes no semantics beyond being consumed as one
/// unit; returns whether it was present.
pub(in crate::oracle::canonical::automata) fn recognize_acting_player_choice_marker(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<bool> {
    cursor.enter("selection-method.chooser.start");
    if !cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("of"))
    {
        return Ok(false);
    }
    cursor.enter("selection-method.chooser.marker");
    cursor.consume_phrase(&["of", "their", "choice"])?;
    cursor.enter("selection-method.chooser.complete");
    Ok(true)
}

/// Who picks the objects of one selection, as a postnominal tail of its
/// operand states it (CR 101.4, 115.1, 608.2d): the player performing the
/// action (`of their choice`), the ability's controller (`of your choice`),
/// another player (`of an opponent's choice`, `of target opponent's
/// choice`) or the game (`at random`, `chosen at random`). The candidates and
/// the quantity stay the parent operand's; only the picker is typed here,
/// and each parent admits the choosers its lowering represents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ObjectSelectionChooser {
    /// `of your choice`: the ability's controller.
    Controller,
    /// `of their choice`: the player the action's subject names.
    ActingPlayer,
    /// `of an opponent's choice`: one opponent of the ability's controller,
    /// named by the controller when there are several.
    AnOpponent,
    /// `of target opponent's choice`: an opponent declared as a target of
    /// the ability (CR 115.1); the parent owns the declaration.
    TargetOpponent,
    /// `at random` / `chosen at random`: the game's replayable random pick.
    Random,
}

/// The lowercase word at `offset`, with a typographic apostrophe read as `'`.
fn chooser_word(cursor: &OracleTokenCursor<'_>, offset: usize) -> String {
    cursor
        .peek_ahead(offset)
        .unwrap_or("")
        .to_ascii_lowercase()
        .replace('\u{2019}', "'")
}

/// The chooser tail at the cursor and its width. Pure lookahead.
pub(in crate::oracle::canonical) fn object_selection_chooser_at(
    cursor: &OracleTokenCursor<'_>,
) -> Option<(usize, ObjectSelectionChooser)> {
    let word = |offset: usize| chooser_word(cursor, offset);
    if word(0) == "at" && word(1) == "random" {
        return Some((2, ObjectSelectionChooser::Random));
    }
    if word(0) == "chosen" && word(1) == "at" && word(2) == "random" {
        return Some((3, ObjectSelectionChooser::Random));
    }
    if word(0) != "of" {
        return None;
    }
    match (word(1).as_str(), word(2).as_str(), word(3).as_str()) {
        ("your", "choice", _) => Some((3, ObjectSelectionChooser::Controller)),
        ("their", "choice", _) => Some((3, ObjectSelectionChooser::ActingPlayer)),
        ("an", "opponent's", "choice") => Some((4, ObjectSelectionChooser::AnOpponent)),
        ("target", "opponent's", "choice") => Some((4, ObjectSelectionChooser::TargetOpponent)),
        _ => None,
    }
}

/// Reads the chooser tail of a selection operand, if one starts. Nothing
/// is consumed otherwise. A player relation written right after it (`of an
/// opponent's choice they control`) would relate the objects to the
/// choosing player, which no chooser carries: the selection ends at the
/// chooser and the parent's connector must follow, so such a tail keeps the
/// parent's failure.
pub(in crate::oracle::canonical) fn recognize_object_selection_chooser(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<ObjectSelectionChooser>> {
    let Some((width, chooser)) = object_selection_chooser_at(cursor) else {
        return Ok(None);
    };
    cursor.enter("selection-method.chooser.typed");
    cursor.advance_to(cursor.position() + width)?;
    cursor.enter("selection-method.chooser.complete");
    Ok(Some(chooser))
}
