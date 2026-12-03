//! The payment record of the ability's own source: how many times it was
//! kicked and with which kicker cost (CR 702.33d-f), and how many times a
//! repeatable additional cost of it was paid (squad, CR 702.157a).
//!
//! ```text
//! Count     := ("time" | "times") (Record | "that" "spell" "was" "kicked")
//! Record    := Subject "was" "kicked"
//!            | Genitive KEYWORD "cost" "was" "paid"
//! Condition := Subject "was" "kicked" ("twice" | NUMBER "times"
//!                                       | "with" Genitive COST "kicker")
//!            | Genitive KEYWORD "cost" "was" "paid"
//! Subject   := "it" | "he" | "she" | "this" NOUN | linked source name
//! Genitive  := "its" | "his" | "her" | "this" NOUN's
//! KEYWORD   := a keyword whose cost is a repeatable additional cost (squad)
//! ```
//!
//! A kick or payment record belongs only to a spell or the permanent it
//! became, so the subject always names the ability's own source (CR 702.33g,
//! 607.2: the linked abilities of one object). The count is one shared
//! numeric quantity (`kickCount`, `additionalCostPaymentCount`); each
//! condition is the shared comparison of that quantity, so `kicked twice`,
//! `kicked with its {R} kicker` and `its squad cost was paid` add no new
//! condition kind. A plain `was kicked` stays with the cast-fact reader.
use super::super::{MachineResult, OracleTokenCursor, parse_number_word};
use super::*;
use crate::oracle::characteristic_vocabulary::{
    AcceptedForms, lookup_card_type, lookup_object_domain,
};

/// The keywords whose `KEYWORD cost` is a repeatable additional cost of the
/// spell (CR 702.157a: squad).
const REPEATABLE_ADDITIONAL_COST_KEYWORDS: &[&str] = &["squad"];

