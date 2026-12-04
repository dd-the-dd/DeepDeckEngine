use super::super::{MachineResult, OracleTokenCursor, parse_number_word};
use super::LoyaltyCostNode;

/// Recognizes the signed loyalty payment prefix of a planeswalker ability.
/// The following colon and effect body remain owned by the activated-ability
/// envelope.
pub(in crate::oracle::canonical) fn recognize_loyalty_cost(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<LoyaltyCostNode> {
    cursor.enter("cost.loyalty.sign-or-magnitude");
    let sign = match cursor.peek() {
        Some("+") => {
            cursor.consume("+")?;
            1
        }
        Some("-" | "−") => {
            let raw = cursor.peek().expect("matched sign").to_string();
            cursor.consume(&raw)?;
            -1
        }
        _ => 1,
    };

    cursor.enter("cost.loyalty.magnitude");
    let token_index = cursor.position();
    let token = cursor
        .peek_token()
        .cloned()
        .ok_or_else(|| cursor.fail("a literal loyalty magnitude"))?;
    if token.raw == "X" {
        // CR 107.3a, 602.2b: `-X` removes the number of loyalty counters the
        // activating player announces. A gained variable loyalty has no
        // printed form and no announcement bound, so it fails here.
        cursor.enter("cost.loyalty.variable");
        cursor.require(sign < 0, "`-X` (a variable loyalty cost removes counters)")?;
        cursor.advance_to(token_index + 1)?;
        cursor.enter("cost.loyalty.complete");
        return Ok(LoyaltyCostNode::MinusX);
    }
    let magnitude = parse_number_word(&token.raw)
        .filter(|value| *value >= 0)
        .ok_or_else(|| cursor.fail("a nonnegative literal loyalty magnitude"))?;
    cursor.advance_to(token_index + 1)?;
    cursor.enter("cost.loyalty.complete");
    Ok(LoyaltyCostNode::Literal(sign * magnitude))
}

#[cfg(test)]
#[path = "loyalty_tests.rs"]
mod tests;
