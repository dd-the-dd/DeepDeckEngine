//! Antecedent producers (batch 15): a nominal anaphor restates the one
//! singular target the program declared with that nominal, across
//! instructions that publish no permanent subject (roll, flip, clash,
//! reveal); two such declarations make it ambiguous. Card-level evidence
//! (exact, sibling, near-miss and an unused combination) lives in the
//! parser fixture `antecedent-producers-batch15.json`; the runtime proofs
//! in the runtime fixtures `antecedent-bindings/*-batch15.json`.
use super::super::{
    ObjectCardType, ObjectPredicate, PermanentEffectReference, TargetBinding, TargetNominal,
    TargetSelector,
};
use super::{
    BindingEnvironment, DECLARED_ANTECEDENT_AMBIGUOUS, DeclaredTargetAntecedent,
    declared_object_antecedent, resolve_nominal_antecedent,
};

const CREATURE: TargetNominal = TargetNominal::CardType(ObjectCardType::Creature);
const ARTIFACT: TargetNominal = TargetNominal::CardType(ObjectCardType::Artifact);

fn declared(effect_index: usize, card_type: ObjectCardType) -> DeclaredTargetAntecedent {
    DeclaredTargetAntecedent {
        binding: TargetBinding {
            effect_index,
            slot_index: 0,
        },
        selector: TargetSelector::Object(ObjectPredicate::CardType(card_type)),
    }
}

/// `Choose target artifact. Roll a d20. That artifact's ...`: the roll
/// publishes no subject, the declaration is the antecedent.
#[test]
fn the_one_declared_target_with_the_nominal_is_the_antecedent() {
    let environment = BindingEnvironment {
        declared_objects: vec![
            declared(0, ObjectCardType::Artifact),
            declared(1, ObjectCardType::Creature),
        ],
        ..BindingEnvironment::default()
    };
    assert_eq!(
        resolve_nominal_antecedent(&environment, &[ARTIFACT], false),
        Ok(PermanentEffectReference::Target(TargetBinding {
            effect_index: 0,
            slot_index: 0,
        }))
    );
    assert_eq!(
        resolve_nominal_antecedent(&environment, &[CREATURE], false),
        Ok(PermanentEffectReference::Target(TargetBinding {
            effect_index: 1,
            slot_index: 0,
        }))
    );
}

/// Declaration order never decides between two targets with the nominal.
#[test]
fn two_declared_targets_with_the_nominal_are_ambiguous() {
    let environment = BindingEnvironment {
        declared_objects: vec![
            declared(0, ObjectCardType::Artifact),
            declared(1, ObjectCardType::Artifact),
        ],
        ..BindingEnvironment::default()
    };
    assert_eq!(
        declared_object_antecedent(&environment, &[ARTIFACT]),
        Err(DECLARED_ANTECEDENT_AMBIGUOUS)
    );
    assert_eq!(
        resolve_nominal_antecedent(&environment, &[ARTIFACT], false),
        Err(DECLARED_ANTECEDENT_AMBIGUOUS)
    );
}

/// A declaration without the nominal is no antecedent: the ordinary
/// missing-antecedent diagnostic stays.
#[test]
fn a_declared_target_without_the_nominal_is_not_restated() {
    let environment = BindingEnvironment {
        declared_objects: vec![declared(0, ObjectCardType::Creature)],
        ..BindingEnvironment::default()
    };
    assert_eq!(
        declared_object_antecedent(&environment, &[ARTIFACT]),
        Ok(None)
    );
    assert!(resolve_nominal_antecedent(&environment, &[ARTIFACT], false).is_err());
}
