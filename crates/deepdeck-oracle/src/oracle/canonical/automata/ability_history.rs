//! The per-turn record of the resolving ability itself (CR 113.3, 602.1,
//! 603.1), read by the condition language and the numeric grammar.
//!
//! ```text
//! Ordinal   := "this" "is" "the" ORD ("or" ORD)* "time" Record
//!            | "it's" "the" ORD ("or" ORD)* "time"        (elided Record)
//! Threshold := "this" "ability" "has" ("been" "activated" | "resolved")
//!              THRESHOLD ("time" | "times") "this" "turn"
//! Count     := "the" "number" "of" "times" Record
//! ManaAdded := "you" ("haven't" | "have") | "you've"
//!              "added" "mana" "with" "this" "ability" "this" "turn"
//! Record    := "this" "ability" "has" ("resolved" | "been" "activated")
//!              "this" "turn"
//! Payment   := PaymentSubject ("was" | "were") ("spent" | "sacrificed" |
//!              "paid") "to" "activate" ("this" "ability" | "it")
//! PaymentSubject := "mana" "from" OBJECT-QUERY | "life"
//!                 | THRESHOLD OBJECT-QUERY
//! ```
//!
//! The payment of the resolving ability's activation cost (`mana from a
//! Treasure was spent to activate this ability`, `one or more permanents
//! were sacrificed to activate it`, `life was paid to activate it`, CR
//! 602.2b, 601.2h) is read completely and then stops at an explicit engine
//! gap: the engine keeps no per-activation record of the mana sources,
//! sacrificed permanents or life a cost was paid with.
//!
//! The count includes the current resolution (or activation), so `the
//! third time` is `count == 3`. A list of ordinals that starts at the first
//! one (`the first or second time`) is `count <= N`, which is exact because
//! the count of a resolving ability is at least one; any other list has no
//! single comparison and is refused. The elided form (`If it's the second
//! time, ...`) restores its record from an earlier sentence of the same
//! ability that states it; without one it is refused, never guessed.
use super::super::{MachineResult, OracleTokenCursor, parse_ordinal_word};
use super::{
    AbilityHistoryMeasure, ConditionAtom, ConditionComparison, ConditionNumber,
    ConditionPlayerSubject, NumericComparisonOperator, NumericExpression, NumericQuantity,
    recognize_count_threshold, recognize_object_query, threshold_comparison,
};
use crate::oracle::canonical::engine_gap::EngineGap;

fn word_is(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.replace('\u{2019}', "'").eq_ignore_ascii_case(expected))
}

fn consume_current(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    let raw = cursor
        .peek()
        .ok_or_else(|| cursor.fail("a token"))?
        .to_string();
    cursor.consume(&raw)
}

/// The record named at `offset` (`this ability has resolved|been activated
/// this turn`) and its width.
fn record_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<(AbilityHistoryMeasure, usize)> {
    if !(word_is(cursor, offset, "this")
        && word_is(cursor, offset + 1, "ability")
        && word_is(cursor, offset + 2, "has"))
    {
        return None;
    }
    if word_is(cursor, offset + 3, "resolved") {
        return Some((AbilityHistoryMeasure::ResolutionsThisTurn, 4));
    }
    (word_is(cursor, offset + 3, "been") && word_is(cursor, offset + 4, "activated"))
        .then_some((AbilityHistoryMeasure::ActivationsThisTurn, 5))
}

/// The width of `the ORD (or ORD)*` at `offset` when it is followed by
/// `time`, with the ordinals read.
fn ordinal_list_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<(Vec<i64>, usize)> {
    if !word_is(cursor, offset, "the") {
        return None;
    }
    let mut ordinals = Vec::new();
    let mut at = offset + 1;
    loop {
        let value = cursor.peek_ahead(at).and_then(parse_ordinal_word)?;
        ordinals.push(value);
        at += 1;
        if word_is(cursor, at, "or") {
            at += 1;
            continue;
        }
        break;
    }
    word_is(cursor, at, "time").then_some((ordinals, at + 1 - offset))
}

/// The words of the mana record after its subject (CR 106.4).
const MANA_ADDED_RECORD: [&str; 7] = ["added", "mana", "with", "this", "ability", "this", "turn"];

