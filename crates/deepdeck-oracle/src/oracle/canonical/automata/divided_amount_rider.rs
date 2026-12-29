//! `If X is 6 or more, SOURCE deals twice X damage divided as you choose
//! among them instead.` after a divided damage instruction of the announced
//! `X`. The sentence adds no action and declares no target: it replaces the
//! amount that is divided (CR 608.2c).
//!
//! ```text
//! Rider := "If" "X" "is" N "or" ("more" | "greater") ","
//!          SOURCE "deals" AMOUNT "damage" "divided" "as" "you" "choose"
//!          "among" "them" "instead"
//! ```
//!
//! The shares are announced with the targets (CR 601.2d), after the value of
//! X (CR 601.2b), and never change afterwards. Only a threshold on that
//! announced X therefore has one answer for the announcement and the
//! resolution; every other condition stays refused.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    DamageDivision, DamageRecipientNode, LocalEffectNode, NumericAtom, NumericExpression,
    PermanentOperandNode, recognize_damage_division, recognize_numeric_atom,
    recognize_numeric_expression, recognize_source_reference,
};
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

/// The amount divided instead of the written one when the announced X is at
/// least `threshold`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct DividedAmountReplacement {
    pub threshold: i64,
    pub amount: NumericExpression,
}

fn words_at(cursor: &OracleTokenCursor<'_>, offset: usize, words: &[&str]) -> bool {
    words.iter().enumerate().all(|(index, word)| {
        cursor
            .peek_ahead(offset + index)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
    })
}

/// Whether the sentence at the cursor starts with a threshold on X and ends
/// by dividing damage `among them instead`. Lexical lookahead only.
pub(in crate::oracle::canonical) fn divided_amount_rider_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    if !words_at(cursor, 0, &["if", "x", "is"]) {
        return false;
    }
    let mut divided = false;
    let mut offset = 3;
    while let Some(raw) = cursor.peek_ahead(offset) {
        if raw == "." {
            return false;
        }
        divided |= words_at(cursor, offset, &["damage", "divided"]);
        if words_at(cursor, offset, &["among", "them", "instead", "."]) {
            return divided;
        }
        offset += 1;
    }
    false
}

/// Reads the rider up to its final period, which the enclosing sequence
/// consumes, and records the replacing amount on the damage it amends.
pub(in crate::oracle::canonical) fn recognize_divided_amount_rider(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<&mut LocalEffectNode>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<()> {
    cursor.enter("sequence.divided-amount-rider.antecedent");
    let Some(LocalEffectNode::DealDamage(damage)) = antecedent else {
        return Err(cursor.fail("a divided damage instruction in the preceding sentence"));
    };
    let written_x = damage.amount == NumericExpression::Atom(NumericAtom::VariableX);
    let DamageRecipientNode::Divided(divided) = &mut damage.recipient else {
        return Err(cursor.fail("a divided damage instruction in the preceding sentence"));
    };
    cursor.require(
        written_x && divided.division == DamageDivision::Chosen && divided.replacement.is_none(),
        "X damage divided as you choose for the replaced amount",
    )?;
    cursor.enter("sequence.divided-amount-rider.threshold");
    cursor.consume_phrase(&["if", "x", "is"])?;
    let NumericAtom::Integer(threshold) = recognize_numeric_atom(cursor)? else {
        return Err(cursor.fail("a literal threshold on X"));
    };
    cursor.consume("or")?;
    let direction = if words_at(cursor, 0, &["greater"]) {
        "greater"
    } else {
        "more"
    };
    cursor.consume(direction)?;
    cursor.consume(",")?;
    cursor.enter("sequence.divided-amount-rider.source");
    if words_at(cursor, 0, &["it"]) {
        cursor.consume("it")?;
    } else {
        let source = recognize_source_reference(cursor, name_links, name_failure)?;
        cursor.require(
            damage.source == PermanentOperandNode::Reference(source),
            "the source of the replaced damage",
        )?;
    }
    cursor.enter("sequence.divided-amount-rider.amount");
    cursor.consume("deals")?;
    let amount = recognize_numeric_expression(cursor, None)?;
    cursor.consume("damage")?;
    let division = recognize_damage_division(cursor)?;
    cursor.require(
        division == DamageDivision::Chosen,
        "the replaced division `as you choose`",
    )?;
    cursor.enter("sequence.divided-amount-rider.targets");
    cursor.consume_phrase(&["among", "them", "instead"])?;
    divided.replacement = Some(DividedAmountReplacement { threshold, amount });
    Ok(())
}

#[cfg(test)]
#[path = "divided_amount_rider_tests.rs"]
mod tests;
