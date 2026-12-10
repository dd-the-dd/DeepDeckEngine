use super::super::{MachineResult, OracleTokenCursor};
use super::{BoundPermanentSetNode, ObjectPredicate, recognize_object_query};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct AnaphoricObjectSetReferenceNode {
    pub antecedent: BoundPermanentSetNode,
    pub asserted_predicate: ObjectPredicate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct DestroyReferencedSetEffectNode {
    pub objects: AnaphoricObjectSetReferenceNode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ObjectSetAnaphoraState {
    Demonstrative,
    ObjectKind,
    Validate,
    Complete,
}

fn predicate_contains(container: &ObjectPredicate, member: &ObjectPredicate) -> bool {
    container == member
        || matches!(container, ObjectPredicate::Intersection(operands) if operands.iter().any(|operand| predicate_contains(operand, member)))
}

/// Resolves `those OBJECT_KIND` against one prior bound set without knowing
/// which effect will consume the reference.
pub(in crate::oracle::canonical) fn recognize_anaphoric_object_set_reference(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<&BoundPermanentSetNode>,
) -> MachineResult<AnaphoricObjectSetReferenceNode> {
    let mut state = ObjectSetAnaphoraState::Demonstrative;
    let mut asserted_predicate = None;
    loop {
        state = match state {
            ObjectSetAnaphoraState::Demonstrative => {
                cursor.enter("reference.object-set.demonstrative");
                cursor.consume("those")?;
                ObjectSetAnaphoraState::ObjectKind
            }
            ObjectSetAnaphoraState::ObjectKind => {
                cursor.enter("reference.object-set.object-kind");
                let query = recognize_object_query(cursor)?;
                cursor.require(
                    query.controller.is_none(),
                    "an unscoped object-set reference",
                )?;
                asserted_predicate = Some(query.predicate);
                ObjectSetAnaphoraState::Validate
            }
            ObjectSetAnaphoraState::Validate => {
                cursor.enter("reference.object-set.validation");
                let antecedent = antecedent
                    .ok_or_else(|| cursor.fail("a prior bound permanent set for `those`"))?;
                let asserted = asserted_predicate
                    .as_ref()
                    .ok_or_else(|| cursor.fail("a populated object-kind assertion"))?;
                cursor.require(
                    predicate_contains(&antecedent.predicate, asserted),
                    "an object kind contained by the prior bound set",
                )?;
                ObjectSetAnaphoraState::Complete
            }
            ObjectSetAnaphoraState::Complete => {
                cursor.enter("reference.object-set.complete");
                return Ok(AnaphoricObjectSetReferenceNode {
                    antecedent: antecedent
                        .cloned()
                        .ok_or_else(|| cursor.fail("a prior bound permanent set"))?,
                    asserted_predicate: cursor
                        .require_value(asserted_predicate, "an asserted object kind")?,
                });
            }
        };
    }
}

/// Recognizes the atomic destruction effect whose object expression is a
/// previously bound set reference. The shared sequence owns the sentence
/// boundary and passes the antecedent explicitly.
pub(in crate::oracle::canonical) fn recognize_destroy_referenced_set_effect(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<&BoundPermanentSetNode>,
) -> MachineResult<DestroyReferencedSetEffectNode> {
    cursor.enter("effect.destroy-referenced-set.action");
    cursor.consume("destroy")?;
    cursor.enter("effect.destroy-referenced-set.reference");
    Ok(DestroyReferencedSetEffectNode {
        objects: recognize_anaphoric_object_set_reference(cursor, antecedent)?,
    })
}

/// How far a partitive set anaphor (`each of those creatures`) may span
/// before its damage verb.
const PARTITIVE_SUBJECT_LIMIT: usize = 12;

/// A distributive subject naming each member of the set the preceding
/// action declared (CR 608.2c): `each of them|those NOUNS` before a
/// singular finite verb, or `those NOUNS` before the distributive `each`
/// and a base verb. Lexical claim only: the parent resolves the anaphor
/// against its bound set, opens the member frame, and reads the predicate
/// with [`recognize_partitive_member_damage`].
#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) struct PartitiveMemberSubject<'tokens> {
    pub anaphor: super::IteratedSetAnaphor,
    /// The agreement of the verb after the subject: third person singular
    /// after `each of ...`, base after a floated `each`.
    pub agreement: super::VerbAgreement,
    /// The cursor at the predicate: the finite verb, or the floated `each`.
    pub predicate: OracleTokenCursor<'tokens>,
}

/// Reads `each of them|those NOUNS` (then `deals`) or `those NOUNS` (then
/// `each deal`) at the cursor. `None` leaves the clause to other readers:
/// another verb, or a nominal the shared object query does not read.
pub(in crate::oracle::canonical) fn partitive_member_subject<'tokens>(
    cursor: &OracleTokenCursor<'tokens>,
) -> Option<PartitiveMemberSubject<'tokens>> {
    let word = |at: &OracleTokenCursor<'_>, offset: usize, expected: &str| {
        at.peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    let finite_deal = |raw: &str| {
        super::is_verb_form(
            raw,
            super::VerbLemma::Deal,
            super::VerbForm::ThirdPersonSingular,
        )
    };
    let base_deal =
        |raw: &str| super::is_verb_form(raw, super::VerbLemma::Deal, super::VerbForm::Base);
    let mut at = cursor.clone();
    let partitive = word(&at, 0, "each") && word(&at, 1, "of");
    if partitive {
        at.advance_to(at.position() + 2).ok()?;
        if word(&at, 0, "them") && at.peek_ahead(1).is_some_and(finite_deal) {
            at.advance_to(at.position() + 1).ok()?;
            return Some(PartitiveMemberSubject {
                anaphor: super::IteratedSetAnaphor::Pronoun,
                agreement: super::VerbAgreement::ThirdPersonSingular,
                predicate: at,
            });
        }
    }
    if !word(&at, 0, "those") {
        return None;
    }
    // The nominal ends at the verb: `deals` after a partitive, a floated
    // `each deal` after a bare demonstrative. Punctuation ends the search.
    let verb_offset = (2..=PARTITIVE_SUBJECT_LIMIT)
        .take_while(|offset| {
            at.peek_ahead(offset - 1)
                .is_some_and(|raw| !matches!(raw, "." | "," | ";" | ":"))
        })
        .find(|offset| {
            if partitive {
                at.peek_ahead(*offset).is_some_and(finite_deal)
            } else {
                word(&at, *offset, "each") && at.peek_ahead(offset + 1).is_some_and(base_deal)
            }
        })?;
    let end = at.position() + verb_offset;
    at.advance_to(at.position() + 1).ok()?;
    let query = at.bounded(end, super::recognize_object_query).ok()?;
    if query.controller.is_some() {
        return None;
    }
    Some(PartitiveMemberSubject {
        anaphor: super::IteratedSetAnaphor::Nominal(query.predicate),
        agreement: if partitive {
            super::VerbAgreement::ThirdPersonSingular
        } else {
            super::VerbAgreement::Base
        },
        predicate: at,
    })
}

