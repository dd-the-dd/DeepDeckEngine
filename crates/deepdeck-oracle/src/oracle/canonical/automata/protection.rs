//! Protection keyword atom (CR 702.16a):
//!
//! ```text
//! Protection := "protection" "from" Quality (("," | ["," ] "and") "from" Quality)*
//!             | "protection" "from" "colorless" "or" "from" "the" "color" "of" "your" "choice"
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
//! - `colorless or from the color of your choice` is one disjunctive
//!   resolution choice (CR 608.2d, 105.2c): the same choice among the five
//!   colors and colorless. `or from` joins only that pair: a disjunction of
//!   any other qualities is an explicit failure of the separator;
//! - `each of its colors` relates the source to the protected object itself:
//!   the source shares a color with it ([`PROTECTED_OBJECT_COLORS`]);
//! - `mana value N or greater` is the shared numeric property comparison of
//!   the source (CR 202.3), with a literal bound;
//! - on the protection keyword only, `spells that are one or more colors`,
//!   `instant spells` or `artifact permanents` is the shared object query:
//!   the source must be of that kind (CR 702.16b-e) and match the remaining
//!   characteristics ([`SOURCE_IN_DOMAIN`]). A controller, an exclusion or a
//!   non-characteristic relation is an explicit failure. `hexproof from`
//!   never reads a kind;
//! - on the protection keyword only, `the chosen player` is the player the
//!   permanent stored as it entered (CR 702.16k, [`CHOSEN_PLAYER`]): every
//!   object that player controls, whatever its characteristics.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    ObjectKind, ObjectPredicate, SelectorNumericProperty, numeric_property_starts_at,
    object_predicate_atom_starts, recognize_numeric_property_comparison_tail,
    recognize_object_predicate_atom, recognize_object_query, recognize_selector_numeric_property,
};
use crate::oracle::characteristic_vocabulary::{
    AcceptedForms, CardColor, CardType, ColorQuantity, ObjectDomain, lookup_card_color,
    lookup_card_type, lookup_object_domain,
};
use serde_json::{Value, json};

/// The marker a `the color of your choice` quality lowers to outside a
/// resolving grant (CR 608.2d). It names no producer; the resolving grant
/// replaces it, and the engine refuses it anywhere else.
pub(in crate::oracle::canonical) const RESOLUTION_COLOR_CHOICE: &str = "resolutionColorChoice";

/// `each of its colors` (CR 702.16a, 105.2): a source that shares a color
/// with the protected object itself.
pub(in crate::oracle::canonical) const PROTECTED_OBJECT_COLORS: &str = "sharesColorWithProtected";

/// A quality naming the kind of its source (`spells ...`, `permanents
/// ...`, CR 702.16a): the engine checks the kind where protection applies.
pub(in crate::oracle::canonical) const SOURCE_IN_DOMAIN: &str = "sourceInDomain";

/// `protection from the chosen player` (CR 702.16k): the objects controlled
/// by the player the permanent stored as it entered. Card composition binds
/// it to that choice (`entry_choice_binding.rs`).
pub(in crate::oracle::canonical) const CHOSEN_PLAYER: &str = "controlledByChosenPlayer";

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
    /// `colorless` is true for `colorless or from the color of your choice`,
    /// whose choice also offers colorless (CR 105.2c).
    ResolutionColorChoice {
        colorless: bool,
    },
    /// `each of its colors`: the colors of the protected object.
    ProtectedObjectColors,
    /// `the chosen player`: everything the stored player controls.
    ChosenPlayer,
    /// `spells that are one or more colors`: a source of one kind (`Spell`
    /// or `Permanent`) whose characteristics match the query predicate,
    /// which still holds its kind noun.
    SourceInDomain {
        kind: ObjectKind,
        predicate: ObjectPredicate,
    },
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
        // `mana value 3 or greater` (CR 202.3): a printed number of the
        // source, compared with a literal bound.
        ObjectPredicate::NumericComparison {
            left: SelectorNumericProperty::ManaValue,
            ..
        } => true,
        ObjectPredicate::Not(operand) => source_characteristic(operand),
        ObjectPredicate::Intersection(operands) | ObjectPredicate::Union(operands) => {
            !operands.is_empty() && operands.iter().all(source_characteristic)
        }
        _ => false,
    }
}