fn word_is(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

fn normalized(raw: &str) -> String {
    raw.replace('\u{2019}', "'").to_ascii_lowercase()
}

/// Whether `raw` names an object domain or a card type in the singular.
fn source_noun(raw: &str) -> bool {
    lookup_card_type(raw, AcceptedForms::SingularOnly).is_some()
        || lookup_object_domain(raw, AcceptedForms::SingularOnly).is_some()
}

/// The width of a subject naming the source at `offset`: a personal
/// pronoun, or `this NOUN`.
fn subject_width(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    if ["it", "he", "she"]
        .iter()
        .any(|pronoun| word_is(cursor, offset, pronoun))
    {
        return Some(1);
    }
    if word_is(cursor, offset, "this") && cursor.peek_ahead(offset + 1).is_some_and(source_noun) {
        return Some(2);
    }
    // The source's own printed name, through a link of the lexical name
    // resolver (`Spell Contortion was kicked`); never a name string match.
    let position = cursor.position() + offset;
    cursor
        .source_names()
        .iter()
        .find(|link| {
            link.token_start == position
                && link.token_end > link.token_start
                && matches!(
                    link.kind,
                    crate::oracle::syntax::NameLinkKind::CurrentCard
                        | crate::oracle::syntax::NameLinkKind::CurrentFace
                )
        })
        .map(|link| link.token_end - link.token_start)
}

/// The width of `that spell was kicked` at `offset`: the kick record of the
/// spell a cast event names, not of the source. Only a count reads it.
fn event_spell_kick_width(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    (word_is(cursor, offset, "that")
        && word_is(cursor, offset + 1, "spell")
        && word_is(cursor, offset + 2, "was")
        && word_is(cursor, offset + 3, "kicked"))
    .then_some(4)
}

/// The width of a genitive naming the source at `offset`: `its`, `his`,
/// `her`, or `this NOUN's`.
fn genitive_width(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    if ["its", "his", "her"]
        .iter()
        .any(|pronoun| word_is(cursor, offset, pronoun))
    {
        return Some(1);
    }
    if !word_is(cursor, offset, "this") {
        return None;
    }
    let stem = normalized(cursor.peek_ahead(offset + 1)?);
    let stem = stem.strip_suffix("'s")?;
    source_noun(stem).then_some(2)
}

/// The width of `Genitive KEYWORD cost was paid` at `offset`.
fn additional_cost_record_width(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    let genitive = genitive_width(cursor, offset)?;
    let keyword = cursor.peek_ahead(offset + genitive)?;
    (REPEATABLE_ADDITIONAL_COST_KEYWORDS
        .iter()
        .any(|candidate| keyword.eq_ignore_ascii_case(candidate))
        && word_is(cursor, offset + genitive + 1, "cost")
        && word_is(cursor, offset + genitive + 2, "was")
        && word_is(cursor, offset + genitive + 3, "paid"))
    .then_some(genitive + 4)
}

/// The width of `Subject was kicked` at `offset`.
fn kick_record_width(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    let subject = subject_width(cursor, offset)?;
    (word_is(cursor, offset + subject, "was") && word_is(cursor, offset + subject + 1, "kicked"))
        .then_some(subject + 2)
}

/// Consumes `width` tokens of a record already measured by its lookahead.
fn consume_width(cursor: &mut OracleTokenCursor<'_>, width: usize) -> MachineResult<()> {
    for _ in 0..width {
        let raw = cursor
            .peek()
            .map(str::to_string)
            .ok_or_else(|| cursor.fail("the measured payment record"))?;
        cursor.consume(&raw)?;
    }
    Ok(())
}

fn kick_count(cost: Option<String>) -> NumericExpression {
    NumericExpression::Quantity(Box::new(NumericQuantity::KickCount { cost }))
}

fn additional_cost_payment_count() -> NumericExpression {
    NumericExpression::Quantity(Box::new(NumericQuantity::AdditionalCostPaymentCount))
}

/// Lexical lookahead: `time(s) RECORD` (`for each time it was kicked`, `the
/// number of times its squad cost was paid`).
pub(in crate::oracle::canonical) fn cast_payment_count_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    (word_is(cursor, 0, "time") || word_is(cursor, 0, "times"))
        && (kick_record_width(cursor, 1).is_some()
            || event_spell_kick_width(cursor, 1).is_some()
            || additional_cost_record_width(cursor, 1).is_some())
}

/// Reads `time(s) RECORD` as the count of the source's payment record.
pub(in crate::oracle::canonical) fn recognize_cast_payment_count(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.cast-payment.noun");
    let noun = if word_is(cursor, 0, "times") {
        "times"
    } else {
        "time"
    };
    cursor.consume(noun)?;
    cursor.enter("numeric.cast-payment.record");
    // `the number of times that spell was kicked` (CR 702.33d): the kick
    // record of the spell a cast trigger's event names. Only a cast event
    // binds `that spell`.
    if let Some(width) = event_spell_kick_width(cursor, 0) {
        cursor.enter("numeric.cast-payment.event-spell");
        cursor.require(
            cursor
                .binding_environment()
                .is_some_and(|environment| environment.frame.event_spell),
            "a cast event whose spell `that spell` names",
        )?;
        consume_width(cursor, width)?;
        cursor.require(
            !word_is(cursor, 0, "with"),
            "the whole kick count (one kicker cost is paid at most once)",
        )?;
        return Ok(NumericExpression::Quantity(Box::new(
            NumericQuantity::EventSpellKickCount,
        )));
    }
    if let Some(width) = kick_record_width(cursor, 0) {
        consume_width(cursor, width)?;
        // `for each time it was kicked with its {R} kicker` has no meaning:
        // one cost is paid at most once (CR 702.33f).
        cursor.enter("numeric.cast-payment.kick-qualifier");
        cursor.require(
            !word_is(cursor, 0, "with"),
            "the whole kick count (one kicker cost is paid at most once)",
        )?;
        return Ok(kick_count(None));
    }
    let width = additional_cost_record_width(cursor, 0);
    let width = cursor.require_value(
        width,
        "`SUBJECT was kicked` or `its KEYWORD cost was paid` (squad)",
    )?;
    consume_width(cursor, width)?;
    Ok(additional_cost_payment_count())
}

