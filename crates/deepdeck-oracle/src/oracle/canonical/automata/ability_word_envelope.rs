//! Registered ability words label a grammar; they do not change its effects.
use super::super::{MachineResult, OracleTokenCursor};
use crate::oracle::model::RecognizedEntity;

pub(in crate::oracle::canonical) fn ability_word_body_start(
    tokens: &[RecognizedEntity],
) -> Option<usize> {
    let words = tokens
        .iter()
        .take_while(|token| token.token_type == "abilityWord")
        .count();
    if words == 0 {
        return Some(0);
    }
    tokens
        .get(words)
        .filter(|token| token.raw == "\u{2014}" && token.token_type == "separator")
        .map(|_| words + 1)
}

pub(in crate::oracle::canonical) fn recognize_optional_ability_word_envelope(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<()> {
    cursor.enter("ability-word.envelope.words");
    let mut found = false;
    while cursor
        .peek_token()
        .is_some_and(|token| token.token_type == "abilityWord")
    {
        cursor.consume_type("abilityWord")?;
        found = true;
    }
    if found {
        cursor.enter("ability-word.envelope.separator");
        cursor.consume("\u{2014}")?;
    }
    cursor.enter("ability-word.envelope.complete");
    Ok(())
}

/// Where the body of an ability starts once a rules-free label is removed
/// (CR 207.2c-d), or `None` when the ability has no such label. Saga chapter
/// symbols share the label shape but number chapter abilities (CR 714.2b), so
/// they are never stripped; Dungeon room names are claimed before this point.
pub(in crate::oracle::canonical) fn rules_free_label_body_start(
    tokens: &[RecognizedEntity],
) -> Option<usize> {
    let start =
        ability_word_body_start(tokens).filter(|start| *start > 0 && *start < tokens.len())?;
    let chapter_symbols = tokens[..start - 1]
        .iter()
        .all(|token| token.raw == "," || super::roman_chapter_value(&token.raw).is_some());
    (!chapter_symbols).then_some(start)
}

/// A labeled paragraph of a spell continues the spell's instructions (CR
/// 207.2c: the label has no rules meaning; CR 608.2c: the spell's
/// instructions are followed in written order, in one lexical scope). When
/// the paragraph alone failed because a reference in it has no antecedent
/// (`Morbid — That creature gets ...`, `Addendum — ..., put a +1/+1 counter
/// on each of those creatures`), its antecedent is in the paragraph before
/// it: the byte offset of the body after the label, which the logical
/// ability boundary appends to that paragraph. `None` for an unlabeled
/// paragraph or any other failure, which stays the paragraph's own.
pub(in crate::oracle::canonical) fn spell_paragraph_continuation(
    tokens: &[RecognizedEntity],
    failure_state: &str,
) -> Option<usize> {
    // A paragraph of a spell that opens with a delayed step timing (`At the
    // beginning of your next upkeep, ...`) is no printed trigger: a step
    // anchored on `next` or `this turn` exists only once an effect creates
    // the delayed triggered ability (CR 603.7a). It continues the spell's
    // instructions, labeled or not.
    if let Some(start) = delayed_step_paragraph_start(tokens) {
        return tokens.get(start).map(|token| token.span_start);
    }
    if !super::unresolved_antecedent_state(failure_state) {
        return None;
    }
    let start = rules_free_label_body_start(tokens)?;
    tokens.get(start).map(|token| token.span_start)
}

/// The body start of a paragraph whose first clause is a complete delayed
/// step timing followed by its comma (`at the beginning of the next end
/// step,`, `at the beginning of your next upkeep,`), read by the shared
/// delayed-step reader of the effect program. A rules-free label is skipped
/// (CR 207.2c); a chapter or other label is not. `None` when the timing does
/// not read completely (a printed `at the beginning of your upkeep` never
/// does: it has no `next` or `this turn` anchor).
fn delayed_step_paragraph_start(tokens: &[RecognizedEntity]) -> Option<usize> {
    let start = match rules_free_label_body_start(tokens) {
        Some(start) => start,
        None if ability_word_body_start(tokens) == Some(0) => 0,
        None => return None,
    };
    let body = tokens.get(start..)?;
    let mut cursor = OracleTokenCursor::new("spell-paragraph-delayed-step", body);
    if !super::delayed_step_timing_starts(&cursor) {
        return None;
    }
    super::recognize_delayed_step_timing(&mut cursor).ok()?;
    (cursor.peek() == Some(",")).then_some(start)
}

/// The label of an activated ability, read before its costs. An ability or
/// flavor word (CR 207.2c) has no rules meaning and yields `None`; an
/// activation keyword (`Boast —`, `Exhaust —`, `Forecast —`, `Power-up —`)
/// adds the rules of its definition and is returned to the activated parent.
/// Any other catalog mechanic label is left unread, so its costs reader
/// reports it explicitly instead of silently dropping its rules.
pub(in crate::oracle::canonical) fn recognize_activation_label(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<super::ActivationKeyword>> {
    let tokens = cursor.token_slice(cursor.position(), usize::MAX);
    let words = tokens
        .iter()
        .take_while(|token| token.token_type == "abilityWord")
        .count();
    if words > 0
        && tokens
            .get(words)
            .is_some_and(|token| token.raw == "\u{2014}")
    {
        cursor.enter("activation.effect-sequence.label");
        cursor.advance_to(cursor.position() + words + 1)?;
        return Ok(None);
    }
    let keyword =
        crate::oracle::ability_catalog::match_catalog_mechanic(tokens, 0).and_then(|matched| {
            super::ActivationKeyword::from_canonical_id(matched.canonical_id)
                .filter(|_| {
                    tokens
                        .get(matched.end_token)
                        .is_some_and(|token| token.raw == "\u{2014}")
                })
                .map(|keyword| (keyword, matched.end_token))
        });
    if let Some((keyword, width)) = keyword {
        cursor.enter("activation.effect-sequence.keyword-label");
        cursor.advance_to(cursor.position() + width + 1)?;
        return Ok(Some(keyword));
    }
    Ok(None)
}

/// The `To solve —` label of a Case (CR 720.3): a keyword ability, not a
/// rules-free ability word (CR 207.2c), so its condition is never read as a
/// static ability. Returns the token index where the condition starts, or
/// `None` when the line is not a `To solve` line of a Case face. The label
/// exists only on a Case (CR 720.3a), so a face without the Case subtype
/// keeps its own reading of the same words.
pub(in crate::oracle::canonical) fn case_to_solve_condition_start(
    tokens: &[RecognizedEntity],
    face_type_line: &str,
) -> Option<usize> {
    let case_face = face_type_line
        .split_once('\u{2014}')
        .is_some_and(|(_, subtypes)| {
            subtypes
                .split(|character: char| !character.is_alphanumeric())
                .any(|word| word == "Case")
        });
    let label = tokens.first()?.raw.eq_ignore_ascii_case("to")
        && tokens.get(1)?.raw.eq_ignore_ascii_case("solve")
        && tokens.get(2)?.raw == "\u{2014}";
    (case_face && label).then_some(3)
}
