//! Definite superlative descriptions (CR 608.2c, 608.2d): `the NOUN
//! [qualifiers] with the least|greatest PROPERTY` names the one object of
//! the head query that holds the extreme value among the head query itself.
//!
//! ```text
//! Superlative := "the" HeadQuery "with" "the" Extreme Property
//! Extreme     := "greatest" | "highest" | "least" | "lowest"
//! TieRider    := "." "If" "two" "or" "more" Nominal "are" "tied" "for"
//!                ["the"] Extreme [Property] "," Chooser "choose(s)" "one"
//!                "of" "them"
//! ```
//!
//! The head query is the shared object query, read in a bounded view that
//! ends before `with the EXTREME`; it is also the population the superlative
//! ranks within (an implicit population, never `among POPULATION`, which
//! the indefinite `a creature with the greatest power among ...` owns). The
//! result is a resolution selection of exactly one permanent: the shared
//! query intersected with the `Extremum` atom whose population is the head
//! itself. Several objects may share the extreme value; the tie rider names
//! who chooses among them (CR 608.2d), and it must restate the same nominal,
//! extreme and property. Only the ability controller is a supported
//! chooser; any other chooser is an explicit failure.
//!
//! `the creature` without a superlative is not read here: it stays the
//! definite anaphor of the binding environment, and fails without an
//! antecedent.
use crate::oracle::canonical::automata::{
    Extreme, ExtremumPopulation, NumericExpression, ObjectControllerScope, ObjectKind,
    ObjectPredicate, ObjectQualifier, ObjectQueryNode, PermanentSelectionOperandNode,
    SelectorNumericProperty, TargetCount, TargetCountBound, TargetSelector, nominal_number,
    recognize_object_query, recognize_selector_numeric_property, selector_names_nominals,
};
use crate::oracle::canonical::{MachineResult, OracleTokenCursor};

/// The furthest token after `the` at which the superlative's `with` may
/// stand: the head query of a definite superlative is a short noun phrase.
const HEAD_QUERY_SPAN: usize = 8;

fn word(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

/// `greatest|highest` and `least|lowest` (CR 107.1).
fn extreme_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<Extreme> {
    cursor.peek_ahead(offset).and_then(Extreme::from_word)
}

/// The token width of a numeric property at `offset` (`power`,
/// `toughness`, `mana value`).
fn property_width_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    if word(cursor, offset, "power") || word(cursor, offset, "toughness") {
        Some(1)
    } else if word(cursor, offset, "mana") && word(cursor, offset + 1, "value") {
        Some(2)
    } else {
        None
    }
}

/// The offset of the superlative's `with` after `the`, when the clause
/// reads `the HEAD with the EXTREME PROPERTY` and the population is
/// implicit: no `among` and no `or tied for` (a set of tied objects, not one
/// object) follows. Lexical lookahead; the head is not read here.
fn superlative_with_offset(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    if !word(cursor, 0, "the") {
        return None;
    }
    for offset in 2..=HEAD_QUERY_SPAN {
        let raw = cursor.peek_ahead(offset)?;
        if matches!(raw, "," | "." | ";" | ":") {
            return None;
        }
        if !raw.eq_ignore_ascii_case("with") {
            continue;
        }
        if !word(cursor, offset + 1, "the") || extreme_at(cursor, offset + 2).is_none() {
            return None;
        }
        let width = property_width_at(cursor, offset + 3)?;
        let after = offset + 3 + width;
        return (!word(cursor, after, "among") && !word(cursor, after, "or")).then_some(offset);
    }
    None
}

/// Lexical lookahead for a definite superlative object operand.
pub(in crate::oracle::canonical) fn definite_superlative_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    superlative_with_offset(cursor).is_some()
}