/// The tail after `was kicked` that makes it a counted condition: `twice`,
/// `N times`, or `with its COST kicker`.
fn kick_condition_tail_starts(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    word_is(cursor, offset, "twice")
        || (word_is(cursor, offset + 1, "times")
            && cursor
                .peek_ahead(offset)
                .is_some_and(|raw| parse_number_word(raw).is_some() || raw.parse::<i64>().is_ok()))
        || (word_is(cursor, offset, "with")
            && genitive_width(cursor, offset + 1).is_some()
            && cursor
                .peek_ahead(offset + 2)
                .is_some_and(|raw| raw.starts_with('{')))
}

/// Lexical lookahead: a counted kick condition or a repeatable additional
/// cost record (`it was kicked twice`, `this creature was kicked with its
/// {1}{G} kicker`, `its squad cost was paid`).
pub(in crate::oracle::canonical) fn cast_payment_condition_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    kick_record_width(cursor, 0).is_some_and(|width| kick_condition_tail_starts(cursor, width))
        || additional_cost_record_width(cursor, 0).is_some()
}

fn at_least(count: NumericExpression, minimum: i64) -> ConditionAtom {
    ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::Expression(count),
        operator: NumericComparisonOperator::GreaterThanOrEqual,
        right: ConditionNumber::Integer(minimum),
    })
}

/// Reads a counted kick condition or a repeatable additional cost record as
/// the shared comparison of the source's payment count.
pub(in crate::oracle::canonical) fn recognize_cast_payment_condition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.cast-payment.record");
    if let Some(width) = additional_cost_record_width(cursor, 0) {
        // `its squad cost was paid`: paid at least once (CR 702.157a).
        consume_width(cursor, width)?;
        return Ok(at_least(additional_cost_payment_count(), 1));
    }
    let width = kick_record_width(cursor, 0);
    let width = cursor.require_value(width, "`SUBJECT was kicked`")?;
    consume_width(cursor, width)?;
    cursor.enter("condition.cast-payment.kick-tail");
    if word_is(cursor, 0, "twice") {
        // CR 702.33f: a spell with two kicker costs, or a multikicker,
        // may be kicked more than once.
        cursor.consume("twice")?;
        return Ok(at_least(kick_count(None), 2));
    }
    if word_is(cursor, 0, "with") {
        // `with its {R} kicker`: the one kicker cost that was paid (CR
        // 702.33f), keyed by the printed cost the kicker reader preserves.
        cursor.consume("with")?;
        cursor.enter("condition.cast-payment.kicker-genitive");
        let genitive = genitive_width(cursor, 0);
        let genitive = cursor.require_value(genitive, "`its` naming the kicked source")?;
        consume_width(cursor, genitive)?;
        cursor.enter("condition.cast-payment.kicker-cost");
        let cost = recognize_mana_cost(cursor)?;
        cursor.require(
            cost.fixed_runtime_mana_value().is_ok(),
            "a fixed printed kicker cost",
        )?;
        cursor.enter("condition.cast-payment.kicker-noun");
        cursor.consume("kicker")?;
        return Ok(at_least(kick_count(Some(cost.as_oracle_cost())), 1));
    }
    cursor.enter("condition.cast-payment.kick-times");
    let count = cursor
        .peek()
        .and_then(|raw| raw.parse::<i64>().ok().or_else(|| parse_number_word(raw)))
        .filter(|count| *count > 0);
    let count = cursor.require_value(count, "`twice`, `N times` or `with its COST kicker`")?;
    consume_width(cursor, 1)?;
    cursor.consume("times")?;
    Ok(at_least(kick_count(None), count))
}

#[cfg(test)]
#[path = "cast_payment_record_tests.rs"]
mod tests;
