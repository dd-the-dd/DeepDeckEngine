//! `unspent [COLOR] mana you have` (CR 106.4): the mana in the ability
//! controller's mana pool, of every type or of one, as a counted unit of the
//! shared counting introducers (`for each unspent green mana you have`).
use super::super::{MachineResult, OracleTokenCursor};
use super::{NumericExpression, NumericQuantity};
use crate::oracle::characteristic_vocabulary::{CardColor, lookup_card_color};

/// The mana type a word names: a color or colorless (CR 106.1b).
fn mana_type(raw: &str) -> Option<&'static str> {
    lookup_card_color(raw)
        .map(CardColor::ir_symbol)
        .or_else(|| raw.eq_ignore_ascii_case("colorless").then_some("C"))
}

/// Lexical lookahead for the counted unit.
pub(in crate::oracle::canonical) fn unspent_mana_count_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    word(0, "unspent")
        && (word(1, "mana")
            || word(2, "mana") && cursor.peek_ahead(1).and_then(mana_type).is_some())
}

pub(in crate::oracle::canonical) fn recognize_unspent_mana_count(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    let symbol = recognize_unspent_mana_pool(cursor)?;
    cursor.enter("numeric.unspent-mana.holder");
    cursor.consume_phrase(&["you", "have"])?;
    Ok(NumericExpression::Quantity(Box::new(
        NumericQuantity::UnspentMana { symbol },
    )))
}

/// `unspent [COLOR] mana`: the counted mana, without its holder, and the
/// one mana type it is limited to.
pub(in crate::oracle::canonical) fn recognize_unspent_mana_pool(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<&'static str>> {
    cursor.enter("numeric.unspent-mana.head");
    cursor.consume("unspent")?;
    let symbol = cursor.peek().and_then(mana_type);
    if symbol.is_some() {
        cursor.enter("numeric.unspent-mana.type");
        cursor.advance_to(cursor.position() + 1)?;
    }
    cursor.enter("numeric.unspent-mana.noun");
    cursor.consume("mana")?;
    Ok(symbol)
}

#[cfg(test)]
#[path = "unspent_mana_count_tests.rs"]
mod tests;
