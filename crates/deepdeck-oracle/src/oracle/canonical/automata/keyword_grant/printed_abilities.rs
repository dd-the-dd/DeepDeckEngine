//! The abilities printed below the granting ability on its own face, granted
//! to another object (CR 702.165a):
//!
//! ```text
//! PrintedAbilities := "the" [Exclusion] "abilities" "of" SOURCE "printed" "below" "this" "one"
//! Exclusion        := "non-" TEMPLATE-KEYWORD | "non" "-" TEMPLATE-KEYWORD
//! ```
//!
//! The item names abilities of the granting card, which the parser compiles
//! after this one. It is carried as one symbolic [`PRINTED_ABILITIES_BELOW_RULE`]
//! node, never as an executable rule: once every ability of the card is
//! compiled, the card composition replaces each grant of that node by one
//! ordinary grant per printed ability below (`resolve_printed_ability_grants`).
//! The excluded keyword is a keyword of the template catalog; its own
//! expansions printed below are not granted (CR 702.165a "non-backup").
use super::super::super::{MachineResult, OracleTokenCursor};
use super::super::{keyword_template_document, recognize_source_reference};
use super::QuotedAbilityNode;
use serde_json::json;

/// The kind of the symbolic node of [`recognize_printed_abilities_below`].
pub(in crate::oracle::canonical) const PRINTED_ABILITIES_BELOW_RULE: &str = "printedAbilitiesBelow";

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

/// Whether the item at the cursor is `the [non-KEYWORD] abilities of`.
/// Lexical lookahead only.
pub(super) fn printed_abilities_below_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    if !word_at(cursor, 0, "the") {
        return false;
    }
    (1..=4).any(|offset| word_at(cursor, offset, "abilities") && word_at(cursor, offset + 1, "of"))
}

/// The canonical id of the template keyword whose lexeme is `word`.
fn template_keyword_id(word: &str) -> Option<String> {
    keyword_template_document()
        .templates
        .iter()
        .find(|template| template.lexeme.eq_ignore_ascii_case(word))
        .map(|template| template.canonical_id.clone())
}

/// Reads the optional `non-KEYWORD` exclusion: one `non-backup` token or
/// the `non` `-` `backup` sequence.
fn recognize_exclusion(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<Option<String>> {
    cursor.enter("granted-printed-abilities.exclusion");
    if word_at(cursor, 0, "abilities") {
        return Ok(None);
    }
    let raw = cursor
        .peek()
        .ok_or_else(|| cursor.fail("`abilities` or a `non-KEYWORD` exclusion"))?
        .to_ascii_lowercase();
    let (word, width) = if let Some(word) = raw.strip_prefix("non-") {
        (word.to_string(), 1)
    } else if raw == "non" && cursor.peek_ahead(1) == Some("-") {
        let word = cursor
            .peek_ahead(2)
            .ok_or_else(|| cursor.fail("the keyword a `non-` exclusion names"))?
            .to_ascii_lowercase();
        (word, 3)
    } else {
        return Err(cursor.fail("`abilities` or a `non-KEYWORD` exclusion"));
    };
    let keyword = template_keyword_id(&word)
        .ok_or_else(|| cursor.fail("a template keyword of the catalog after `non-`"))?;
    for _ in 0..width {
        let raw = cursor.peek().unwrap_or_default().to_string();
        cursor.consume(&raw)?;
    }
    Ok(Some(keyword))
}

/// Reads the item and returns its symbolic node. The holder is the ability's
/// own source (`of this creature`); any other object fails explicitly.
pub(super) fn recognize_printed_abilities_below(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<QuotedAbilityNode> {
    cursor.enter("granted-printed-abilities.article");
    cursor.consume("the")?;
    let excluded = recognize_exclusion(cursor)?;
    cursor.enter("granted-printed-abilities.noun");
    cursor.consume_phrase(&["abilities", "of"])?;
    cursor.enter("granted-printed-abilities.holder");
    let names = cursor.source_names().to_vec();
    recognize_source_reference(cursor, &names, None)?;
    cursor.enter("granted-printed-abilities.position");
    cursor.consume_phrase(&["printed", "below", "this", "one"])?;
    let mut rule = json!({ "kind": PRINTED_ABILITIES_BELOW_RULE });
    if let Some(keyword) = excluded {
        rule["excludedKeyword"] = json!(keyword);
    }
    Ok(QuotedAbilityNode { rule })
}
