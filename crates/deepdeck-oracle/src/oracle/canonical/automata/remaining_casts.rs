//! `PLAYER can cast only N more SPELLS LIFETIME` (CR 101.2, 611.2a): a cast
//! quota of a resolving effect, counted from its resolution.
//!
//! ```text
//! RemainingCasts := "can" "cast" "only" N ("more" | "additional") SPELLS
//! ```
//!
//! The player subject and the lifetime belong to the temporary-rule frame
//! (`player_permission.rs`); this child reads only the predicate. A quota per
//! turn (`can't cast more than N spells each turn`) is the static frame's.
use super::super::{MachineResult, OracleTokenCursor};
use super::{NumericAtom, SpellCastQueryNode, recognize_numeric_atom};

/// The spells a player can still cast once the effect has resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct RemainingCastsNode {
    pub maximum: i64,
    pub spells: SpellCastQueryNode,
}

/// `can cast only` at the cursor. Pure lookahead.
pub(in crate::oracle::canonical) fn remaining_casts_predicate_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    ["can", "cast", "only"]
        .iter()
        .enumerate()
        .all(|(offset, word)| {
            cursor
                .peek_ahead(offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
}

pub(in crate::oracle::canonical) fn recognize_remaining_casts_predicate(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<RemainingCastsNode> {
    cursor.enter("temporary-rule.remaining-casts.action");
    cursor.consume_phrase(&["can", "cast", "only"])?;
    cursor.enter("temporary-rule.remaining-casts.maximum");
    let maximum = match recognize_numeric_atom(cursor)? {
        NumericAtom::Integer(value) if value > 0 && i32::try_from(value).is_ok() => value,
        _ => return Err(cursor.fail("a positive literal number of remaining casts")),
    };
    cursor.enter("temporary-rule.remaining-casts.origin");
    let origin = cursor
        .peek()
        .filter(|raw| raw.eq_ignore_ascii_case("more") || raw.eq_ignore_ascii_case("additional"))
        .ok_or_else(|| cursor.fail("`more` or `additional`: the casts after this effect"))?
        .to_owned();
    cursor.consume(&origin)?;
    cursor.enter("temporary-rule.remaining-casts.spells");
    let spells = super::recognize_spell_cast_collection(cursor)?;
    cursor.require(
        spells.caster.is_none(),
        "an unqualified spell collection; the subject is its caster",
    )?;
    Ok(RemainingCastsNode { maximum, spells })
}

#[cfg(test)]
#[path = "remaining_casts_tests.rs"]
mod tests;
