//! A pile exiled face down, shuffled and put back (CR 406.3, 401.2).
//!
//! ```text
//! ShuffledPile := "exile" SOURCE "and" "the" "top" N "cards" "of" "your"
//!                 "library" "in" "a" "face-down" "pile" "."
//!                 "if" "you" "do" "," "shuffle" "that" "pile" "and" "put"
//!                 "it" "back" "on" "top" "of" "your" "library"
//! SOURCE       := "it" | "this" NOUN
//! ```
//!
//! Both sentences are one action: the pile exists only between them, and
//! nothing is exiled unless the whole pile is (Triumph of Saint Katherine).
//! `it` must be proven to name the ability's source; another antecedent is
//! refused instead of being read as the source.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    EffectRecognitionContext, NumericAtom, PlayerActionNode, PlayerEffectSubject,
    SingularPlayerAction, recognize_numeric_atom, source_pronoun_antecedent,
};

fn phrase_at(cursor: &OracleTokenCursor<'_>, offset: usize, phrase: &[&str]) -> bool {
    phrase.iter().enumerate().all(|(index, word)| {
        cursor
            .peek_ahead(offset + index)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
    })
}

/// The width of `it` / `this NOUN` after `exile`. Lexical lookahead only.
fn source_width(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let width = if phrase_at(cursor, 1, &["it"]) {
        1
    } else if phrase_at(cursor, 1, &["this"]) {
        2
    } else {
        return None;
    };
    Some(width)
}

/// Whether the action starts here: the count is the only free word before
/// `in a face-down pile`.
pub(in crate::oracle::canonical) fn shuffled_pile_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    phrase_at(cursor, 0, &["exile"])
        && source_width(cursor).is_some_and(|width| {
            let after = 1 + width;
            phrase_at(cursor, after, &["and", "the", "top"])
                && phrase_at(
                    cursor,
                    after + 4,
                    &[
                        "cards",
                        "of",
                        "your",
                        "library",
                        "in",
                        "a",
                        "face-down",
                        "pile",
                    ],
                )
        })
}

/// Reads the action [`shuffled_pile_starts`] claimed. The last sentence
/// terminator stays with the enclosing sequence.
pub(in crate::oracle::canonical) fn recognize_shuffled_pile(
    cursor: &mut OracleTokenCursor<'_>,
    context: &EffectRecognitionContext,
) -> MachineResult<PlayerActionNode> {
    cursor.enter("shuffled-pile.source");
    let width = source_width(cursor)
        .ok_or_else(|| cursor.fail("`it` or `this NOUN` as the ability's source"))?;
    if width == 1 {
        cursor.require(
            source_pronoun_antecedent(context).is_some(),
            "`it` naming the ability's source",
        )?;
    }
    cursor.advance_to(cursor.position() + 1 + width)?;
    cursor.enter("shuffled-pile.top-cards");
    cursor.consume_phrase(&["and", "the", "top"])?;
    let count = match recognize_numeric_atom(cursor)? {
        NumericAtom::Integer(count) if count >= 1 => count,
        _ => return Err(cursor.fail("a positive literal number of cards")),
    };
    cursor.consume_phrase(&[
        "cards",
        "of",
        "your",
        "library",
        "in",
        "a",
        "face-down",
        "pile",
        ".",
    ])?;
    cursor.enter("shuffled-pile.put-back");
    cursor.consume_phrase(&[
        "if", "you", "do", ",", "shuffle", "that", "pile", "and", "put", "it", "back", "on", "top",
        "of", "your", "library",
    ])?;
    Ok(PlayerActionNode {
        player: PlayerEffectSubject::Controller,
        action: SingularPlayerAction::ShuffledPile { count },
    })
}