/// `you haven't|have added mana with this ability this turn`, `you've added
/// mana with this ability this turn` at `offset`: whether it is negated and
/// its width.
fn mana_added_record_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<(bool, usize)> {
    let (negated, subject) = if word_is(cursor, offset, "you've") {
        (false, 1)
    } else if !word_is(cursor, offset, "you") {
        return None;
    } else if word_is(cursor, offset + 1, "haven't") {
        (true, 2)
    } else if word_is(cursor, offset + 1, "have") {
        (false, 2)
    } else {
        return None;
    };
    MANA_ADDED_RECORD
        .iter()
        .enumerate()
        .all(|(index, word)| word_is(cursor, offset + subject + index, word))
        .then_some((negated, subject + MANA_ADDED_RECORD.len()))
}

/// Whether an earlier sentence of the same ability states the resolution
/// record an elided `it's the ORD time` restores.
fn earlier_resolution_record(cursor: &OracleTokenCursor<'_>) -> bool {
    let earlier = cursor.token_slice(0, cursor.position());
    earlier.windows(7).any(|window| {
        let words = ["time", "this", "ability", "has", "resolved", "this", "turn"];
        window
            .iter()
            .zip(words)
            .all(|(token, word)| token.raw.eq_ignore_ascii_case(word))
    })
}

/// Lexical lookahead for the three condition forms of this module.
pub(in crate::oracle::canonical) fn ability_history_condition_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    // `this is the ORD time RECORD`
    if word_is(cursor, 0, "this") && word_is(cursor, 1, "is") {
        return ordinal_list_at(cursor, 2)
            .is_some_and(|(_, width)| record_at(cursor, 2 + width).is_some());
    }
    // `it's the ORD time` (elided record)
    if word_is(cursor, 0, "it's") {
        return ordinal_list_at(cursor, 1).is_some_and(|(_, width)| {
            record_at(cursor, 1 + width).is_some() || earlier_resolution_record(cursor)
        });
    }
    // `you haven't added mana with this ability this turn`
    if mana_added_record_at(cursor, 0).is_some() {
        return true;
    }
    // `this ability has resolved|been activated THRESHOLD times this turn`
    record_at(cursor, 0).is_some()
}

/// `this is the ORD [or ORD] time RECORD`, `it's the ORD time`, or `this
/// ability has (been activated | resolved) THRESHOLD time(s) this turn`.
pub(in crate::oracle::canonical) fn recognize_ability_history_condition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.ability-history.subject");
    // The mana this ability's earlier resolutions added this turn (CR
    // 106.4): `haven't` is none, `have` at least once.
    if let Some((negated, width)) = mana_added_record_at(cursor, 0) {
        cursor.enter("condition.ability-history.mana-added");
        for _ in 0..width {
            consume_current(cursor)?;
        }
        let (operator, value) = if negated {
            (NumericComparisonOperator::Equal, 0)
        } else {
            (NumericComparisonOperator::GreaterThanOrEqual, 1)
        };
        return Ok(history_comparison(
            AbilityHistoryMeasure::ManaAddsThisTurn,
            operator,
            value,
        ));
    }
    if word_is(cursor, 0, "this") && word_is(cursor, 1, "is") {
        consume_current(cursor)?;
        consume_current(cursor)?;
        let (operator, value) = recognize_ordinal_time(cursor)?;
        let measure = recognize_record(cursor)?;
        return Ok(history_comparison(measure, operator, value));
    }
    if word_is(cursor, 0, "it's") {
        consume_current(cursor)?;
        let (operator, value) = recognize_ordinal_time(cursor)?;
        cursor.enter("condition.ability-history.elided-record");
        let measure = if record_at(cursor, 0).is_some() {
            recognize_record(cursor)?
        } else {
            cursor.require(
                earlier_resolution_record(cursor),
                "an earlier sentence of this ability that states `this ability has resolved this turn`",
            )?;
            AbilityHistoryMeasure::ResolutionsThisTurn
        };
        return Ok(history_comparison(measure, operator, value));
    }
    cursor.enter("condition.ability-history.record");
    let (measure, width) =
        record_at(cursor, 0).ok_or_else(|| cursor.fail("`this ability has resolved`"))?;
    for _ in 0..width {
        consume_current(cursor)?;
    }
    cursor.enter("condition.ability-history.threshold");
    let threshold = recognize_count_threshold(cursor, false)?;
    cursor.enter("condition.ability-history.times");
    cursor.require(
        word_is(cursor, 0, "time") || word_is(cursor, 0, "times"),
        "`time` or `times` after the threshold",
    )?;
    consume_current(cursor)?;
    cursor.enter("condition.ability-history.period");
    cursor.consume_phrase(&["this", "turn"])?;
    let (operator, value) = threshold_comparison(threshold);
    Ok(history_comparison(measure, operator, value))
}

