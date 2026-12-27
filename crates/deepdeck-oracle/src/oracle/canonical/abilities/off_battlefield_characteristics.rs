//! `As long as NAME isn't on the battlefield, it's a P/T TYPES in addition to
//! its other types.` (CR 604.3, 113.6b): a characteristic-defining ability
//! of the card itself that functions only outside the battlefield.
//!
//! ```text
//! Ability   := "As" "long" "as" Source ("isn't" | "is" "not") "on" "the"
//!              "battlefield" "," ("it's" | "it" "is") Complement "."
//! Complement:= the shared static-copula complement (`become_types.rs`): an
//!              optional literal power/toughness, subtypes and card types,
//!              retained with `in addition to its other types` (CR 205.1b)
//! ```
//!
//! Only the card's own types, subtypes, power and toughness are defined: a
//! colour, a supertype, an ability or a replacing type change has no
//! off-battlefield primitive and is refused. The ability changes only its
//! own card (`off_battlefield_characteristics.rs` in the engine).
use super::super::*;
use crate::oracle::syntax::AbilityInput;

fn word(tokens: &[crate::oracle::model::RecognizedEntity], index: usize, expected: &str) -> bool {
    tokens
        .get(index)
        .is_some_and(|token| token.raw.eq_ignore_ascii_case(expected))
}

/// Lexical claim: `As long as ... isn't on the battlefield, it's|it is`.
pub(in crate::oracle::canonical) fn claims_off_battlefield_characteristics(
    input: &AbilityInput<'_>,
) -> bool {
    let tokens = input.tokens;
    if !(word(tokens, 0, "as") && word(tokens, 1, "long") && word(tokens, 2, "as")) {
        return false;
    }
    tokens.windows(5).any(|window| {
        (window[0].raw.eq_ignore_ascii_case("isn't")
            || window[0].raw.eq_ignore_ascii_case("isn\u{2019}t"))
            && window[1].raw.eq_ignore_ascii_case("on")
            && window[2].raw.eq_ignore_ascii_case("the")
            && window[3].raw.eq_ignore_ascii_case("battlefield")
            && window[4].raw == ","
    })
}

pub(in crate::oracle::canonical) fn parse_off_battlefield_characteristics(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("off-battlefield-characteristics", input.tokens);
    cursor.enter("off-battlefield-characteristics.condition");
    cursor.consume_phrase(&["as", "long", "as"])?;
    let source = recognize_source_reference(
        &mut cursor,
        input.name_links,
        input.name_resolution_failure,
    )?;
    cursor.require(
        source == LocalObjectReference::SourceSelf,
        "the card itself as the object outside the battlefield",
    )?;
    cursor.enter("off-battlefield-characteristics.negation");
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("isn't") || raw == "isn\u{2019}t")
    {
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
    } else {
        cursor.consume_phrase(&["is", "not"])?;
    }
    cursor.consume_phrase(&["on", "the", "battlefield", ","])?;
    cursor.enter("off-battlefield-characteristics.copula");
    if cursor.peek().is_some_and(|raw| {
        raw.eq_ignore_ascii_case("it's") || raw.eq_ignore_ascii_case("it\u{2019}s")
    }) {
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
    } else {
        cursor.consume_phrase(&["it", "is"])?;
    }
    let change =
        recognize_characteristic_copula_complement(&mut cursor, TypeChangeNumber::Singular)?;
    cursor.enter("off-battlefield-characteristics.complement");
    cursor.require(
        change.retention == TypeChangeRetention::InAdditionToOtherTypes,
        "`in addition to its other types`: the card keeps its printed types (CR 205.1b)",
    )?;
    cursor.require(
        change.colors.is_none()
            && change.supertypes.is_empty()
            && change.chosen_subtype.is_none()
            && change.copy_of.is_none()
            && change.copy_exceptions.is_none()
            && change.copy_name.is_none()
            && change.characteristics == BecomeCharacteristicsNode::default()
            && (!change.card_types.is_empty() || !change.subtypes.is_empty()),
        "types, subtypes and a power/toughness of the card itself, without colours or abilities",
    )?;
    let literal = |expression: &NumericExpression| match expression {
        NumericExpression::Atom(NumericAtom::Integer(value)) => Some(*value),
        _ => None,
    };
    let stats = match change.power_toughness.as_ref() {
        None => None,
        Some(stats) => Some(
            literal(&stats.power)
                .zip(literal(&stats.toughness))
                .ok_or_else(|| cursor.fail("a printed power and toughness (`1/1`)"))?,
        ),
    };
    cursor.enter("off-battlefield-characteristics.end");
    cursor.consume(".")?;
    cursor.require(cursor.peek().is_none(), "the end of the ability")?;
    let mut rule = json!({
        "kind": "characteristicsOutsideBattlefield",
        "source": self_ref(),
        "cardTypes": change
            .card_types
            .iter()
            .map(|card_type| card_type.ir_name())
            .collect::<Vec<_>>(),
        "subtypes": change
            .subtypes
            .iter()
            .map(|subtype| subtype.ir_name())
            .collect::<Vec<_>>(),
    });
    if let Some((power, toughness)) = stats {
        rule["power"] = json!(power);
        rule["toughness"] = json!(toughness);
    }
    Ok(draft(
        rule,
        &[
            "Resolve the card itself through the shared source-reference automaton",
            "Read the complement with the shared static-copula characteristic grammar",
            "Lower to one characteristic-defining rule of the card outside the battlefield (CR 604.3)",
        ],
    ))
}
