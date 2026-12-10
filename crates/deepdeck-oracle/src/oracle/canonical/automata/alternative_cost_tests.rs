use crate::oracle::syntax::recognize_entities;

use super::super::super::OracleTokenCursor;
use super::super::{NumericComparisonOperator, ObjectPredicate, controlled_permanent_count};
use super::*;

#[test]
fn conditional_free_cast_keeps_condition_and_zero_cost_independent() {
    let tokens = recognize_entities(
        "If you control a commander, you may cast this spell without paying its mana cost.",
    );
    let mut cursor = OracleTokenCursor::new("test.conditional-free-cast", &tokens);

    let envelope = recognize_conditional_free_cast_envelope(&mut cursor)
        .expect("conditional free cast parses");

    assert!(envelope.costs.costs.is_empty());
    assert!(envelope.costs.connectors.is_empty());
    let condition = envelope
        .condition
        .expect("controlled commander condition remains typed");
    let (predicate, operator, threshold, exclude_source) =
        controlled_permanent_count(&condition).expect("a controlled permanent count");
    assert_eq!(operator, NumericComparisonOperator::GreaterThanOrEqual);
    assert_eq!(threshold, 1);
    assert_eq!(*predicate, ObjectPredicate::IsCommander);
    assert!(!exclude_source);
    assert_eq!(cursor.position(), tokens.len());
}

fn exile_cost(
    text: &str,
) -> crate::oracle::canonical::MachineResult<ExileQualifiedCardFromHandCostNode> {
    let tokens = recognize_entities(text);
    let mut cursor = OracleTokenCursor::new("test.exile-card", &tokens);
    recognize_exile_qualified_card_from_hand_cost(&mut cursor)
}

#[test]
fn a_mana_value_x_exile_declares_x_from_the_exiled_card() {
    // Blazing Shoal.
    let pitch = exile_cost("exile a red card with mana value X from your hand")
        .expect("pitch with declared X parses");
    assert_eq!(pitch.count, 1);
    assert!(pitch.declares_x_from_mana_value);
    // Near-miss: a colored exile without `mana value X` declares nothing.
    let plain = exile_cost("exile a red card from your hand").expect("plain exile parses");
    assert!(!plain.declares_x_from_mana_value);
    // Sibling: a fixed quantity of cards (Allosaurus Rider).
    let two = exile_cost("exile two green cards from your hand").expect("two cards parse");
    assert_eq!(two.count, 2);
    assert!(!two.declares_x_from_mana_value);
    // Near-miss: X declared by several cards is ambiguous.
    exile_cost("exile two red cards with mana value X from your hand")
        .expect_err("X from several cards is refused");
}