/// A source characteristic in which the kind noun `kind` may also appear
/// (`spells`, `instant or sorcery spells`). A negated kind is refused.
fn source_characteristic_of_kind(predicate: &ObjectPredicate, kind: ObjectKind) -> bool {
    match predicate {
        ObjectPredicate::ObjectKind(actual) => *actual == kind,
        ObjectPredicate::Intersection(operands) | ObjectPredicate::Union(operands) => {
            !operands.is_empty()
                && operands
                    .iter()
                    .all(|operand| source_characteristic_of_kind(operand, kind))
        }
        other => source_characteristic(other),
    }
}

/// Whether the quality at the cursor names a source kind: its predicate
/// atoms run into `spell(s)` or `permanent(s)`. Lexical lookahead only.
fn source_kind_quality_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let mut offset = 0;
    loop {
        let Some(raw) = cursor.peek_ahead(offset) else {
            return false;
        };
        if matches!(
            lookup_object_domain(raw, AcceptedForms::SingularOrPlural),
            Some(ObjectDomain::Spell | ObjectDomain::Permanent)
        ) {
            return true;
        }
        let mut trial = cursor.clone();
        let atom_or_connector = raw.eq_ignore_ascii_case("or")
            || raw.eq_ignore_ascii_case("and")
            || (trial.advance_to(trial.position() + offset).is_ok()
                && object_predicate_atom_starts(&trial, AcceptedForms::SingularOrPlural));
        if !atom_or_connector {
            return false;
        }
        offset += 1;
    }
}

