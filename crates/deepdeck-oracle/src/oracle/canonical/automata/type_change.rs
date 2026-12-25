//! Shared type-change characteristics (CR 205.1a/b, 205.4, 305.7; layer 4 per
//! CR 613.1d):
//!
//! ```text
//! TypeChange := Supertype
//!             | "every" "basic" "land" "type" Retention?
//!             | ["a" | "an"] Subtype* CardType* Retention?
//! Retention  := "in" "addition" "to" ("its" | "their") "other" ["land" | "creature"] "types"
//! ```
//!
//! The same child serves every copula or verb parent (`is`, `are`, `becomes`).
//! The parent owns the subject, its grammatical number, the duration and the
//! lowering; this child only returns typed characteristics. A bare change
//! without the retention clause replaces the subtypes of its class (CR
//! 205.1b, 305.7); that meaning is carried as data, never re-inferred.
use crate::oracle::characteristic_vocabulary::{
    AcceptedForms, BasicLandSubtype, lookup_basic_land_subtype, lookup_creature_subtype_tokens,
    lookup_noncreature_subtype_forms, lookup_permanent_card_type, lookup_supertype,
    noncreature_subtype_implies_permanent,
};

use super::super::{MachineResult, OracleTokenCursor};
use super::{CardSupertype, CreatureSubtype, ObjectCardType, TypeChangeRetention};

/// Grammatical number of the subject that owns the copula. A singular
/// subject takes an article and singular nouns; a plural subject takes bare
/// plural nouns (prenominal subtypes such as `Forest lands` stay singular).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum TypeChangeNumber {
    Singular,
    Plural,
}

/// One subtype named by a type change, typed by its subtype class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum TypeChangeSubtype {
    Creature(CreatureSubtype),
    BasicLand(BasicLandSubtype),
    /// Any other subtype of a permanent card type from the versioned CR
    /// 205.3 snapshot (`Cave`, `Desert`, `Vehicle`, `Equipment`), by its IR
    /// name (CR 205.3d). Only a consumer whose primitive adds an arbitrary
    /// subtype admits it; the others refuse it explicitly.
    OtherPermanent(&'static str),
}

impl TypeChangeSubtype {
    pub(in crate::oracle::canonical) const fn ir_name(self) -> &'static str {
        match self {
            Self::Creature(subtype) => subtype.ir_name(),
            Self::BasicLand(subtype) => subtype.ir_name(),
            Self::OtherPermanent(subtype) => subtype,
        }
    }

    /// Whether every subtype has a class-specific primitive (creature and
    /// basic land types); an [`Self::OtherPermanent`] subtype has only the
    /// additive copy-exception primitive.
    pub(in crate::oracle::canonical) fn all_classified(subtypes: &[Self]) -> bool {
        subtypes
            .iter()
            .all(|subtype| !matches!(subtype, Self::OtherPermanent(_)))
    }
}

/// The subtype class named by `its other land types` (CR 205.3i/m).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum RetainedTypeClass {
    AllTypes,
    LandTypes,
    CreatureTypes,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct TypeChangeCharacteristicsNode {
    pub supertypes: Vec<CardSupertype>,
    pub subtypes: Vec<TypeChangeSubtype>,
    pub card_types: Vec<ObjectCardType>,
    /// `every basic land type` (CR 305.6 lists the five basic land types).
    pub all_basic_land_types: bool,
    /// `every nonbasic land type` (CR 205.3i: every land type that is not
    /// one of the five basic land types).
    pub all_nonbasic_land_types: bool,
    pub retention: TypeChangeRetention,
}

