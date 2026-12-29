//! A player or a number a permanent stores as it enters, and its readers
//! (CR 614.12):
//!
//! ```text
//! Domain := "a" "player" | "an" "opponent" | "a" "number" [Range]
//! Range  := "between" N "and" M          (both bounds included)
//!         | "greater" "than" N
//! Reader := "the" "chosen" "number"
//! ```
//!
//! The determiner and the storing frame belong to `entry_frame.rs`. The
//! readers stay symbolic (`contextual_binding::ENTRY_NUMBER_REFERENCE`);
//! card composition binds them to the choice of the same face or refuses
//! the ability. `protection from the chosen player` is a quality of
//! `protection.rs`.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    EntryChoiceDomain, NumericAtom, NumericExpression, NumericQuantity, recognize_numeric_atom,
};

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

fn literal_bound(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<i64> {
    match recognize_numeric_atom(cursor)? {
        NumericAtom::Integer(value) if value >= 0 => Ok(value),
        _ => Err(cursor.fail("a non-negative integer bound of the chosen number")),
    }
}

/// The player or number domain after its determiner; `None` for a word of
/// another domain, without consuming it.
pub(in crate::oracle::canonical) fn recognize_player_or_number(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<EntryChoiceDomain>> {
    if word_at(cursor, 0, "player") {
        cursor.enter("replacement.entry-choice.player");
        cursor.consume("player")?;
        return Ok(Some(EntryChoiceDomain::Player {
            opponents_only: false,
        }));
    }
    if word_at(cursor, 0, "opponent") {
        cursor.enter("replacement.entry-choice.opponent");
        cursor.consume("opponent")?;
        return Ok(Some(EntryChoiceDomain::Player {
            opponents_only: true,
        }));
    }
    if !word_at(cursor, 0, "number") {
        return Ok(None);
    }
    cursor.enter("replacement.entry-choice.number");
    cursor.consume("number")?;
    if word_at(cursor, 0, "between") {
        cursor.enter("replacement.entry-choice.number.range");
        cursor.consume("between")?;
        let minimum = literal_bound(cursor)?;
        cursor.consume("and")?;
        let maximum = literal_bound(cursor)?;
        cursor.require(minimum <= maximum, "an ordered number range")?;
        return Ok(Some(EntryChoiceDomain::Number {
            minimum,
            maximum: Some(maximum),
        }));
    }
    if word_at(cursor, 0, "greater") && word_at(cursor, 1, "than") {
        cursor.enter("replacement.entry-choice.number.minimum");
        cursor.consume_phrase(&["greater", "than"])?;
        let bound = literal_bound(cursor)?;
        return Ok(Some(EntryChoiceDomain::Number {
            minimum: bound + 1,
            maximum: None,
        }));
    }
    Ok(Some(EntryChoiceDomain::Number {
        minimum: 0,
        maximum: None,
    }))
}

/// Lexical lookahead for `the chosen number`.
pub(in crate::oracle::canonical) fn entry_chosen_number_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_at(cursor, 0, "the") && word_at(cursor, 1, "chosen") && word_at(cursor, 2, "number")
}

pub(in crate::oracle::canonical) fn recognize_entry_chosen_number(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.entry-chosen-number");
    cursor.consume_phrase(&["the", "chosen", "number"])?;
    Ok(NumericExpression::Quantity(Box::new(
        NumericQuantity::EntryChosenNumber,
    )))
}

pub(in crate::oracle::canonical) fn is_entry_chosen_number(expression: &NumericExpression) -> bool {
    matches!(
        expression,
        NumericExpression::Quantity(quantity)
            if matches!(**quantity, NumericQuantity::EntryChosenNumber)
    )
}

#[cfg(test)]
#[path = "entry_player_number_tests.rs"]
mod tests;
