//! `The token has ABILITIES.` / `Those tokens have "QUOTED".` at the start
//! of a sentence (CR 111.4): the sentence states characteristics of the
//! tokens the sentence just closed created, the same abilities a `with`
//! list in the description would state. It is not a temporary grant: the
//! abilities are part of the created tokens' own characteristics.
//!
//! ```text
//! Amendment := ("the" | "that") "token" "has" GrantedAbilityList
//!            | ("the" | "those") "tokens" "have" GrantedAbilityList
//! ```
//!
//! The shared granted-ability list reads the keywords and quoted abilities
//! with the token's type line and given name, exactly as the description's
//! own `with` list. A singular subject names exactly one created token; a
//! copy or a predefined token, or a creation in any other position, fails
//! explicitly.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    LocalEffectNode, NumericAtom, NumericExpression, amended_creation_body, effect_creates_tokens,
    recognize_effect_owned_granted_ability_list, with_quoted_ability_holder_name,
};

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

/// The amendment's subject and verb: whether it is singular.
fn amendment_subject_at(cursor: &OracleTokenCursor<'_>) -> Option<bool> {
    let singular = (word_at(cursor, 0, "the") || word_at(cursor, 0, "that"))
        && word_at(cursor, 1, "token")
        && word_at(cursor, 2, "has");
    let plural = (word_at(cursor, 0, "the") || word_at(cursor, 0, "those"))
        && word_at(cursor, 1, "tokens")
        && word_at(cursor, 2, "have");
    if singular {
        Some(true)
    } else {
        plural.then_some(false)
    }
}

/// Lexical claim: the subject and its agreeing `has|have` after a sentence
/// whose last action creates tokens.
pub(in crate::oracle::canonical) fn token_characteristic_amendment_starts(
    cursor: &OracleTokenCursor<'_>,
    antecedent: Option<&LocalEffectNode>,
) -> bool {
    effect_creates_tokens(antecedent) && amendment_subject_at(cursor).is_some()
}

/// Reads the amendment and adds its keywords and quoted abilities to the
/// creation it amends. The enclosing sequence consumes a final period; a
/// quoted ability ending with its own period closes the sentence itself.
pub(in crate::oracle::canonical) fn recognize_token_characteristic_amendment(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<&mut LocalEffectNode>,
) -> MachineResult<()> {
    cursor.enter("sequence.token-characteristic-amendment.antecedent");
    let singular = amendment_subject_at(cursor)
        .ok_or_else(|| cursor.fail("`the token has` or `the tokens have`"))?;
    let body = amended_creation_body(antecedent)
        .ok_or_else(|| cursor.fail("a token creation in the preceding sentence"))?;
    let template = body
        .described()
        .cloned()
        .ok_or_else(|| cursor.fail("a token creation with a written description"))?;
    cursor.require(
        !singular || body.quantity == NumericExpression::Atom(NumericAtom::Integer(1)),
        "a singular subject naming exactly one created token",
    )?;
    cursor.advance_to(cursor.position() + 3)?;
    cursor.enter("sequence.token-characteristic-amendment.abilities");
    let type_line = template.granted_type_line();
    let list = with_quoted_ability_holder_name(body.name.as_deref(), || {
        recognize_effect_owned_granted_ability_list(cursor, &type_line)
    })?;
    cursor.enter("sequence.token-characteristic-amendment.end");
    cursor.require(
        matches!(cursor.peek(), None | Some(".")) || super::quoted_sentence_just_closed(cursor),
        "the end of the token characteristic sentence",
    )?;
    body.keywords.extend(list.keywords);
    body.abilities.extend(list.abilities);
    Ok(())
}
