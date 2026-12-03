//! Protection keyword atom (CR 702.16a):
//!
//! ```text
//! Protection := "protection" "from" Quality (("," | ["," ] "and") "from" Quality)*
//! Quality    := "everything" | "each" "color" | "all" "colors"
//!             | "the" "color" "of" "your" "choice"        (resolution choice)
//!             | "the" "chosen" "color"                    (bound choice)
//!             | "each" "of" "its" "colors"                (the protected object's colors)
//!             | Color | CardTypePlural                    (a lone word)
//!             | ObjectPredicateAtom+                      (`Goblins`, `multicolored`,
//!                                                          `non-Spirit creatures`)
//! ```
//!
//! A quality is a typed characteristic of the quality's source, read from the
//! shared vocabulary and the shared object-predicate atoms, never a copied
//! phrase. The engine evaluates it against the source of damage, of a block,
//! of a target or of an attachment (CR 702.16b-e):
//!
//! - a lone color, `each color`, a plural card type and `everything` keep the
//!   established quality names;
//! - any other predicate is the shared object filter of the source
//!   (`subtypeContains`, `colorCountOf`, `not`, ...). Only characteristics a
//!   source carries are admitted: a domain noun (`spells`, `permanents`), a
//!   status, a counter or a relation is an explicit failure of this atom;
//! - `the chosen color` is the shared chosen-color predicate, bound by the
//!   card composition to its producing choice (a `choose a color`
//!   instruction of the same program, or the permanent's `As ... enters`
//!   choice). Without a producer the binding validation refuses the rule;
//! - `the color of your choice` is a choice made while a resolving grant
//!   resolves (CR 608.2d). It is carried as [`RESOLUTION_COLOR_CHOICE`]; only
//!   the resolving keyword-grant lowering turns it into the ordinary
//!   `chooseColor` step and the chosen-color predicate. Every other consumer
//!   leaves the marker, which the engine refuses explicitly;
//! - `each of its colors` relates the source to the protected object itself:
//!   the source shares a color with it ([`PROTECTED_OBJECT_COLORS`]).
use super::super::{MachineResult, OracleTokenCursor};
use super::{ObjectPredicate, object_predicate_atom_starts, recognize_object_predicate_atom};
use crate::oracle::characteristic_vocabulary::{
    AcceptedForms, CardColor, CardType, lookup_card_color, lookup_card_type, lookup_object_domain,
};
use serde_json::{Value, json};

/// The marker a `the color of your choice` quality lowers to outside a
/// resolving grant (CR 608.2d). It names no producer; the resolving grant
/// replaces it, and the engine refuses it anywhere else.
pub(in crate::oracle::canonical) const RESOLUTION_COLOR_CHOICE: &str = "resolutionColorChoice";

/// `each of its colors` (CR 702.16a, 105.2): a source that shares a color
/// with the protected object itself.
pub(in crate::oracle::canonical) const PROTECTED_OBJECT_COLORS: &str = "sharesColorWithProtected";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ProtectionQuality {
    Color(CardColor),
    /// `each color` / `all colors`: protection from every one of the five
    /// colors (CR 702.16a, 105.1).
    EachColor,
    CardType(CardType),
    Everything,
    /// A characteristic of the source read by the shared object-predicate
    /// atoms (`Goblins`, `multicolored`, `non-Spirit creatures`, `the chosen
    /// color`).
    Predicate(ObjectPredicate),
    /// `the color of your choice`: one color chosen as the grant resolves.
    ResolutionColorChoice,
    /// `each of its colors`: the colors of the protected object.
    ProtectedObjectColors,
}

const COLORS: [CardColor; 5] = [
    CardColor::White,
    CardColor::Blue,
    CardColor::Black,
    CardColor::Red,
    CardColor::Green,
];

pub(in crate::oracle::canonical) fn protection_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("protection"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("from"))
}