/// Reads `the HEAD with the EXTREME PROPERTY` as a selection of exactly one
/// battlefield permanent ranked within the head query.
pub(in crate::oracle::canonical) fn recognize_definite_superlative_selection(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<PermanentSelectionOperandNode> {
    cursor.enter("definite-superlative.article");
    let with_offset = superlative_with_offset(cursor)
        .ok_or_else(|| cursor.fail("`the NOUN with the EXTREME PROPERTY`"))?;
    let with_at = cursor.position() + with_offset;
    cursor.consume("the")?;
    cursor.enter("definite-superlative.head");
    let mut query = cursor.bounded(with_at, recognize_object_query)?;
    cursor.require(
        query.predicate.supports_domain(ObjectKind::Permanent) && !query.exclude_source,
        "a battlefield-permanent head query",
    )?;
    // The population is the head itself: every permanent of the query on
    // the battlefield, or the ability controller's when the head says so.
    cursor.enter("definite-superlative.population");
    let population = match query.controller {
        None => ExtremumPopulation::Battlefield,
        Some(ObjectControllerScope::AbilityController) => ExtremumPopulation::AbilityController,
        Some(_) => {
            return Err(cursor.fail(
                "a head on the battlefield or controlled by the ability controller as the superlative's implicit population",
            ));
        }
    };
    cursor.enter("definite-superlative.extreme");
    cursor.consume_phrase(&["with", "the"])?;
    let extreme = extreme_at(cursor, 0).ok_or_else(|| cursor.fail("`greatest` or `least`"))?;
    cursor.advance_to(cursor.position() + 1)?;
    cursor.enter("definite-superlative.property");
    let property = recognize_selector_numeric_property(cursor)?;
    let head = query.predicate.clone();
    query.predicate = ObjectPredicate::Intersection(vec![
        head.clone(),
        ObjectPredicate::Qualifier(ObjectQualifier::Extremum {
            property,
            extreme,
            among: Box::new(head),
            population,
        }),
    ]);
    Ok(PermanentSelectionOperandNode {
        bounds: Some(TargetCount {
            minimum: NumericExpression::from(1),
            maximum: TargetCountBound::Amount(NumericExpression::from(1)),
        }),
        query,
        definite_superlative: true,
    })
}

/// The superlative of a selection this reader produced: its head, property
/// and extreme, when the query is exactly `HEAD ∩ Extremum(among HEAD)`.
pub(in crate::oracle::canonical) fn implicit_superlative(
    query: &ObjectQueryNode,
) -> Option<(&ObjectPredicate, SelectorNumericProperty, Extreme)> {
    let ObjectPredicate::Intersection(members) = &query.predicate else {
        return None;
    };
    let [
        head,
        ObjectPredicate::Qualifier(ObjectQualifier::Extremum {
            property,
            extreme,
            among,
            ..
        }),
    ] = members.as_slice()
    else {
        return None;
    };
    (**among == *head).then_some((head, *property, *extreme))
}

/// Lexical lookahead for the tie rider after the action of a definite
/// superlative: `. If two or more NOUNs are tied for ...`.
pub(in crate::oracle::canonical) fn superlative_tie_rider_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor.peek() == Some(".")
        && word(cursor, 1, "if")
        && word(cursor, 2, "two")
        && word(cursor, 3, "or")
        && word(cursor, 4, "more")
        && word(cursor, 6, "are")
        && word(cursor, 7, "tied")
}

/// Reads the tie rider of a definite superlative selection (CR 608.2d):
/// the nominal must follow from the head, the extreme and the property must
/// restate the superlative's, and the chooser must be the ability
/// controller (the selection's chooser). Returns false without consuming
/// when no rider starts here after a selection that is no definite
/// superlative; a superlative without its rider, a rider that does not
/// restate the superlative, or one naming another chooser is an explicit
/// failure.
pub(in crate::oracle::canonical) fn recognize_superlative_tie_rider(
    cursor: &mut OracleTokenCursor<'_>,
    selection: &PermanentSelectionOperandNode,
) -> MachineResult<bool> {
    if !superlative_tie_rider_starts(cursor) {
        // Several objects may share the extreme value; without a rider
        // naming who chooses among them (CR 608.2d), the definite
        // description names no one object.
        if selection.definite_superlative {
            cursor.enter("definite-superlative.tie.required");
            return Err(cursor
                .fail("a tie rider naming who chooses among objects tied for the superlative"));
        }
        return Ok(false);
    }
    cursor.enter("definite-superlative.tie.selection");
    let (head, property, extreme) = implicit_superlative(&selection.query)
        .ok_or_else(|| cursor.fail("a definite superlative selection the tie rider restates"))?;
    let head = head.clone();
    cursor.consume(".")?;
    cursor.consume_phrase(&["if", "two", "or", "more"])?;
    cursor.enter("definite-superlative.tie.nominal");
    let noun = cursor
        .peek()
        .ok_or_else(|| cursor.fail("the tied objects' nominal"))?
        .to_string();
    let nominal = nominal_number(&noun)
        .filter(|(nominal, _)| {
            selector_names_nominals(&TargetSelector::Object(head.clone()), &[*nominal])
        })
        .ok_or_else(|| cursor.fail("a plural nominal the superlative's head implies"))?;
    cursor.require(
        nominal.1 == crate::oracle::canonical::automata::GrammaticalNumber::Plural,
        "a plural nominal for two or more tied objects",
    )?;
    cursor.advance_to(cursor.position() + 1)?;
    cursor.enter("definite-superlative.tie.extreme");
    cursor.consume_phrase(&["are", "tied", "for"])?;
    if word(cursor, 0, "the") {
        cursor.consume("the")?;
    }
    cursor.require(
        extreme_at(cursor, 0) == Some(extreme),
        "the superlative's own extreme",
    )?;
    cursor.advance_to(cursor.position() + 1)?;
    if cursor.peek() != Some(",") {
        cursor.enter("definite-superlative.tie.property");
        let restated = recognize_selector_numeric_property(cursor)?;
        cursor.require(restated == property, "the superlative's own property")?;
    }
    cursor.consume(",")?;
    cursor.enter("definite-superlative.tie.chooser");
    cursor.require(
        word(cursor, 0, "you") && word(cursor, 1, "choose"),
        "the ability controller choosing among the tied objects",
    )?;
    cursor.consume_phrase(&["you", "choose", "one", "of", "them"])?;
    Ok(true)
}
