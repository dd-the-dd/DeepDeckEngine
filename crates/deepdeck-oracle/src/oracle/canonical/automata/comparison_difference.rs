//! `the difference` (CR 107.1): the amount by which the comparison of the
//! nearest preceding condition of the same ability holds.
//!
//! ```text
//! Difference := "the" "difference"
//! Antecedent := "if" "you" "have" ("fewer" | "less" | "more") "than" N MEASURE ","
//! ```
//!
//! The antecedent is the one comparison the nearest preceding `if` of the
//! same token stream states, re-read with the shared condition atom
//! grammar: a measure of the ability's controller against a stated number
//! (`if you have fewer than seven cards in hand, draw cards equal to the
//! difference`). Because the difference is read where that condition holds,
//! its sign is the comparison's: `fewer than N` is `N - measure`, `more
//! than N` is `measure - N`, and a strict comparison of two expressions
//! (`if the amount of mana spent to cast it was less than its mana value`)
//! is `B - A` or `A - B`. A measure of another player or of an opponent
//! aggregate, a threshold stated without `than` (`N or fewer`), or no
//! preceding condition is refused; the difference is never guessed.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    CastFact, CastFactNode, ConditionAtom, ConditionComparison, ConditionContext, ConditionNumber,
    ConditionPlayerSubject, ConditionScope, EventHistoryCountNode, EventHistoryNode,
    ManaSpentAmount, NumericComparisonOperator, NumericExpression, NumericObjectProperty,
    NumericQuantity, ObjectKind, ObjectPredicate, SelectorNumericProperty,
    recognize_condition_atom,
};

fn word_is(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

/// Lexical lookahead for a bare `the difference` (not `the difference
/// between ...`, which names its own operands).
pub(in crate::oracle::canonical) fn comparison_difference_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_is(cursor, 0, "the")
        && word_is(cursor, 1, "difference")
        && !word_is(cursor, 2, "between")
        && !word_is(cursor, 2, "in")
}

const NO_ANTECEDENT: &str = "a preceding condition of this ability comparing a measure of yours with a number stated after `than`";

/// The one reader of the nearest preceding condition of the same ability
/// (`if CONDITION,` before the cursor): the token index of its `if`, its
/// closing comma, and the condition re-read with the shared atom grammar
/// (CR 603.4, 608.2c). The condition is read in the frame the ability's
/// event binds (its event object, its cast spell) and with the ability's
/// name links, never against the program's later antecedents. `None` when
/// no `if ... ,` precedes the cursor or the clause is not one complete
/// condition atom of a state (an outcome `If you do` is no such atom).
fn nearest_preceding_condition(
    cursor: &OracleTokenCursor<'_>,
) -> Option<(usize, usize, ConditionAtom)> {
    let earlier = cursor.token_slice(0, cursor.position());
    let start = earlier
        .iter()
        .rposition(|token| token.raw.eq_ignore_ascii_case("if"))?;
    let end = earlier[start..]
        .iter()
        .position(|token| token.raw == ",")
        .map(|offset| start + offset)?;
    let mut reader = OracleTokenCursor::new("preceding-condition", &earlier[..end]);
    if let Some(environment) = cursor.binding_environment() {
        // Only the frame the event binds: the condition precedes every
        // action of the program it gates.
        let frame = super::BindingEnvironment {
            frame: environment.frame.clone(),
            ..super::BindingEnvironment::default()
        };
        reader.replace_binding_environment(Some(std::sync::Arc::new(frame)));
    }
    if !cursor.source_names().is_empty() {
        reader.replace_source_names(Some(std::sync::Arc::from(cursor.source_names().to_vec())));
    }
    reader.set_event_numeric_binding(cursor.event_numeric_binding());
    let context = ConditionContext::standalone(ConditionScope::TriggerGuard, &[], None, false);
    reader.advance_to(start + 1).ok()?;
    let atom = recognize_condition_atom(&mut reader, &context).ok()?;
    (reader.position() == end).then_some((start, end, atom))
}

