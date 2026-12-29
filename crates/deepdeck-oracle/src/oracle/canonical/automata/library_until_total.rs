//! `exile cards from the top of your library until you exile cards with total
//! mana value N or greater`: the stop condition on the total mana value of
//! the cards the action itself exiles (CR 202.3, 608.2c). The exile parent
//! owns the action and the library; this child owns the condition only.
use super::super::{MachineResult, OracleTokenCursor};
use super::{CardCollectionVerb, NumericAtom, NumericExpression, recognize_numeric_atom};

/// What ends `reveal|exile cards from the top of your library until ...`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum LibraryUntilStop {
    /// The stated count of matching cards was revealed or exiled.
    Matches,
    /// The cards exiled by the action have at least the stated total mana
    /// value; the action's quantity is that total.
    TotalManaValue,
}

/// `you|they [have] exile[d]` / `that player has exiled` followed by `cards
/// with total mana value`: the width of the actor and its verb. The actor is
/// the exiling player restated (`you` after a performer's person shift).
fn exiled_total_actor_width(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    const ACTORS: [&[&str]; 5] = [
        &["you", "exile"],
        &["they", "exile"],
        &["you", "have", "exiled"],
        &["they", "have", "exiled"],
        &["that", "player", "has", "exiled"],
    ];
    let words_at = |offset: usize, words: &[&str]| {
        words.iter().enumerate().all(|(index, word)| {
            cursor
                .peek_ahead(offset + index)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
    };
    ACTORS
        .iter()
        .find(|actor| {
            words_at(0, actor)
                && words_at(actor.len(), &["cards", "with", "total", "mana", "value"])
        })
        .map(|actor| actor.len())
}

/// Reads the total stop condition right after `until`, or nothing when the
/// condition is another one. The total is a positive literal: a stop at
/// zero would exile nothing, and no printed total depends on `X`.
pub(in crate::oracle::canonical) fn recognize_exiled_total_stop(
    cursor: &mut OracleTokenCursor<'_>,
    verb: CardCollectionVerb,
) -> MachineResult<Option<NumericExpression>> {
    let Some(width) = exiled_total_actor_width(cursor) else {
        return Ok(None);
    };
    cursor.enter("card-action.exile-until.total.actor");
    cursor.require(
        verb == CardCollectionVerb::Exiled,
        "an exile for a condition on the cards exiled",
    )?;
    cursor.advance_to(cursor.position() + width)?;
    cursor.enter("card-action.exile-until.total.measure");
    cursor.consume_phrase(&["cards", "with", "total", "mana", "value"])?;
    cursor.enter("card-action.exile-until.total.minimum");
    let minimum = NumericExpression::Atom(recognize_numeric_atom(cursor)?);
    cursor.require(
        matches!(
            minimum,
            NumericExpression::Atom(NumericAtom::Integer(value)) if value > 0
        ),
        "a positive literal total mana value",
    )?;
    cursor.enter("card-action.exile-until.total.direction");
    cursor.consume_phrase(&["or", "greater"])?;
    // `cards exiled this way` restates the cards of this same action.
    if ["this", "way"].iter().enumerate().all(|(offset, word)| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
    }) {
        cursor.enter("card-action.exile-until.total.this-way");
        cursor.consume_phrase(&["this", "way"])?;
    }
    Ok(Some(minimum))
}

#[cfg(test)]
#[path = "library_until_total_tests.rs"]
mod tests;
