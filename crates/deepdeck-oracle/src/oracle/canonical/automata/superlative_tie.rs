//! The tie clause of a superlative (`or are tied for the most life`, `or
//! tied for the highest life total`, `or is tied for most common`): one
//! connector shared by every superlative reader. A tie admits equality with
//! the extremum the superlative names (CR 102.3 for player comparisons).
//!
//! ```text
//! Tie := "or" [Copula] "tied" "for" ["the"]
//! ```
//!
//! The copula agrees with the superlative's subject, so the caller states
//! which one it admits (`are` after `you`, `is` after a color, none after a
//! relative `with` phrase). The restated extremum and measure after the tie
//! belong to the caller, which must check them against its own.
use super::super::{MachineResult, OracleTokenCursor};

fn word_is(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

/// The width of `or [COPULA] tied for` at the cursor, or `None`.
fn superlative_tie_width(cursor: &OracleTokenCursor<'_>, copula: Option<&str>) -> Option<usize> {
    let mut width = 0;
    if !word_is(cursor, width, "or") {
        return None;
    }
    width += 1;
    if let Some(copula) = copula {
        if !word_is(cursor, width, copula) {
            return None;
        }
        width += 1;
    }
    (word_is(cursor, width, "tied") && word_is(cursor, width + 1, "for")).then_some(width + 2)
}

/// Lexical lookahead for the tie clause with this copula.
pub(in crate::oracle::canonical) fn superlative_tie_starts(
    cursor: &OracleTokenCursor<'_>,
    copula: Option<&str>,
) -> bool {
    superlative_tie_width(cursor, copula).is_some()
}

/// Reads `or [COPULA] tied for ["the"]` when present (`Ok(true)`) and leaves
/// the cursor on the restated extremum; `Ok(false)` without a tie.
pub(in crate::oracle::canonical) fn recognize_superlative_tie(
    cursor: &mut OracleTokenCursor<'_>,
    copula: Option<&str>,
) -> MachineResult<bool> {
    let Some(width) = superlative_tie_width(cursor, copula) else {
        return Ok(false);
    };
    cursor.enter("superlative.tie");
    cursor.advance_to(cursor.position() + width)?;
    if word_is(cursor, 0, "the") {
        cursor.consume("the")?;
    }
    Ok(true)
}