/// Reads `the difference` and resolves it against the nearest preceding
/// condition of the same ability.
pub(in crate::oracle::canonical) fn recognize_comparison_difference(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.difference.reference");
    cursor.consume_phrase(&["the", "difference"])?;
    cursor.enter("numeric.difference.antecedent");
    let (start, end, atom) =
        cursor.require_value(nearest_preceding_condition(cursor), NO_ANTECEDENT)?;
    let stated_than = cursor
        .token_slice(start, end)
        .iter()
        .any(|token| token.raw.eq_ignore_ascii_case("than"));
    cursor.require(stated_than, NO_ANTECEDENT)?;
    cursor.enter("numeric.difference.comparison");
    let ConditionAtom::Compare(ConditionComparison {
        subject,
        left,
        operator,
        right,
    }) = atom
    else {
        return Err(cursor.fail(NO_ANTECEDENT));
    };
    let measured = cursor.require_value(comparison_operand(&subject, &left), NO_ANTECEDENT)?;
    match (operator, &right) {
        // `fewer than N` is read as `at most N - 1`: the difference is
        // `N - measure`.
        (NumericComparisonOperator::LessThanOrEqual, ConditionNumber::Integer(value)) => Ok(
            NumericExpression::subtract(NumericExpression::from(value + 1), measured),
        ),
        // `more than N` is read as `at least N + 1`: the difference is
        // `measure - N`.
        (NumericComparisonOperator::GreaterThanOrEqual, ConditionNumber::Integer(value)) => Ok(
            NumericExpression::subtract(measured, NumericExpression::from(value - 1)),
        ),
        // `less than B` with a strict operator: `B - A` (`if the amount of
        // mana spent to cast it was less than its mana value`).
        (NumericComparisonOperator::LessThan, _) => Ok(NumericExpression::subtract(
            cursor.require_value(comparison_operand(&subject, &right), NO_ANTECEDENT)?,
            measured,
        )),
        // `greater than B`: `A - B`.
        (NumericComparisonOperator::GreaterThan, _) => Ok(NumericExpression::subtract(
            measured,
            cursor.require_value(comparison_operand(&subject, &right), NO_ANTECEDENT)?,
        )),
        _ => Err(cursor.fail(NO_ANTECEDENT)),
    }
}

/// One operand of a preceding comparison as the numeric expression the
/// difference reads again: a stated number, a measure of the ability's
/// controller, or an expression of the shared grammar. A measure of
/// another player subject or an aggregate over opponents has no single
/// value here and is `None`.
fn comparison_operand(
    subject: &ConditionPlayerSubject,
    number: &ConditionNumber,
) -> Option<NumericExpression> {
    match number {
        ConditionNumber::Integer(value) => Some(NumericExpression::from(*value)),
        ConditionNumber::Expression(expression) => Some(expression.clone()),
        ConditionNumber::ControllerMeasure(measure) => Some(NumericExpression::Quantity(Box::new(
            NumericQuantity::ControllerMeasure(measure.clone()),
        ))),
        ConditionNumber::Player(measure) if *subject == ConditionPlayerSubject::Controller => {
            Some(NumericExpression::Quantity(Box::new(
                NumericQuantity::ControllerMeasure(measure.clone()),
            )))
        }
        ConditionNumber::Player(_)
        | ConditionNumber::GreatestOpponent(_)
        | ConditionNumber::LeastOpponent(_)
        | ConditionNumber::ActionResultObjects(_)
        | ConditionNumber::CreatedTokens => None,
    }
}

/// The quantity a preposed threshold condition measured (`if one or more
/// creatures died this turn, you gain that much life`, `if you control five
/// or more Deserts, create that many ...`, `If eight or more mana was spent
/// to cast that spell, ... that much damage`): the measure the nearest
/// preceding `if N or more MEASURE,` of the same sentence compares with a
/// positive minimum (CR 603.4, 608.2c). The anaphor names that measure, not
/// the threshold; it is evaluated again as the ability resolves, when an
/// intervening `if` is checked again and must still hold. Any other
/// preceding condition (an outcome, an upper bound, a comparison of two
/// measures, a measure of another player) names no quantity and is `None`.
pub(in crate::oracle::canonical) fn preposed_threshold_quantity(
    cursor: &OracleTokenCursor<'_>,
) -> Option<NumericExpression> {
    let (_, end, atom) = nearest_preceding_condition(cursor)?;
    // The anaphor is read in the clause the condition governs: no sentence
    // ends between the condition and the reader.
    let governed = !cursor
        .token_slice(end, cursor.position())
        .iter()
        .any(|token| token.raw == "." || token.raw == ";");
    if !governed {
        return None;
    }
    threshold_measure(&atom)
}

/// The measure a threshold atom compares with a positive minimum (`N or
/// more`, `N or greater`).
fn threshold_measure(atom: &ConditionAtom) -> Option<NumericExpression> {
    let minimum = |operator: NumericComparisonOperator, value: i64| {
        operator == NumericComparisonOperator::GreaterThanOrEqual && value >= 1
    };
    match atom {
        ConditionAtom::Compare(ConditionComparison {
            subject,
            left,
            operator,
            right: ConditionNumber::Integer(value),
        }) if minimum(*operator, *value) => match (subject, left) {
            (ConditionPlayerSubject::Controller, ConditionNumber::Player(measure))
            | (_, ConditionNumber::ControllerMeasure(measure)) => {
                Some(NumericExpression::Quantity(Box::new(
                    NumericQuantity::ControllerMeasure(measure.clone()),
                )))
            }
            (_, ConditionNumber::Expression(expression)) => Some(expression.clone()),
            _ => None,
        },
        ConditionAtom::EventHistory(EventHistoryNode {
            pattern,
            scope,
            aggregate,
            operator,
            threshold,
        }) if minimum(*operator, *threshold) => Some(NumericExpression::EventHistoryCount(
            Box::new(EventHistoryCountNode {
                pattern: pattern.clone(),
                scope: *scope,
                aggregate: *aggregate,
            }),
        )),
        ConditionAtom::CastFact(CastFactNode {
            spell,
            fact:
                CastFact::ManaSpent {
                    amount: ManaSpentAmount::Total { operator, value },
                    negated: false,
                },
        }) if minimum(*operator, *value) => Some(NumericExpression::Quantity(Box::new(
            NumericQuantity::ManaSpentToCast {
                spell: *spell,
                symbol: None,
                produced_by: None,
            },
        ))),
        _ => None,
    }
}