/// The damage predicate of one member of a partitive subject (`each of
/// those creatures deals damage equal to its power to ...`): the member is
/// the source and the clause subject, so `its`/`their` names it (CR 120.3,
/// 608.2c). A floated `each` is consumed with its base verb. The parent
/// owns the iteration frame over the member's slot.
pub(in crate::oracle::canonical) fn recognize_partitive_member_damage(
    cursor: &mut OracleTokenCursor<'_>,
    member: super::TargetBinding,
    agreement: super::VerbAgreement,
) -> MachineResult<super::DamageEffectNode> {
    if agreement == super::VerbAgreement::Base {
        return super::recognize_distributive_member_damage(cursor, member);
    }
    cursor.enter("effect.partitive-damage.verb");
    super::consume_lemma(cursor, super::VerbLemma::Deal, agreement)?;
    cursor.enter("effect.partitive-damage.arguments");
    let reference = super::PermanentEffectReference::Target(member);
    let arguments = super::with_distributive_member_subject(cursor, reference, |cursor| {
        super::recognize_damage_effect_arguments(cursor)
    })?;
    Ok(super::DamageEffectNode {
        source: super::PermanentOperandNode::BoundReference(reference),
        amount: arguments.amount,
        recipient: arguments.recipient,
        unpreventable: false,
        excess_to_recipient_controller: false,
    })
}