impl TypeChangeCharacteristicsNode {
    /// A nominal change names at least one type noun, not only an adjective.
    pub(in crate::oracle::canonical) fn is_nominal(&self) -> bool {
        !self.subtypes.is_empty()
            || !self.card_types.is_empty()
            || self.all_basic_land_types
            || self.all_nonbasic_land_types
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TypeChangeState {
    Start,
    EveryBasicLandType,
    Supertype,
    Types,
    Retention,
    Complete,
}

pub(in crate::oracle::canonical) fn type_change_characteristics_start(
    cursor: &OracleTokenCursor<'_>,
    number: TypeChangeNumber,
) -> bool {
    let Some(first) = cursor.peek() else {
        return false;
    };
    let lowered = first.to_ascii_lowercase();
    match lowered.as_str() {
        "every" => cursor.peek_ahead(1).is_some_and(|raw| {
            raw.eq_ignore_ascii_case("basic") || raw.eq_ignore_ascii_case("nonbasic")
        }),
        "a" | "an" => number == TypeChangeNumber::Singular,
        _ => {
            lookup_supertype(first, AcceptedForms::SingularOnly).is_some()
                || type_word_at(cursor, 0, forms_for(number)).is_some()
        }
    }
}

const fn forms_for(number: TypeChangeNumber) -> AcceptedForms {
    match number {
        TypeChangeNumber::Singular => AcceptedForms::SingularOnly,
        TypeChangeNumber::Plural => AcceptedForms::SingularOrPlural,
    }
}

enum TypeWord {
    Subtype(TypeChangeSubtype, usize),
    CardType(ObjectCardType),
}

fn type_word_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
    forms: AcceptedForms,
) -> Option<TypeWord> {
    let first = cursor.peek_ahead(offset)?;
    if let Some(subtype) = lookup_basic_land_subtype(first, forms) {
        return Some(TypeWord::Subtype(TypeChangeSubtype::BasicLand(subtype), 1));
    }
    if let Some(card_type) = lookup_permanent_card_type(first, forms) {
        return Some(TypeWord::CardType(card_type));
    }
    if let Some((subtype, width)) =
        lookup_creature_subtype_tokens(first, cursor.peek_ahead(offset + 1), forms)
    {
        return Some(TypeWord::Subtype(
            TypeChangeSubtype::Creature(subtype),
            width,
        ));
    }
    // CR 205.3d: a land, artifact, enchantment, planeswalker or battle
    // subtype, printed capitalized (`a Cave`, `a Vehicle artifact`).
    lookup_noncreature_subtype_forms(first, forms)
        .filter(|subtype| noncreature_subtype_implies_permanent(subtype))
        .map(|subtype| TypeWord::Subtype(TypeChangeSubtype::OtherPermanent(subtype), 1))
}

pub(in crate::oracle::canonical) fn recognize_type_change_characteristics(
    cursor: &mut OracleTokenCursor<'_>,
    number: TypeChangeNumber,
) -> MachineResult<TypeChangeCharacteristicsNode> {
    let forms = forms_for(number);
    let mut state = TypeChangeState::Start;
    let mut node = TypeChangeCharacteristicsNode {
        supertypes: Vec::new(),
        subtypes: Vec::new(),
        card_types: Vec::new(),
        all_basic_land_types: false,
        all_nonbasic_land_types: false,
        retention: TypeChangeRetention::ReplacesSameClass,
    };
    loop {
        state = match state {
            TypeChangeState::Start => {
                cursor.enter("type-change.start");
                let first = cursor
                    .peek()
                    .map(str::to_ascii_lowercase)
                    .ok_or_else(|| cursor.fail("a type-change characteristic"))?;
                match first.as_str() {
                    "every" => TypeChangeState::EveryBasicLandType,
                    "a" | "an" => {
                        cursor.require(
                            number == TypeChangeNumber::Singular,
                            "an article only after a singular subject",
                        )?;
                        cursor.consume(&first)?;
                        TypeChangeState::Types
                    }
                    _ if lookup_supertype(&first, AcceptedForms::SingularOnly).is_some() => {
                        TypeChangeState::Supertype
                    }
                    _ => {
                        cursor.require(
                            number == TypeChangeNumber::Plural,
                            "`a` or `an` before the types of a singular subject",
                        )?;
                        TypeChangeState::Types
                    }
                }
            }
            TypeChangeState::EveryBasicLandType => {
                cursor.enter("type-change.every-basic-land-type");
                cursor.consume("every")?;
                // `every basic land type` (CR 305.6) or `every nonbasic
                // land type` (CR 205.3i): the whole family, never a list.
                if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("nonbasic"))
                {
                    cursor.consume("nonbasic")?;
                    node.all_nonbasic_land_types = true;
                } else {
                    cursor.consume("basic")?;
                    node.all_basic_land_types = true;
                }
                cursor.consume_phrase(&["land", "type"])?;
                TypeChangeState::Retention
            }
            TypeChangeState::Supertype => {
                cursor.enter("type-change.supertype");
                let raw = cursor.peek().expect("checked supertype").to_string();
                let supertype = lookup_supertype(&raw, AcceptedForms::SingularOnly)
                    .ok_or_else(|| cursor.fail("a registered supertype"))?;
                cursor.consume(&raw)?;
                node.supertypes.push(supertype);
                TypeChangeState::Retention
            }
            TypeChangeState::Types => {
                cursor.enter("type-change.types");
                while let Some(word) = type_word_at(cursor, 0, forms) {
                    match word {
                        TypeWord::Subtype(subtype, width) => {
                            // Subtypes precede the card types they modify.
                            cursor.require(
                                node.card_types.is_empty(),
                                "subtypes before the card types they modify",
                            )?;
                            if matches!(subtype, TypeChangeSubtype::Creature(_)) {
                                cursor.require(
                                    cursor
                                        .token_slice(cursor.position(), cursor.position() + width)
                                        .iter()
                                        .all(|token| token.token_type == "subtypeWord"),
                                    "lexical subtypeWord evidence from CR 205.3m",
                                )?;
                            }
                            cursor
                                .require(!node.subtypes.contains(&subtype), "distinct subtypes")?;
                            node.subtypes.push(subtype);
                            cursor.advance_to(cursor.position() + width)?;
                        }
                        TypeWord::CardType(card_type) => {
                            cursor.require(
                                !node.card_types.contains(&card_type),
                                "distinct card types",
                            )?;
                            node.card_types.push(card_type);
                            cursor.advance_to(cursor.position() + 1)?;
                        }
                    }
                }
                cursor.require(
                    node.is_nominal(),
                    "a registered subtype or permanent card type",
                )?;
                TypeChangeState::Retention
            }
            TypeChangeState::Retention => {
                cursor.enter("type-change.retention");
                if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("in"))
                {
                    cursor.consume_phrase(&["in", "addition", "to"])?;
                    cursor.enter("type-change.retention.possessive");
                    let possessive = match number {
                        TypeChangeNumber::Singular => "its",
                        TypeChangeNumber::Plural => "their",
                    };
                    cursor.consume(possessive)?;
                    cursor.consume("other")?;
                    cursor.enter("type-change.retention.class");
                    let class = match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
                        Some("land") => {
                            cursor.consume("land")?;
                            RetainedTypeClass::LandTypes
                        }
                        Some("creature") => {
                            cursor.consume("creature")?;
                            RetainedTypeClass::CreatureTypes
                        }
                        _ => RetainedTypeClass::AllTypes,
                    };
                    cursor.consume("types")?;
                    cursor.require(
                        retained_class_matches(&node, class),
                        "a retained type class that contains every added type",
                    )?;
                    node.retention = TypeChangeRetention::InAdditionToOtherTypes;
                }
                TypeChangeState::Complete
            }
            TypeChangeState::Complete => {
                cursor.enter("type-change.complete");
                return Ok(node);
            }
        };
    }
}