/// `the ORD [or ORD]* time`: one comparison of the count.
fn recognize_ordinal_time(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(NumericComparisonOperator, i64)> {
    cursor.enter("condition.ability-history.ordinal");
    let (mut ordinals, width) =
        ordinal_list_at(cursor, 0).ok_or_else(|| cursor.fail("`the ORDINAL time`"))?;
    for _ in 0..width {
        consume_current(cursor)?;
    }
    cursor.require(
        ordinals.iter().all(|ordinal| *ordinal >= 1),
        "positive ordinals",
    )?;
    ordinals.sort_unstable();
    ordinals.dedup();
    if let [single] = ordinals.as_slice() {
        return Ok((NumericComparisonOperator::Equal, *single));
    }
    // The count of the resolving ability is at least one: `the first or
    // second time` is exactly `count <= 2`.
    cursor.enter("condition.ability-history.ordinal-list");
    let contiguous_from_first = ordinals
        .iter()
        .enumerate()
        .all(|(index, ordinal)| *ordinal == index as i64 + 1);
    cursor.require(
        contiguous_from_first,
        "a list of ordinals that starts at the first time and has no gap",
    )?;
    Ok((
        NumericComparisonOperator::LessThanOrEqual,
        *ordinals.last().expect("a list of two or more ordinals"),
    ))
}

/// `this ability has resolved|been activated this turn`.
fn recognize_record(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<AbilityHistoryMeasure> {
    cursor.enter("condition.ability-history.record");
    let (measure, width) = record_at(cursor, 0)
        .ok_or_else(|| cursor.fail("`this ability has resolved` or `has been activated`"))?;
    for _ in 0..width {
        consume_current(cursor)?;
    }
    cursor.enter("condition.ability-history.period");
    cursor.consume_phrase(&["this", "turn"])?;
    Ok(measure)
}

fn history_comparison(
    measure: AbilityHistoryMeasure,
    operator: NumericComparisonOperator,
    value: i64,
) -> ConditionAtom {
    ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::Expression(ability_history_expression(measure)),
        operator,
        right: ConditionNumber::Integer(value),
    })
}

/// The numeric quantity of one record.
pub(in crate::oracle::canonical) fn ability_history_expression(
    measure: AbilityHistoryMeasure,
) -> NumericExpression {
    NumericExpression::Quantity(Box::new(NumericQuantity::AbilityHistory(measure)))
}

/// Whether `expression` reads the resolving ability's own record, which
/// only an effect-program position (the ability's resolution) can evaluate.
pub(in crate::oracle::canonical) fn reads_ability_history(expression: &NumericExpression) -> bool {
    match expression {
        NumericExpression::Quantity(quantity) => {
            matches!(quantity.as_ref(), NumericQuantity::AbilityHistory(_))
        }
        NumericExpression::Add { left, right }
        | NumericExpression::Subtract { left, right }
        | NumericExpression::Multiply { left, right }
        | NumericExpression::Divide { left, right, .. } => {
            reads_ability_history(left) || reads_ability_history(right)
        }
        _ => false,
    }
}

/// Whether `expression` is a record of the ability that a triggered ability
/// being put on the stack already reads (`AbilityHistoryMeasure::
/// readable_as_trigger_guard`).
pub(in crate::oracle::canonical) fn reads_trigger_guard_ability_history(
    expression: &NumericExpression,
) -> bool {
    matches!(
        expression,
        NumericExpression::Quantity(quantity)
            if matches!(
                quantity.as_ref(),
                NumericQuantity::AbilityHistory(measure) if measure.readable_as_trigger_guard()
            )
    )
}

/// Lexical lookahead for `the number of times RECORD`.
pub(in crate::oracle::canonical) fn ability_history_count_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_is(cursor, 0, "the")
        && word_is(cursor, 1, "number")
        && word_is(cursor, 2, "of")
        && word_is(cursor, 3, "times")
        && record_at(cursor, 4).is_some()
}

/// `the number of times this ability has resolved this turn`.
pub(in crate::oracle::canonical) fn recognize_ability_history_count(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.ability-history.count");
    cursor.consume_phrase(&["the", "number", "of", "times"])?;
    let measure = recognize_record(cursor)?;
    Ok(ability_history_expression(measure))
}

/// What an activation-cost payment condition names as paid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActivationPaymentKind {
    ManaFromSource,
    Life,
    SacrificedObjects,
}