/// `QUERY` of kind spell or permanent, read by the shared object query
/// (`spells that are one or more colors`). The query states no controller,
/// no exclusion and only characteristics of its source.
fn recognize_source_kind_quality(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ProtectionQuality> {
    cursor.enter("keyword.protection.quality.source-kind");
    let query = recognize_object_query(cursor)?;
    cursor.enter("keyword.protection.quality.source-kind.relations");
    cursor.require(
        query.controller.is_none() && !query.exclude_source,
        "a source kind without a controller or an exclusion",
    )?;
    let kind = [ObjectKind::Spell, ObjectKind::Permanent]
        .into_iter()
        .find(|kind| query.predicate.has_explicit_domain(*kind));
    let kind = cursor.require_value(kind, "spells or permanents as the source kind")?;
    cursor.enter("keyword.protection.quality.source-kind.characteristics");
    cursor.require(
        source_characteristic_of_kind(&query.predicate, kind),
        "characteristics of a source of that kind (a type, subtype, supertype, color, number of colors or mana value)",
    )?;
    Ok(ProtectionQuality::SourceInDomain {
        kind,
        predicate: query.predicate,
    })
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
        return Ok(ProtectionQuality::ResolutionColorChoice { colorless: false });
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
    if words_are(cursor, &["mana", "value"]) && numeric_property_starts_at(cursor, 0) {
        cursor.enter("keyword.protection.quality.mana-value");
        let property = recognize_selector_numeric_property(cursor)?;
        let predicate = recognize_numeric_property_comparison_tail(cursor, property)?;
        cursor.require(
            source_characteristic(&predicate),
            "a mana value compared with a number",
        )?;
        return Ok(ProtectionQuality::Predicate(predicate));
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

/// `each mana value other than N` (CR 702.16a, 202.3): every source whose
/// mana value is not N, a literal or the number the permanent stored as it
/// entered (CR 614.12).
fn recognize_other_mana_values(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ProtectionQuality> {
    cursor.enter("keyword.protection.quality.other-mana-values");
    cursor.consume_phrase(&["each", "mana", "value", "other", "than"])?;
    let excluded = if super::entry_player_number::entry_chosen_number_starts(cursor) {
        super::entry_player_number::recognize_entry_chosen_number(cursor)?
    } else {
        match super::recognize_numeric_atom(cursor)? {
            super::NumericAtom::Integer(value) => {
                super::NumericExpression::Atom(super::NumericAtom::Integer(value))
            }
            _ => return Err(cursor.fail("a number or `the chosen number`")),
        }
    };
    Ok(ProtectionQuality::Predicate(ObjectPredicate::Not(
        Box::new(ObjectPredicate::NumericComparison {
            left: SelectorNumericProperty::ManaValue,
            operator: super::NumericComparisonOperator::Equal,
            right: Box::new(excluded),
        }),
    )))
}

/// One quality of the protection keyword: a source kind (`spells that are
/// one or more colors`), else an ordinary quality.
fn recognize_protection_keyword_quality(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ProtectionQuality> {
    if source_kind_quality_starts(cursor) {
        return recognize_source_kind_quality(cursor);
    }
    if words_are(cursor, &["the", "chosen", "player"]) {
        cursor.enter("keyword.protection.quality.chosen-player");
        cursor.consume_phrase(&["the", "chosen", "player"])?;
        return Ok(ProtectionQuality::ChosenPlayer);
    }
    if words_are(cursor, &["each", "mana", "value", "other", "than"]) {
        return recognize_other_mana_values(cursor);
    }
    recognize_protection_quality(cursor)
}

/// Reads `protection from QUALITY [and from QUALITY]…`. A list separator that
/// is not followed by `from` belongs to the enclosing keyword list.
pub(in crate::oracle::canonical) fn recognize_protection_keyword(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Vec<ProtectionQuality>> {
    cursor.enter("keyword.protection.keyword");
    cursor.consume_phrase(&["protection", "from"])?;
    let mut qualities = vec![recognize_protection_keyword_quality(cursor)?];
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
        } else if word_is(cursor, 0, "or") && word_is(cursor, 1, "from") {
            // `colorless or from the color of your choice` (CR 608.2d,
            // 105.2c): one choice among colorless and the five colors.
            cursor.enter("keyword.protection.choice-disjunction");
            cursor.require(
                qualities
                    == [ProtectionQuality::Predicate(
                        ObjectPredicate::ColorQuantity(ColorQuantity::Colorless),
                    )],
                "`colorless` as the only quality before `or from the color of your choice`",
            )?;
            cursor.consume_phrase(&["or", "from"])?;
            let alternative = recognize_protection_quality(cursor)?;
            cursor.require(
                alternative == ProtectionQuality::ResolutionColorChoice { colorless: false },
                "`the color of your choice` after `colorless or from`",
            )?;
            qualities = vec![ProtectionQuality::ResolutionColorChoice { colorless: true }];
            break;
        } else {
            break;
        };
        cursor.advance_to(cursor.position() + width)?;
        cursor.consume("from")?;
        qualities.push(recognize_protection_keyword_quality(cursor)?);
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
            ProtectionQuality::ResolutionColorChoice { colorless: false } => {
                push(json!({ "kind": RESOLUTION_COLOR_CHOICE }))
            }
            ProtectionQuality::ResolutionColorChoice { colorless: true } => {
                push(json!({ "kind": RESOLUTION_COLOR_CHOICE, "colorless": true }))
            }
            ProtectionQuality::ProtectedObjectColors => {
                push(json!({ "kind": PROTECTED_OBJECT_COLORS }))
            }
            ProtectionQuality::ChosenPlayer => push(json!({
                "kind": CHOSEN_PLAYER,
                "decisionId": crate::oracle::contextual_binding::ENTRY_PLAYER_REFERENCE,
            })),
            ProtectionQuality::SourceInDomain { kind, predicate } => {
                let (domain, filter) = match kind {
                    ObjectKind::Spell => (
                        "spell",
                        super::super::lower_spell_object_predicate(predicate),
                    ),
                    _ => (
                        "permanent",
                        Some(super::super::lower_permanent_object_predicate(predicate))
                            .filter(|value| !value.is_null()),
                    ),
                };
                let mut quality = json!({ "kind": SOURCE_IN_DOMAIN, "domain": domain });
                if let Some(filter) = filter {
                    quality["where"] = filter;
                }
                push(quality)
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

/// Whether a lowered value holds a `colorless or from the color of your
/// choice` marker: its resolution choice also offers colorless.
pub(in crate::oracle::canonical) fn resolution_color_choice_offers_colorless(
    value: &Value,
) -> bool {
    if value["kind"].as_str() == Some(RESOLUTION_COLOR_CHOICE) {
        return value["colorless"] == json!(true);
    }
    match value {
        Value::Object(values) => values
            .values()
            .any(resolution_color_choice_offers_colorless),
        Value::Array(values) => values.iter().any(resolution_color_choice_offers_colorless),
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
