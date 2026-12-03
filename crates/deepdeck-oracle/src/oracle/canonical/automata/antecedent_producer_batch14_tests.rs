//! Antecedent producers (batch 14): the object a resolution cost or an
//! activation cost paid with, and the card target a card zone change moved,
//! are registered producers of the one resolution order. Card-level
//! evidence (exact, sibling, near-miss and an unused combination) lives in
//! the parser fixture `antecedent-producers-batch14.json`.
use super::super::{
    CostObjectAction, CostPaidObjectSlot, EffectRecognitionContext, GrammaticalNumber,
    ObjectCardType, ObjectKind, ObjectPredicate, ObjectQueryNode, PermanentEffectReference,
    ResolutionCostNode, TargetBinding, TargetNominal, TargetSelector,
};
use super::{
    BindingEnvironment, DeclaredTargetAntecedent, PLURAL_SET_FOR_SINGULAR,
    PRIOR_STEP_RESULT_OFFSET, PerformanceOutcome, RESOLUTION_COST_PRODUCER, cost_paid_antecedent,
    moved_card_target_reference, with_resolution_cost_result,
};

const CREATURE: TargetNominal = TargetNominal::CardType(ObjectCardType::Creature);
const ARTIFACT: TargetNominal = TargetNominal::CardType(ObjectCardType::Artifact);
const CARD: TargetNominal = TargetNominal::Domain(ObjectKind::Card);

fn creature() -> ObjectPredicate {
    ObjectPredicate::CardType(ObjectCardType::Creature)
}

fn sacrifice_another_creature() -> ResolutionCostNode {
    ResolutionCostNode::Sacrifice {
        object: ObjectQueryNode {
            predicate: creature(),
            controller: None,
            exclude_source: true,
        },
        exclude_source: true,
    }
}

/// `you may sacrifice another creature. When you do, ...`: the body's
/// producer result is the sacrificed creature, in the disjoint cost index.
#[test]
fn a_paid_sacrifice_is_the_outcome_body_producer_result() {
    for outcome in [PerformanceOutcome::Performed, PerformanceOutcome::Reflexive] {
        let context = with_resolution_cost_result(
            EffectRecognitionContext::default(),
            &sacrifice_another_creature(),
            outcome,
        );
        let result = context
            .frame
            .prior_step_result
            .expect("a sacrifice cost produces its object");
        assert_eq!(
            result.reference.effect_index,
            PRIOR_STEP_RESULT_OFFSET + RESOLUTION_COST_PRODUCER
        );
        assert!(!result.reference.permanent, "the sacrificed object left");
        assert_eq!(result.number, GrammaticalNumber::Singular);
        assert!(result.names(&[CREATURE]));
        assert!(!result.names(&[ARTIFACT]));
    }
}

/// A declined payment observes nothing; sacrificing the source names no
/// other object.
#[test]
fn a_declined_or_source_payment_produces_no_object() {
    let declined = with_resolution_cost_result(
        EffectRecognitionContext::default(),
        &sacrifice_another_creature(),
        PerformanceOutcome::Declined,
    );
    assert_eq!(declined.frame.prior_step_result, None);
    let source = with_resolution_cost_result(
        EffectRecognitionContext::default(),
        &ResolutionCostNode::SacrificeSource,
        PerformanceOutcome::Reflexive,
    );
    assert_eq!(source.frame.prior_step_result, None);
}

/// The activation's paid object is the farthest producer: named by a
/// nominal its choice guarantees, never across a nearer plural set.
#[test]
fn the_activation_cost_object_is_named_only_by_its_guaranteed_nominal() {
    let mut environment = BindingEnvironment::default();
    environment.frame.cost_paid_object = Some(CostPaidObjectSlot {
        action: CostObjectAction::Sacrificed,
        selector: TargetSelector::Object(creature()),
    });
    let missing = "a preceding singular permanent subject in this lexical scope";
    assert!(cost_paid_antecedent(&environment, &[CREATURE], missing).is_some());
    assert!(cost_paid_antecedent(&environment, &[], missing).is_some());
    assert!(cost_paid_antecedent(&environment, &[ARTIFACT], missing).is_none());
    assert!(cost_paid_antecedent(&environment, &[CREATURE], PLURAL_SET_FOR_SINGULAR).is_none());
    assert!(cost_paid_antecedent(&BindingEnvironment::default(), &[CREATURE], missing).is_none());
}

/// `Return target Elf card ... that card's power`: the moved card target is
/// the producing move's result; a card type its predicate does not
/// guarantee names nothing.
#[test]
fn a_moved_card_target_is_its_moves_result() {
    let mut environment = BindingEnvironment::default();
    environment.card_target = Some(DeclaredTargetAntecedent {
        binding: TargetBinding {
            effect_index: 1,
            slot_index: 0,
        },
        selector: TargetSelector::Object(creature()),
    });
    let expected = Some(PermanentEffectReference::ActionResult(
        super::super::ActionResultReference {
            effect_index: 1,
            permanent: false,
        },
    ));
    assert_eq!(moved_card_target_reference(&environment, CARD), expected);
    assert_eq!(
        moved_card_target_reference(&environment, CREATURE),
        expected
    );
    assert_eq!(moved_card_target_reference(&environment, ARTIFACT), None);
    assert_eq!(
        moved_card_target_reference(&BindingEnvironment::default(), CARD),
        None
    );
}
