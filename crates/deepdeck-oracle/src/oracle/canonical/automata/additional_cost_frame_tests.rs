use super::super::{CastingReductionSubject, NumericExpression, NumericQuantity};
use super::*;
use crate::oracle::syntax::recognize_entities;

fn frame(text: &str) -> MachineResult<AdditionalCostFrameNode> {
    let tokens = recognize_entities(text);
    let mut cursor = OracleTokenCursor::new("additional-cost-frame-test", &tokens);
    recognize_additional_cost_frame(&mut cursor)
}

fn kinds(frame: &AdditionalCostFrameNode) -> Vec<Vec<&'static str>> {
    frame
        .branches
        .iter()
        .map(|branch| {
            branch
                .actions
                .iter()
                .map(AdditionalCostActionNode::mode_name)
                .collect()
        })
        .collect()
}

/// An `or` inside an object query belongs to the query; the next `or`
/// separates alternatives (`sacrifice an artifact or creature or pay {4}`).
#[test]
fn query_disjunction_is_not_a_cost_alternative() {
    let parsed = frame(
        "As an additional cost to cast this spell, sacrifice an artifact or creature or pay {4}.",
    )
    .expect("two alternatives");
    assert_eq!(kinds(&parsed), vec![vec!["sacrifice"], vec!["payMana"]]);
    let parsed = frame(
        "As an additional cost to cast this spell, pay 5 life or sacrifice a creature or enchantment.",
    )
    .expect("two alternatives");
    assert_eq!(kinds(&parsed), vec![vec!["payLife"], vec!["sacrifice"]]);
}

/// `and` joins the actions of one alternative (CR 118.3: all are paid).
#[test]
fn conjunction_is_one_branch() {
    let parsed =
        frame("As an additional cost to cast this spell, discard a card and sacrifice a creature.")
            .expect("one branch");
    assert!(!parsed.optional);
    assert_eq!(kinds(&parsed), vec![vec!["discard", "sacrifice"]]);
}

/// A Blight reminder must restate the printed amount.
#[test]
fn blight_reminder_restates_its_amount() {
    let parsed = frame(
        "As an additional cost to cast this spell, blight 2 or pay {1}. (To blight 2, put two -1/-1 counters on a creature you control.)",
    )
    .expect("blight reminder");
    assert_eq!(kinds(&parsed), vec![vec!["blight"], vec!["payMana"]]);
    let failure = frame(
        "As an additional cost to cast this spell, blight 2 or pay {1}. (To blight 2, put a -1/-1 counter on a creature you control.)",
    )
    .expect_err("a mismatched reminder");
    assert_eq!(failure.state, "additional-cost.reminder");
}

/// Ninjutsu-like costs that act on the spell itself, and payment actions
/// with no casting payer, fail at their own states.
#[test]
fn unpayable_actions_fail_explicitly() {
    for (text, state) in [
        (
            "As an additional cost to cast this spell, mill two cards.",
            "engine.gap.additional-cost-action",
        ),
        // A random selection of a number nothing announces has no count
        // producer; `all` fixes no announced number; a declinable or
        // alternative announced number would be announced unconditionally.
        (
            "As an additional cost to cast this spell, discard X cards at random.",
            "engine.gap.additional-cost-action",
        ),
        (
            "As an additional cost to cast this spell, you may exile X cards from your graveyard.",
            "engine.gap.additional-cost-action",
        ),
        (
            "As an additional cost to cast this spell, sacrifice any number of creatures or pay {3}.",
            "engine.gap.additional-cost-action",
        ),
        (
            "As an additional cost to cast this spell, discard this card.",
            "additional-cost.action.source",
        ),
    ] {
        let failure = frame(text).expect_err(text);
        assert_eq!(failure.state, state, "{text}");
    }
}

/// A variable chosen-objects payment: the announced X, or a number the
/// caster announces; `you may` with `any number of` is one announcement
/// that may be zero. A random discard keeps its literal count.
#[test]
fn variable_and_random_payments_are_typed() {
    let parsed =
        frame("As an additional cost to cast this spell, exile X cards from your graveyard.")
            .expect("an announced X");
    assert!(matches!(
        parsed.branches[0].actions[0],
        AdditionalCostActionNode::VariableObjects {
            action: ChosenCostAction::Exile,
            count: VariableCostCount::AnnouncedX,
            candidates: ChosenCostCandidates::Cards {
                zone: PaymentOriginZone::Graveyard,
                ..
            },
        }
    ));
    let parsed =
        frame("As an additional cost to cast this spell, you may sacrifice one or more creatures.")
            .expect("an announced number");
    assert!(!parsed.optional, "declining is announcing zero");
    assert!(matches!(
        parsed.branches[0].actions[0],
        AdditionalCostActionNode::VariableObjects {
            action: ChosenCostAction::Sacrifice,
            count: VariableCostCount::CasterChosen {
                minimum: 0,
                maximum: None
            },
            ..
        }
    ));
    let parsed = frame("As an additional cost to cast this spell, discard a card at random.")
        .expect("a random discard");
    assert!(matches!(
        parsed.branches[0].actions[0],
        AdditionalCostActionNode::DiscardAtRandom { count: 1, .. }
    ));
}

/// The reduction is the shared casting-reduction reader's; its `this way`
/// count restates the frame's payer-chosen number (`costChosenAmount`).
#[test]
fn payment_scaled_reduction_restates_its_payment() {
    let chosen = || NumericExpression::Quantity(Box::new(NumericQuantity::CostChosenAmount));
    let parsed = frame(
        "As an additional cost to cast this spell, you may exile any number of black cards from your hand. This spell costs {2} less to cast for each card exiled this way.",
    )
    .expect("a scaled reduction");
    let reduction = parsed.reduction.expect("the reduction");
    assert!(matches!(
        reduction.subject,
        CastingReductionSubject::CurrentSpell
    ));
    assert_eq!(
        reduction.amount,
        NumericExpression::multiply(NumericExpression::from(2_i64), chosen())
    );
    let parsed = frame(
        "As an additional cost to cast this spell, you may sacrifice any number of creatures. This spell costs {1} less to cast for each creature sacrificed this way.",
    )
    .expect("a creature-type noun");
    assert_eq!(parsed.reduction.expect("the reduction").amount, chosen());
    for (text, state) in [
        (
            "As an additional cost to cast this spell, you may exile any number of black cards from your hand. This spell costs {2} less to cast for each card discarded this way.",
            "query.zone.relation",
        ),
        (
            "As an additional cost to cast this spell, you may sacrifice any number of creatures. This spell costs {2} less to cast for each artifact sacrificed this way.",
            "query.zone.relation",
        ),
        (
            "As an additional cost to cast this spell, discard a card. This spell costs {2} less to cast for each card discarded this way.",
            "query.zone.relation",
        ),
    ] {
        let failure = frame(text).expect_err(text);
        assert_eq!(failure.state, state, "{text}");
    }
}
