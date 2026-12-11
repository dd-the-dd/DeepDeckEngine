use super::*;
use crate::oracle::syntax::recognize_entities;

fn count(text: &str) -> MachineResult<NumericExpression> {
    let tokens = recognize_entities(text);
    let mut cursor = OracleTokenCursor::new("cast-payment-count-test", &tokens);
    assert!(cast_payment_count_starts(&cursor), "{text}: claimed");
    let count = recognize_cast_payment_count(&mut cursor)?;
    cursor.finish()?;
    Ok(count)
}

fn condition(text: &str) -> MachineResult<ConditionAtom> {
    let tokens = recognize_entities(text);
    let mut cursor = OracleTokenCursor::new("cast-payment-condition-test", &tokens);
    assert!(cast_payment_condition_starts(&cursor), "{text}: claimed");
    let atom = recognize_cast_payment_condition(&mut cursor)?;
    cursor.finish()?;
    Ok(atom)
}

fn kick_count(cost: Option<&str>) -> NumericExpression {
    NumericExpression::Quantity(Box::new(NumericQuantity::KickCount {
        cost: cost.map(str::to_string),
    }))
}

fn at_least(left: NumericExpression, minimum: i64) -> ConditionAtom {
    ConditionAtom::Compare(ConditionComparison {
        subject: ConditionPlayerSubject::Controller,
        left: ConditionNumber::Expression(left),
        operator: NumericComparisonOperator::GreaterThanOrEqual,
        right: ConditionNumber::Integer(minimum),
    })
}

/// One kick count for every subject naming the source (CR 702.33e): a
/// pronoun or `this NOUN`, singular or plural noun of `time`.
#[test]
fn every_source_subject_counts_the_same_kick_record() {
    for text in [
        "time it was kicked",
        "times this spell was kicked",
        "times this enchantment was kicked",
        "time he was kicked",
    ] {
        assert_eq!(count(text).expect(text), kick_count(None), "{text}");
    }
}

/// The squad cost (CR 702.157a) is the repeatable additional cost's count,
/// not a kick record.
#[test]
fn the_squad_cost_counts_the_repeated_additional_cost() {
    assert_eq!(
        count("time its squad cost was paid").expect("squad count"),
        NumericExpression::Quantity(Box::new(NumericQuantity::AdditionalCostPaymentCount))
    );
    assert_eq!(
        condition("its squad cost was paid").expect("squad condition"),
        at_least(
            NumericExpression::Quantity(Box::new(NumericQuantity::AdditionalCostPaymentCount)),
            1
        )
    );
}

/// `kicked twice`, `kicked N times` and `kicked with its COST kicker` are
/// comparisons of the one kick count (CR 702.33f), keyed by the printed
/// kicker cost when one is named.
#[test]
fn counted_kick_conditions_compare_the_shared_kick_count() {
    assert_eq!(
        condition("it was kicked twice").expect("twice"),
        at_least(kick_count(None), 2)
    );
    assert_eq!(
        condition("this spell was kicked three times").expect("three times"),
        at_least(kick_count(None), 3)
    );
    assert_eq!(
        condition("this creature was kicked with its {1}{G} kicker").expect("{1}{G}"),
        at_least(kick_count(Some("{1}{G}")), 1)
    );
    assert_eq!(
        condition("it was kicked with its {R} kicker").expect("{R}"),
        at_least(kick_count(Some("{R}")), 1)
    );
}

/// Near misses: a plain `was kicked` stays the cast-fact reader's; another
/// object (`that spell`) has no kick record here; an alternative-cost
/// keyword's `cost was paid` stays the cast-choice reader's; one kicker cost
/// is paid at most once, so it is not counted.
#[test]
fn other_records_and_subjects_are_not_claimed() {
    for text in [
        "it was kicked",
        "that spell was kicked twice",
        "its surge cost was paid",
    ] {
        let tokens = recognize_entities(text);
        let cursor = OracleTokenCursor::new("cast-payment-near-miss", &tokens);
        assert!(
            !cast_payment_condition_starts(&cursor) && !cast_payment_count_starts(&cursor),
            "{text}: not a payment record of the source"
        );
    }
    assert!(count("time it was kicked with its {R} kicker").is_err());
    // `that spell` is the cast event's spell (its kick record, CR 702.33d):
    // without a cast event binding it, the claimed count fails explicitly.
    let failure = count("time that spell was kicked").expect_err("no cast event");
    assert_eq!(failure.state, "numeric.cast-payment.event-spell");
}
