//! `exile cards from the top of your library until you exile cards with total
//! mana value N or greater`: the stop condition on the total mana value of
//! the cards the action itself exiles (CR 202.3, 608.2c). The exile parent
//! owns the action and the library; this child owns the condition only.
use super::super::{MachineResult, OracleTokenCursor};
use super::{CardCollectionVerb, NumericAtom, NumericExpression, recognize_numeric_atom};
use crate::oracle::model::RecognizedEntity;

/// What ends `reveal|exile cards from the top of your library until ...`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum LibraryUntilStop {
    /// The stated count of matching cards was revealed or exiled.
    Matches,
    /// The cards exiled by the action have at least the stated total mana
    /// value; the action's quantity is that total.
    TotalManaValue,
}

/// How the stop condition restates the player it is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RestatedActor {
    /// `you exile`, `you have exiled`: the pronoun of the exiling player,
    /// written as such or shifted from the performer's `they`.
    You,
    /// `that player has exiled`: a player named earlier.
    ThatPlayer,
}

/// The actor and its verb before `cards with total mana value`, and their
/// width. Any other wording is another condition.
fn exiled_total_actor(cursor: &OracleTokenCursor<'_>) -> Option<(RestatedActor, usize)> {
    const ACTORS: [(RestatedActor, &[&str]); 3] = [
        (RestatedActor::You, &["you", "exile"]),
        (RestatedActor::You, &["you", "have", "exiled"]),
        (
            RestatedActor::ThatPlayer,
            &["that", "player", "has", "exiled"],
        ),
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
        .find(|(_, actor)| {
            words_at(0, actor)
                && words_at(actor.len(), &["cards", "with", "total", "mana", "value"])
        })
        .map(|(kind, actor)| (*kind, actor.len()))
}

/// A noun naming a player, possessive or not.
fn names_player(token: &RecognizedEntity) -> bool {
    let raw = token.raw.replace('\u{2019}', "'").to_ascii_lowercase();
    let noun = raw
        .strip_suffix("'s")
        .or_else(|| raw.strip_suffix("s'"))
        .unwrap_or(&raw);
    matches!(
        noun,
        "player"
            | "players"
            | "opponent"
            | "opponents"
            | "controller"
            | "controllers"
            | "owner"
            | "owners"
    )
}

/// Proves that the restated actor is the player who exiles the cards. The
/// written tokens before the condition decide: a person shift rewrites the
/// words of the performer's sentence in place and keeps their spans.
fn actor_is_the_exiling_player(cursor: &OracleTokenCursor<'_>, actor: RestatedActor) -> bool {
    let before = cursor.token_slice(0, cursor.position());
    let Some(verb) = before.iter().rposition(|token| {
        token.raw.eq_ignore_ascii_case("exile") || token.raw.eq_ignore_ascii_case("exiles")
    }) else {
        return false;
    };
    let width = |token: &RecognizedEntity| token.span_end.saturating_sub(token.span_start);
    let subject_is_player = verb > 0 && names_player(&before[verb - 1]);
    match actor {
        RestatedActor::You => {
            let written_you = cursor
                .token_slice(cursor.position(), cursor.position() + 1)
                .first()
                .is_some_and(|token| width(token) == "you".len());
            let third_person = subject_is_player || width(&before[verb]) == "exiles".len();
            // `they` belongs to a third-person exile, `you` to one of the
            // ability's controller.
            written_you != third_person
        }
        // The only player the ability names so far, as the subject of the
        // exile itself.
        RestatedActor::ThatPlayer => {
            subject_is_player && before.iter().filter(|token| names_player(token)).count() == 1
        }
    }
}

/// Reads the total stop condition right after `until`, or nothing when the
/// condition is another one. The total is a positive literal: a stop at
/// zero would exile nothing, and no printed total depends on `X`.
pub(in crate::oracle::canonical) fn recognize_exiled_total_stop(
    cursor: &mut OracleTokenCursor<'_>,
    verb: CardCollectionVerb,
) -> MachineResult<Option<NumericExpression>> {
    let Some((actor, width)) = exiled_total_actor(cursor) else {
        return Ok(None);
    };
    cursor.enter("card-action.exile-until.total.actor");
    cursor.require(
        verb == CardCollectionVerb::Exiled,
        "an exile for a condition on the cards exiled",
    )?;
    cursor.enter("card-action.exile-until.total.actor-proof");
    cursor.require(
        actor_is_the_exiling_player(cursor, actor),
        "the player who exiles the cards as the one the condition counts for",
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