fn word_is(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

fn words_are(cursor: &OracleTokenCursor<'_>, words: &[&str]) -> bool {
    words
        .iter()
        .enumerate()
        .all(|(offset, word)| word_is(cursor, offset, word))
}

/// Whether the token at `offset` continues a characteristic run: another
/// object-predicate atom that is not an object-domain noun.
fn characteristic_continues(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    let mut trial = cursor.clone();
    trial.advance_to(trial.position() + offset).is_ok()
        && object_predicate_atom_starts(&trial, AcceptedForms::SingularOrPlural)
        && !trial
            .peek()
            .is_some_and(|raw| lookup_object_domain(raw, AcceptedForms::SingularOrPlural).is_some())
}

/// Whether a quality predicate names only characteristics its source
/// carries (CR 702.16a): types, subtypes, supertypes, colors, the number of
/// colors and the chosen color or creature type, composed with `non-`,
/// conjunction and disjunction.
fn source_characteristic(predicate: &ObjectPredicate) -> bool {
    match predicate {
        ObjectPredicate::CardType(_)
        | ObjectPredicate::Subtype(_)
        | ObjectPredicate::Color(_)
        | ObjectPredicate::ColorQuantity(_)
        | ObjectPredicate::Supertype(_)
        | ObjectPredicate::CharacteristicBatch(_)
        | ObjectPredicate::ChosenColor
        | ObjectPredicate::ChosenCreatureType => true,
        ObjectPredicate::Not(operand) => source_characteristic(operand),
        ObjectPredicate::Intersection(operands) | ObjectPredicate::Union(operands) => {
            !operands.is_empty() && operands.iter().all(source_characteristic)
        }
        _ => false,
    }
}

/// `ObjectPredicateAtom+` up to the end of the quality: a domain noun
/// (`spells`, `permanents`) is never read as a characteristic. When
/// `domain_follows` is set (a reminder restating the quality before its
/// noun), the run may stop before that noun.
fn recognize_characteristic_quality(
    cursor: &mut OracleTokenCursor<'_>,
    domain_follows: bool,
) -> MachineResult<ProtectionQuality> {
    cursor.enter("keyword.protection.quality.predicate");
    let mut atoms = Vec::new();
    loop {
        atoms.push(recognize_object_predicate_atom(
            cursor,
            AcceptedForms::SingularOrPlural,
        )?);
        if !characteristic_continues(cursor, 0) {
            break;
        }
    }
    cursor.enter("keyword.protection.quality.source-characteristic");
    let predicate = match atoms.len() {
        1 => atoms.remove(0),
        _ => ObjectPredicate::Intersection(atoms),
    };
    cursor.require(
        source_characteristic(&predicate),
        "a characteristic of the quality's source (a type, subtype, supertype, color or number of colors)",
    )?;
    if !domain_follows {
        cursor.require(
            !cursor.peek().is_some_and(|raw| {
                lookup_object_domain(raw, AcceptedForms::SingularOrPlural).is_some()
            }),
            "a quality without an object-domain noun (`spells`, `permanents`)",
        )?;
    }
    Ok(ProtectionQuality::Predicate(predicate))
}

fn recognize_quality(
    cursor: &mut OracleTokenCursor<'_>,
    domain_follows: bool,
) -> MachineResult<ProtectionQuality> {
    cursor.enter("keyword.protection.quality");
    if word_is(cursor, 0, "everything") {
        cursor.consume("everything")?;
        return Ok(ProtectionQuality::Everything);
    }
    if words_are(cursor, &["each", "color"]) {
        cursor.consume_phrase(&["each", "color"])?;
        return Ok(ProtectionQuality::EachColor);
    }
    if words_are(cursor, &["all", "colors"]) {
        cursor.consume_phrase(&["all", "colors"])?;
        return Ok(ProtectionQuality::EachColor);
    }
    if words_are(cursor, &["the", "color", "of", "your", "choice"]) {
        cursor.enter("keyword.protection.quality.resolution-choice");
        cursor.consume_phrase(&["the", "color", "of", "your", "choice"])?;
        return Ok(ProtectionQuality::ResolutionColorChoice);
    }
    if words_are(cursor, &["the", "chosen", "color"]) {
        cursor.enter("keyword.protection.quality.chosen");
        cursor.consume_phrase(&["the", "chosen", "color"])?;
        return Ok(ProtectionQuality::Predicate(ObjectPredicate::ChosenColor));
    }
    if words_are(cursor, &["each", "of", "its", "colors"]) {
        cursor.enter("keyword.protection.quality.protected-colors");
        cursor.consume_phrase(&["each", "of", "its", "colors"])?;
        return Ok(ProtectionQuality::ProtectedObjectColors);
    }
    let raw = cursor
        .peek()
        .ok_or_else(|| cursor.fail("a protection quality"))?;
    // A lone color word keeps its established quality name.
    if let Some(color) = lookup_card_color(raw)
        && !characteristic_continues(cursor, 1)
    {
        cursor.advance_to(cursor.position() + 1)?;
        return Ok(ProtectionQuality::Color(color));
    }
    // A lone card-type quality is printed in its plural form (`from artifacts`).
    if let Some(card_type) = lookup_card_type(raw, AcceptedForms::SingularOrPlural)
        .filter(|card_type| raw.eq_ignore_ascii_case(card_type.oracle_plural()))
        .filter(|card_type| *card_type != CardType::Kindred)
        && !characteristic_continues(cursor, 1)
    {
        cursor.advance_to(cursor.position() + 1)?;
        return Ok(ProtectionQuality::CardType(card_type));
    }
    if !characteristic_continues(cursor, 0) {
        return Err(cursor.fail(
            "a protection quality: a color, each color, everything, the chosen color, the color of your choice, each of its colors, or characteristics of a source",
        ));
    }
    recognize_characteristic_quality(cursor, domain_follows)
}

pub(in crate::oracle::canonical) fn recognize_protection_quality(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ProtectionQuality> {
    recognize_quality(cursor, false)
}

/// The same quality restated before the object noun of a reminder
/// (`can't be the target of monocolored spells`): the characteristic run
/// stops before that noun, which the reminder reads itself.
pub(in crate::oracle::canonical) fn recognize_protection_quality_before_noun(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ProtectionQuality> {
    recognize_quality(cursor, true)
}

/// Reads `protection from QUALITY [and from QUALITY]…`. A list separator that
/// is not followed by `from` belongs to the enclosing keyword list.
pub(in crate::oracle::canonical) fn recognize_protection_keyword(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Vec<ProtectionQuality>> {
    cursor.enter("keyword.protection.keyword");
    cursor.consume_phrase(&["protection", "from"])?;
    let mut qualities = vec![recognize_protection_quality(cursor)?];
    loop {
        cursor.enter("keyword.protection.separator");
        let width = if word_is(cursor, 0, "and") && word_is(cursor, 1, "from") {
            1
        } else if cursor.peek() == Some(",")
            && word_is(cursor, 1, "and")
            && word_is(cursor, 2, "from")
        {
            2
        } else if cursor.peek() == Some(",") && word_is(cursor, 1, "from") {
            1
        } else {
            break;
        };
        cursor.advance_to(cursor.position() + width)?;
        cursor.consume("from")?;
        qualities.push(recognize_protection_quality(cursor)?);
    }
    cursor.enter("keyword.protection.complete");
    cursor.require(
        qualities
            .iter()
            .enumerate()
            .all(|(index, quality)| !qualities[..index].contains(quality)),
        "distinct protection qualities",
    )?;
    Ok(qualities)
}

/// The engine's quality values: colors and `everything` by name, card types
/// by their singular IR name, `each color` expanded to the five colors, any
/// other characteristic as the shared object filter of the source.
pub(in crate::oracle::canonical) fn lower_protection_qualities(
    qualities: &[ProtectionQuality],
) -> Vec<Value> {
    let mut lowered: Vec<Value> = Vec::new();
    let mut push = |quality: Value| {
        if !lowered.contains(&quality) {
            lowered.push(quality);
        }
    };
    for quality in qualities {
        match quality {
            ProtectionQuality::Color(color) => push(json!(color.oracle_name())),
            ProtectionQuality::EachColor => COLORS
                .iter()
                .for_each(|color| push(json!(color.oracle_name()))),
            ProtectionQuality::CardType(card_type) => push(json!(card_type.ir_name())),
            ProtectionQuality::Everything => push(json!("everything")),
            ProtectionQuality::Predicate(predicate) => {
                push(super::super::lower_card_object_predicate(predicate))
            }
            ProtectionQuality::ResolutionColorChoice => {
                push(json!({ "kind": RESOLUTION_COLOR_CHOICE }))
            }
            ProtectionQuality::ProtectedObjectColors => {
                push(json!({ "kind": PROTECTED_OBJECT_COLORS }))
            }
        }
    }
    lowered
}

/// Whether a lowered value holds a `the color of your choice` marker.
pub(in crate::oracle::canonical) fn contains_resolution_color_choice(value: &Value) -> bool {
    if value["kind"].as_str() == Some(RESOLUTION_COLOR_CHOICE) {
        return true;
    }
    match value {
        Value::Object(values) => values.values().any(contains_resolution_color_choice),
        Value::Array(values) => values.iter().any(contains_resolution_color_choice),
        _ => false,
    }
}

/// Replaces every `the color of your choice` marker of a resolving grant
/// with the shared chosen-color predicate its `chooseColor` step produces
/// (CR 608.2d).
pub(in crate::oracle::canonical) fn bind_resolution_color_choice(value: &mut Value) {
    if value["kind"].as_str() == Some(RESOLUTION_COLOR_CHOICE) {
        *value = super::super::lower_card_object_predicate(&ObjectPredicate::ChosenColor);
        return;
    }
    match value {
        Value::Object(values) => values.values_mut().for_each(bind_resolution_color_choice),
        Value::Array(values) => values.iter_mut().for_each(bind_resolution_color_choice),
        _ => {}
    }
}

#[cfg(test)]
#[path = "protection_tests.rs"]
mod tests;
