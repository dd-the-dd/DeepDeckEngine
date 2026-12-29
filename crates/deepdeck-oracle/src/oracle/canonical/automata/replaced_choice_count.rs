//! `Look at the top ... . Put one of those cards into your hand. If COND,
//! put two of those cards into your hand instead. Put the rest ...`: the
//! third sentence replaces only the number of cards chosen by the second one
//! (CR 608.2c). There is one choice among the looked-at cards and one
//! remainder.
//!
//! ```text
//! Program  := Look "." Chosen "." Replaced "." Rest "."
//! Look     := "Look" "at" "the" "top" ...
//! Chosen   := "Put" N "of" ("them" | "those" "cards") "into" "your" "hand"
//! Replaced := "If" COND "," Chosen "instead"
//! Rest     := "Put" "the" "rest" ...
//! ```
//!
//! This reader owns the replaced number and its condition. The other three
//! sentences are the ordinary program the shared parent reads.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    EffectRecognitionContext, NumericAtom, SentenceConditionContext, SentenceConditionNode,
    recognize_numeric_atom, recognize_sentence_condition,
};
use crate::oracle::model::RecognizedEntity;
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

/// The replaced number of a choice, its condition and the program left when
/// the replacing sentence is taken out.
#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) struct ReplacedChoiceCountNode {
    pub condition: SentenceConditionNode,
    pub default_count: i64,
    pub replacing_count: i64,
    pub program: Vec<RecognizedEntity>,
    /// The position of the sentence taken out of the program.
    pub start: usize,
    pub end: usize,
}

fn sentence_starts(tokens: &[RecognizedEntity], start: usize, words: &[&str]) -> bool {
    words.iter().enumerate().all(|(offset, word)| {
        tokens
            .get(start + offset)
            .is_some_and(|token| token.raw.eq_ignore_ascii_case(word))
    })
}

/// `put N of them|those cards into your hand`.
fn recognize_chosen_count(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<i64> {
    cursor.enter("sequence.replaced-choice-count.choice");
    cursor.consume("put")?;
    let NumericAtom::Integer(count) = recognize_numeric_atom(cursor)? else {
        return Err(cursor.fail("a literal number of cards"));
    };
    cursor.require(count > 0, "a positive number of cards")?;
    cursor.consume("of")?;
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("them"))
    {
        cursor.consume("them")?;
    } else {
        cursor.consume_phrase(&["those", "cards"])?;
    }
    cursor.consume_phrase(&["into", "your", "hand"])?;
    Ok(count)
}

/// Reads the whole four-sentence program, or nothing when the ability is
/// another construct.
pub(in crate::oracle::canonical) fn recognize_replaced_choice_count(
    tokens: &[RecognizedEntity],
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> Option<ReplacedChoiceCountNode> {
    let periods = tokens
        .iter()
        .enumerate()
        .filter(|(_, token)| token.raw == ".")
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    let [look, chosen, replaced, rest] = periods.as_slice() else {
        return None;
    };
    let (chosen_start, start, end) = (look + 1, chosen + 1, replaced + 1);
    if rest + 1 != tokens.len()
        || !sentence_starts(tokens, 0, &["look", "at", "the", "top"])
        || !sentence_starts(tokens, start, &["if"])
        || !sentence_starts(tokens, end, &["put", "the", "rest"])
    {
        return None;
    }
    let mut cursor = OracleTokenCursor::new("replaced-choice-count", tokens);
    let mut read = || -> MachineResult<(i64, SentenceConditionNode, i64)> {
        cursor.advance_to(chosen_start)?;
        let default_count = recognize_chosen_count(&mut cursor)?;
        cursor.consume(".")?;
        let effects = EffectRecognitionContext::default();
        let condition = recognize_sentence_condition(
            &mut cursor,
            &SentenceConditionContext {
                name_links,
                name_failure,
                effects: &effects,
                card_target: None,
                card_focus: false,
                departed_targets: &[],
            },
        )?;
        let replacing_count = recognize_chosen_count(&mut cursor)?;
        cursor.enter("sequence.replaced-choice-count.instead");
        cursor.consume("instead")?;
        cursor.consume(".")?;
        Ok((default_count, condition, replacing_count))
    };
    let (default_count, condition, replacing_count) = read().ok()?;
    let first = tokens.first()?.index;
    let mut program = [&tokens[..start], &tokens[end..]].concat();
    for (offset, token) in program.iter_mut().enumerate() {
        token.index = first + offset;
    }
    Some(ReplacedChoiceCountNode {
        condition,
        default_count,
        replacing_count,
        program,
        start,
        end,
    })
}