/// Whether a type noun of this number starts `offset` tokens ahead. A verb
/// parent uses it to see that its complement is a type change.
pub(in crate::oracle::canonical) fn type_change_noun_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
    number: TypeChangeNumber,
) -> bool {
    type_word_at(cursor, offset, forms_for(number)).is_some()
}

/// The type nouns of a change whose parent has already read its own article
/// and prenominal characteristics (`becomes a 4/4 red Dragon creature`). It
/// is the `Types` state of [`recognize_type_change_characteristics`] alone:
/// the parent owns the retention clauses that may follow a `with` list.
pub(in crate::oracle::canonical) fn recognize_type_change_nouns(
    cursor: &mut OracleTokenCursor<'_>,
    number: TypeChangeNumber,
) -> MachineResult<TypeChangeCharacteristicsNode> {
    let forms = forms_for(number);
    let mut node = TypeChangeCharacteristicsNode {
        supertypes: Vec::new(),
        subtypes: Vec::new(),
        card_types: Vec::new(),
        all_basic_land_types: false,
        all_nonbasic_land_types: false,
        retention: TypeChangeRetention::ReplacesSameClass,
    };
    cursor.enter("type-change.nouns");
    while let Some(word) = type_word_at(cursor, 0, forms) {
        match word {
            TypeWord::Subtype(subtype, width) => {
                cursor.require(
                    node.card_types.is_empty(),
                    "subtypes before the card types they modify",
                )?;
                if matches!(subtype, TypeChangeSubtype::Creature(_)) {
                    cursor.require(
                        cursor
                            .token_slice(cursor.position(), cursor.position() + width)
                            .iter()
                            .all(|token| token.token_type == "subtypeWord"),
                        "lexical subtypeWord evidence from CR 205.3m",
                    )?;
                }
                cursor.require(!node.subtypes.contains(&subtype), "distinct subtypes")?;
                node.subtypes.push(subtype);
                cursor.advance_to(cursor.position() + width)?;
            }
            TypeWord::CardType(card_type) => {
                cursor.require(!node.card_types.contains(&card_type), "distinct card types")?;
                node.card_types.push(card_type);
                cursor.advance_to(cursor.position() + 1)?;
            }
        }
    }
    cursor.require(
        node.is_nominal(),
        "a registered subtype or permanent card type",
    )?;
    Ok(node)
}

