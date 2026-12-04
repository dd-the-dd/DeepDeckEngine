use crate::oracle::syntax::recognize_entities;

use super::super::LoyaltyCostNode;
use super::{OracleTokenCursor, recognize_loyalty_cost};

#[test]
fn positive_negative_and_zero_loyalty_costs_share_one_machine() {
    for (text, expected) in [("+2", 2), ("\u{2212}3", -3), ("-7", -7), ("0", 0)] {
        let tokens = recognize_entities(text);
        let mut cursor = OracleTokenCursor::new("loyalty-cost-test", &tokens);

        assert_eq!(
            recognize_loyalty_cost(&mut cursor).expect("literal loyalty cost parses"),
            LoyaltyCostNode::Literal(expected)
        );
        assert_eq!(cursor.position(), tokens.len());
    }
}

#[test]
fn minus_x_loyalty_is_the_announced_variable_and_plus_x_fails() {
    let tokens = recognize_entities("\u{2212}X");
    let mut cursor = OracleTokenCursor::new("loyalty-cost-test", &tokens);
    assert_eq!(
        recognize_loyalty_cost(&mut cursor).expect("`-X` is the announced loyalty cost"),
        LoyaltyCostNode::MinusX
    );
    assert_eq!(cursor.position(), tokens.len());

    let tokens = recognize_entities("+X");
    let mut cursor = OracleTokenCursor::new("loyalty-cost-test", &tokens);
    let failure =
        recognize_loyalty_cost(&mut cursor).expect_err("a gained variable loyalty is unsupported");
    assert_eq!(failure.state, "cost.loyalty.variable");
}
