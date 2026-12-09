//! Antecedent registry (batch 25): the producer kinds a lexical scope
//! publishes (`published_producer_kinds`), the non-object definite heads
//! the object reader reports by kind (`non_object_nominal_head`), and the
//! permanent a closed conditional branch put onto the battlefield as the
//! last nominal antecedent (`BindingEnvironment::branch_moved_object`).
//! Card-level evidence (exact, sibling, near-miss and an unused
//! combination) lives in the parser fixture
//! `antecedent-registry-kind-dispatch-batch25.json`; the runtime proofs in
//! `engine/tests/antecedent_registry_b25_runtime.rs`.
use super::super::{
    ObjectCardType, ObjectPredicate, ObjectSubjectAntecedent, PermanentEffectReference,
    TargetBinding, TargetNominal, TargetSelector, TypedObservedEventObject,
};
use super::{
    AntecedentKind, BindingEnvironment, NominalHeadKind, PlayerTargetAntecedent,
    non_object_nominal_head, published_producer_kinds, resolve_nominal_antecedent,
};

const CREATURE: TargetNominal = TargetNominal::CardType(ObjectCardType::Creature);
const LAND: TargetNominal = TargetNominal::CardType(ObjectCardType::Land);

fn branch_moved(card_type: ObjectCardType) -> ObjectSubjectAntecedent {
    ObjectSubjectAntecedent {
        reference: PermanentEffectReference::Observed(
            TypedObservedEventObject::MovedOntoBattlefield,
        ),
        selector: Some(TargetSelector::Object(ObjectPredicate::CardType(card_type))),
    }
}

/// `Target player reveals their hand.`: the scope publishes a player and
/// no object, so an object pronoun has only a player-kind antecedent.
#[test]
fn a_declared_player_is_published_as_a_player_kind_only() {
    let environment = BindingEnvironment {
        player_target: Some(PlayerTargetAntecedent {
            binding: TargetBinding {
                effect_index: 0,
                slot_index: 0,
            },
            selector: TargetSelector::Any,
        }),
        ..BindingEnvironment::default()
    };
    let kinds = published_producer_kinds(&environment);
    assert_eq!(kinds, vec![AntecedentKind::Player]);
    assert!(kinds.iter().all(|kind| kind.is_player()));
    assert!(published_producer_kinds(&BindingEnvironment::default()).is_empty());
}

/// `that player`, `that opponent`, `that mana` name no object; a card type
/// head is the object reader's own.
#[test]
fn non_object_heads_are_dispatched_by_kind() {
    assert_eq!(
        non_object_nominal_head("player"),
        Some(NominalHeadKind::Player)
    );
    assert_eq!(
        non_object_nominal_head("Opponent"),
        Some(NominalHeadKind::Player)
    );
    assert_eq!(non_object_nominal_head("mana"), Some(NominalHeadKind::Mana));
    assert_eq!(non_object_nominal_head("creature"), None);
    assert_ne!(
        NominalHeadKind::Player.state(),
        NominalHeadKind::Mana.state()
    );
}

/// `If it's a creature card, put it onto the battlefield. That creature
/// ...`: the branch-proven predicate names `creature`; it does not name
/// `land`, which stays a missing antecedent.
#[test]
fn a_branch_moved_permanent_is_named_only_by_a_proven_nominal() {
    let environment = BindingEnvironment {
        local_object_scope: true,
        branch_moved_object: Some(branch_moved(ObjectCardType::Creature)),
        ..BindingEnvironment::default()
    };
    assert_eq!(
        resolve_nominal_antecedent(&environment, &[CREATURE], false),
        Ok(PermanentEffectReference::Observed(
            TypedObservedEventObject::MovedOntoBattlefield
        ))
    );
    assert!(resolve_nominal_antecedent(&environment, &[LAND], false).is_err());
    assert!(
        resolve_nominal_antecedent(
            &BindingEnvironment {
                local_object_scope: true,
                ..BindingEnvironment::default()
            },
            &[CREATURE],
            false
        )
        .is_err()
    );
}