/// The copula of a reference subject (`It's an enchantment.`, `That land is
/// a Swamp.`, `They're Zombies in addition to their other types.`): the same
/// type-change characteristics as a `becomes` complement (CR 205.1). The
/// parent owns the subject, consumes a contracted copula (`it's`) itself and
/// passes `contracted`, and owns the duration and lowering.
pub(in crate::oracle::canonical) fn recognize_copula_type_change(
    cursor: &mut OracleTokenCursor<'_>,
    number: TypeChangeNumber,
    contracted: bool,
) -> MachineResult<TypeChangeCharacteristicsNode> {
    cursor.enter("type-change.copula");
    if !contracted {
        cursor.consume(match number {
            TypeChangeNumber::Singular => "is",
            TypeChangeNumber::Plural => "are",
        })?;
    }
    recognize_type_change_characteristics(cursor, number)
}

/// `its other land types` retains only land subtypes; every added type must
/// then be a land subtype of that class (CR 205.3i).
fn retained_class_matches(node: &TypeChangeCharacteristicsNode, class: RetainedTypeClass) -> bool {
    match class {
        RetainedTypeClass::AllTypes => true,
        RetainedTypeClass::LandTypes => {
            node.supertypes.is_empty()
                && node.card_types.is_empty()
                && (node.all_basic_land_types
                    || node.all_nonbasic_land_types
                    || !node.subtypes.is_empty())
                && node
                    .subtypes
                    .iter()
                    .all(|subtype| matches!(subtype, TypeChangeSubtype::BasicLand(_)))
        }
        RetainedTypeClass::CreatureTypes => {
            node.supertypes.is_empty()
                && node.card_types.is_empty()
                && !node.all_basic_land_types
                && !node.all_nonbasic_land_types
                && !node.subtypes.is_empty()
                && node
                    .subtypes
                    .iter()
                    .all(|subtype| matches!(subtype, TypeChangeSubtype::Creature(_)))
        }
    }
}

#[cfg(test)]
#[path = "type_change_tests.rs"]
mod tests;