/// Lexical lookahead for `the difference between`.
pub(in crate::oracle::canonical) fn difference_between_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_is(cursor, 0, "the") && word_is(cursor, 1, "difference") && word_is(cursor, 2, "between")
}

/// A bare property word after `and` (`its power and toughness`): the right
/// operand restates the left operand's object with another property.
fn elliptic_property(cursor: &OracleTokenCursor<'_>) -> Option<(usize, SelectorNumericProperty)> {
    if word_is(cursor, 0, "power") {
        Some((1, SelectorNumericProperty::Power))
    } else if word_is(cursor, 0, "toughness") {
        Some((1, SelectorNumericProperty::Toughness))
    } else if word_is(cursor, 0, "mana") && word_is(cursor, 1, "value") {
        Some((2, SelectorNumericProperty::ManaValue))
    } else {
        None
    }
}

/// The same one-object property read with another property: the object of
/// `left` is kept, only the property changes. Any other operand has no
/// object to restate and is `None`.
fn restate_property(
    left: &NumericExpression,
    property: SelectorNumericProperty,
) -> Option<NumericExpression> {
    Some(match left {
        NumericExpression::BoundObjectProperty { object, .. } => {
            NumericExpression::BoundObjectProperty {
                object: *object,
                property,
            }
        }
        NumericExpression::QualifiedTargetProperty {
            object,
            required_nominal,
            ..
        } => NumericExpression::QualifiedTargetProperty {
            object: *object,
            required_nominal: required_nominal.clone(),
            property,
        },
        NumericExpression::PowerOf(object) | NumericExpression::ManaValueOf(object) => {
            match property {
                SelectorNumericProperty::Power => NumericExpression::PowerOf(*object),
                SelectorNumericProperty::ManaValue => NumericExpression::ManaValueOf(*object),
                // The typed toughness of a declared object keeps the
                // permanent nominal the bare primary gives it.
                SelectorNumericProperty::Toughness => NumericExpression::QualifiedTargetProperty {
                    object: *object,
                    required_nominal: ObjectPredicate::ObjectKind(ObjectKind::Permanent),
                    property,
                },
            }
        }
        NumericExpression::ObjectProperty { object, .. } => NumericExpression::ObjectProperty {
            object: *object,
            property: match property {
                SelectorNumericProperty::Power => NumericObjectProperty::Power,
                SelectorNumericProperty::Toughness => NumericObjectProperty::Toughness,
                SelectorNumericProperty::ManaValue => return None,
            },
        },
        _ => return None,
    })
}

/// `the difference between A and B` (CR 107.1): the absolute value of `A -
/// B`, read by the enclosing arithmetic grammar's operand reader. `POSSESSOR
/// power and toughness` restates the left operand's object with the second
/// property (`the difference between its power and toughness`).
pub(in crate::oracle::canonical) fn recognize_difference_between(
    cursor: &mut OracleTokenCursor<'_>,
    mut read_operand: impl FnMut(&mut OracleTokenCursor<'_>) -> MachineResult<NumericExpression>,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.difference-between.reference");
    cursor.consume_phrase(&["the", "difference", "between"])?;
    cursor.enter("numeric.difference-between.left");
    let left = read_operand(cursor)?;
    cursor.enter("numeric.difference-between.connector");
    cursor.consume("and")?;
    cursor.enter("numeric.difference-between.right");
    let right = match elliptic_property(cursor) {
        Some((width, property)) => {
            let restated = cursor.require_value(
                restate_property(&left, property),
                "a left operand naming one object whose other property `and` restates",
            )?;
            for _ in 0..width {
                let raw = cursor.peek().unwrap_or_default().to_owned();
                cursor.consume(&raw)?;
            }
            restated
        }
        None => read_operand(cursor)?,
    };
    Ok(NumericExpression::Quantity(Box::new(
        NumericQuantity::Difference(left, right),
    )))
}

#[cfg(test)]
#[path = "comparison_difference_tests.rs"]
mod tests;