/// The offset of the passive payment verb (`was spent`, `were sacrificed`,
/// `was paid`) followed by `to activate`, within the clause.
fn activation_payment_verb_offset(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    (1..16)
        .take_while(|offset| {
            cursor
                .peek_ahead(offset - 1)
                .is_some_and(|raw| !matches!(raw, "," | "." | ";" | ":"))
        })
        .find(|offset| {
            (word_is(cursor, *offset, "was") || word_is(cursor, *offset, "were"))
                && (word_is(cursor, offset + 1, "spent")
                    || word_is(cursor, offset + 1, "sacrificed")
                    || word_is(cursor, offset + 1, "paid"))
                && word_is(cursor, offset + 2, "to")
                && word_is(cursor, offset + 3, "activate")
        })
}

/// The payment the subject at the cursor names, when the clause is an
/// activation-cost payment condition.
fn activation_payment_kind(cursor: &OracleTokenCursor<'_>) -> Option<ActivationPaymentKind> {
    let verb = activation_payment_verb_offset(cursor)?;
    let paid = cursor.peek_ahead(verb + 1)?.to_ascii_lowercase();
    if word_is(cursor, 0, "mana") && word_is(cursor, 1, "from") && paid == "spent" {
        return Some(ActivationPaymentKind::ManaFromSource);
    }
    if word_is(cursor, 0, "life") && verb == 1 && paid == "paid" {
        return Some(ActivationPaymentKind::Life);
    }
    (paid == "sacrificed").then_some(ActivationPaymentKind::SacrificedObjects)
}

pub(in crate::oracle::canonical) fn activation_payment_condition_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    activation_payment_kind(cursor).is_some()
}

/// Reads a complete activation-cost payment condition, then stops at the
/// engine gap: the runtime records no mana source, sacrificed permanent or
/// paid life per activation, so the condition is never approximated.
pub(in crate::oracle::canonical) fn recognize_activation_payment_condition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.activation-payment.subject");
    let kind = activation_payment_kind(cursor)
        .ok_or_else(|| cursor.fail("an activation-cost payment condition"))?;
    match kind {
        ActivationPaymentKind::ManaFromSource => {
            cursor.consume_phrase(&["mana", "from"])?;
            cursor.enter("condition.activation-payment.mana-source");
            // `mana from a Treasure`: the indefinite article heads the
            // source; the object query reads the noun phrase after it.
            if word_is(cursor, 0, "a") || word_is(cursor, 0, "an") {
                consume_current(cursor)?;
            }
            let query = recognize_object_query(cursor)?;
            cursor.require(
                query.controller.is_none() && !query.exclude_source,
                "a mana source without its own controller relation or `other`",
            )?;
        }
        ActivationPaymentKind::Life => cursor.consume("life")?,
        ActivationPaymentKind::SacrificedObjects => {
            cursor.enter("condition.activation-payment.sacrificed");
            let threshold = recognize_count_threshold(cursor, true)?;
            cursor.require(
                threshold.value >= 1,
                "a positive count of sacrificed objects",
            )?;
            let query = recognize_object_query(cursor)?;
            cursor.require(
                query.controller.is_none() && !query.exclude_source,
                "sacrificed objects without their own controller relation or `other`",
            )?;
        }
    }
    cursor.enter("condition.activation-payment.verb");
    if word_is(cursor, 0, "was") {
        cursor.consume("was")?;
    } else {
        cursor.consume("were")?;
    }
    consume_current(cursor)?;
    cursor.consume_phrase(&["to", "activate"])?;
    cursor.enter("condition.activation-payment.ability");
    if word_is(cursor, 0, "it") {
        cursor.consume("it")?;
    } else {
        cursor.consume_phrase(&["this", "ability"])?;
    }
    cursor.enter("condition.activation-payment.record");
    Err(cursor.engine_gap(
        EngineGap::EventHistoryState,
        match kind {
            ActivationPaymentKind::ManaFromSource => {
                "a record of the mana sources spent to activate the resolving ability (CR 601.2h, 602.2b)"
            }
            ActivationPaymentKind::Life => {
                "a record of the life paid to activate the resolving ability (CR 119.4, 602.2b)"
            }
            ActivationPaymentKind::SacrificedObjects => {
                "a record of the permanents sacrificed to activate the resolving ability (CR 701.21, 602.2b)"
            }
        },
    ))
}

#[cfg(test)]
#[path = "ability_history_tests.rs"]
mod tests;
