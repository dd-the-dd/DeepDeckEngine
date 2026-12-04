//! Landwalk qualified by land characteristics (CR 702.14a-c):
//!
//! ```text
//! QualifiedLandwalk := Qualifier+ ( "landwalk" | SUBTYPE "walk" )
//! Qualifier         := SUPERTYPE | "non" SUPERTYPE | PERMANENT-CARD-TYPE
//! ```
//!
//! `nonbasic landwalk`, `snow swampwalk`, `artifact landwalk`, `legendary
//! landwalk`: the creature can't be blocked as long as the defending player
//! controls a land with every stated characteristic (CR 702.14c). The words
//! come from the shared characteristic vocabulary (CR 205.4 supertypes, CR
//! 205.2 card types) and the land family of the versioned CR 205.3 subtype
//! snapshot; the keyword is a typed land predicate, never a list of names.
//! A bare `landwalk` without a qualifier names no land and is not read here.
use serde_json::{Value, json};

use super::super::super::{MachineResult, OracleTokenCursor};
use super::super::{CardSupertype, ObjectCardType, ObjectPredicate};
use crate::oracle::characteristic_vocabulary::{
    AcceptedForms, LandwalkWord, lookup_landwalk_word, lookup_permanent_card_type, lookup_supertype,
};

/// One characteristic a qualified landwalk requires of the land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum LandwalkQualifier {
    Supertype(CardSupertype),
    /// `nonbasic` (CR 205.4a): the land lacks the supertype.
    NotSupertype(CardSupertype),
    CardType(ObjectCardType),
}

impl LandwalkQualifier {
    fn oracle_word(self) -> String {
        match self {
            Self::Supertype(supertype) => supertype.oracle_singular().to_string(),
            Self::NotSupertype(supertype) => format!("non{}", supertype.oracle_singular()),
            Self::CardType(card_type) => card_type.oracle_singular().to_string(),
        }
    }

    fn predicate(self) -> ObjectPredicate {
        match self {
            Self::Supertype(supertype) => ObjectPredicate::Supertype(supertype),
            Self::NotSupertype(supertype) => {
                ObjectPredicate::Not(Box::new(ObjectPredicate::Supertype(supertype)))
            }
            Self::CardType(card_type) => ObjectPredicate::CardType(card_type),
        }
    }
}

/// `QUALIFIERS (landwalk | SUBTYPEwalk)`: the land characteristics the
/// keyword names, in printed order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct QualifiedLandwalkNode {
    pub qualifiers: Vec<LandwalkQualifier>,
    /// The land subtype of `SUBTYPEwalk`; `None` for `landwalk`.
    pub subtype: Option<LandwalkWord>,
}

impl QualifiedLandwalkNode {
    /// The lands whose presence makes the creature unblockable: a land with
    /// every qualifier and the subtype (CR 702.14c).
    pub(in crate::oracle::canonical) fn lands(&self) -> ObjectPredicate {
        let mut operands = vec![ObjectPredicate::CardType(ObjectCardType::Land)];
        operands.extend(
            self.qualifiers
                .iter()
                .map(|qualifier| qualifier.predicate()),
        );
        if let Some(word) = self.subtype {
            operands.push(ObjectPredicate::Subtype(word.subtype.to_string()));
        }
        ObjectPredicate::Intersection(operands)
    }

    /// The keyword ability: `{"kind":"landwalk","lands":FILTER}`.
    pub(in crate::oracle::canonical) fn ability(&self) -> Value {
        json!({
            "kind": "landwalk",
            "lands": super::super::super::lower_permanent_object_predicate(&self.lands()),
        })
    }

    /// The land the CR 702.14c reminder names, with its indefinite article:
    /// `a nonbasic land`, `an artifact land`, `a snow Swamp`.
    pub(super) fn reminder_land_words(&self) -> Vec<String> {
        let mut words = self
            .qualifiers
            .iter()
            .map(|qualifier| qualifier.oracle_word())
            .collect::<Vec<_>>();
        words.push(
            self.subtype
                .map_or_else(|| "land".to_string(), |word| word.subtype.to_string()),
        );
        let article = if words[0].starts_with(['a', 'e', 'i', 'o', 'u', 'A', 'E', 'I', 'O', 'U']) {
            "an"
        } else {
            "a"
        };
        let mut phrase = vec![article.to_string()];
        phrase.extend(words);
        phrase
    }
}

fn qualifier_from_word(raw: &str) -> Option<LandwalkQualifier> {
    if let Some(supertype) = lookup_supertype(raw, AcceptedForms::SingularOnly) {
        return Some(LandwalkQualifier::Supertype(supertype));
    }
    if let (Some(prefix), Some(rest)) = (raw.get(..3), raw.get(3..))
        && prefix.eq_ignore_ascii_case("non")
        && !rest.is_empty()
    {
        return lookup_supertype(rest, AcceptedForms::SingularOnly)
            .map(LandwalkQualifier::NotSupertype);
    }
    lookup_permanent_card_type(raw, AcceptedForms::SingularOnly)
        .filter(|card_type| *card_type != ObjectCardType::Land)
        .map(LandwalkQualifier::CardType)
}

fn walk_word(raw: &str) -> Option<Option<LandwalkWord>> {
    if raw.eq_ignore_ascii_case("landwalk") {
        return Some(None);
    }
    lookup_landwalk_word(raw).map(Some)
}

/// Whether one or more qualifier words and a walk word, a qualified
/// landwalk, start at the cursor. Lookahead only.
pub(in crate::oracle::canonical) fn qualified_landwalk_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let mut offset = 0;
    while cursor
        .peek_ahead(offset)
        .is_some_and(|raw| qualifier_from_word(raw).is_some())
    {
        offset += 1;
    }
    offset > 0
        && cursor
            .peek_ahead(offset)
            .is_some_and(|raw| walk_word(raw).is_some())
}

pub(in crate::oracle::canonical) fn recognize_qualified_landwalk(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<QualifiedLandwalkNode> {
    cursor.enter("keyword.landwalk-qualified.qualifier");
    let mut qualifiers = Vec::new();
    while let Some(qualifier) = cursor.peek().and_then(qualifier_from_word) {
        cursor.require(
            !qualifiers.contains(&qualifier),
            "distinct landwalk qualifiers",
        )?;
        qualifiers.push(qualifier);
        cursor.advance_to(cursor.position() + 1)?;
    }
    cursor.require(
        !qualifiers.is_empty(),
        "a land characteristic before the walk word",
    )?;
    cursor.enter("keyword.landwalk-qualified.walk");
    let subtype = cursor
        .peek()
        .and_then(walk_word)
        .ok_or_else(|| cursor.fail("`landwalk` or a land subtype's walk keyword"))?;
    cursor.advance_to(cursor.position() + 1)?;
    Ok(QualifiedLandwalkNode {
        qualifiers,
        subtype,
    })
}
