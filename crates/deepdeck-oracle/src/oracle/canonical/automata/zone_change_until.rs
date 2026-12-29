use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

use super::super::{MachineResult, OracleTokenCursor};
use super::{LocalObjectReference, ZoneChangeUntilNode, recognize_source_reference};

/// Whether the cursor stands on `until SOURCE ...` rather than a turn-bounded
/// duration (`until end of turn`, `until your next turn`, `until the end of
/// ...`), which other readers own.
pub(in crate::oracle::canonical) fn zone_change_until_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("until"))
        && !cursor.peek_ahead(1).is_some_and(|raw| {
            ["end", "your", "the"]
                .iter()
                .any(|turn_word| raw.eq_ignore_ascii_case(turn_word))
        })
}

/// `an opponent becomes the monarch` at the cursor. Lexical lookahead only.
fn opponent_becomes_monarch_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    ["an", "opponent", "becomes", "the", "monarch"]
        .iter()
        .enumerate()
        .all(|(offset, word)| {
            cursor
                .peek_ahead(offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
}

/// Reads the event that ends a one-shot `until` zone change (CR 610.3):
/// `until SOURCE leaves the battlefield` or `until an opponent becomes the
/// monarch`. The source child is the shared current-object reference; the
/// parent owns the exile it modifies.
pub(in crate::oracle::canonical) fn recognize_zone_change_until(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<ZoneChangeUntilNode> {
    cursor.enter("zone-change.until.boundary");
    cursor.consume("until")?;
    if opponent_becomes_monarch_starts(cursor) {
        cursor.enter("zone-change.until.monarch");
        cursor.consume_phrase(&["an", "opponent", "becomes", "the", "monarch"])?;
        return Ok(ZoneChangeUntilNode::OpponentBecomesMonarch);
    }
    cursor.enter("zone-change.until.source");
    // `until it leaves the battlefield` (older templating): the exiled
    // objects are in exile and never leave the battlefield, so the only
    // object `it` can name is the current source (CR 610.3a).
    let source = if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("it"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("leaves"))
    {
        cursor.consume("it")?;
        LocalObjectReference::SourceSelf
    } else {
        recognize_source_reference(cursor, name_links, name_failure)?
    };
    cursor.require(
        source == LocalObjectReference::SourceSelf,
        "the current source object",
    )?;
    cursor.enter("zone-change.until.event");
    cursor.consume("leaves")?;
    cursor.enter("zone-change.until.zone");
    cursor.consume_phrase(&["the", "battlefield"])?;
    Ok(ZoneChangeUntilNode::SourceLeavesBattlefield)
}

#[cfg(test)]
#[path = "zone_change_until_tests.rs"]
mod tests;
