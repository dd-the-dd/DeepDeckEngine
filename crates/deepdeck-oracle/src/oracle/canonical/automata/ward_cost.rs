//! The cost of Ward (CR 702.21a): "Whenever this permanent becomes the
//! target of a spell or ability an opponent controls, counter it unless that
//! player pays [cost]."
//!
//! ```text
//! WardCost := MANA                                 (`Ward {2}`)
//!           | "—" CostSequence                     (`Ward—Discard a card.`)
//! ```
//!
//! The cost after the em dash is the shared cost sequence (`payment_action`)
//! paid by the targeting player at resolution, so it is projected onto the
//! one shared resolution `CostProgram` (`resolution_cost`), exactly like an
//! `unless that player ...` payment. The written imperative addresses the
//! payer, so a cost paid with the warded permanent itself (`sacrifice this
//! creature`) has no Ward reading and fails.
//!
//! The one evaluated payment of Ward is `pay life equal to EXPR` (Raubahn,
//! Phyrexian Fleshgorger): the shared numeric reader's amount is evaluated
//! when the Ward trigger resolves, whose source is the warded permanent.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    ActingSubject, CostListGrammar, KeywordActionPaymentNode, NumericAtom, NumericExpression,
    PayLifeCostNode, PaymentActionNode, ResolutionCostNode, ResourcePaymentNode,
    project_resolution_cost_sequence, recognize_conjugated_cost_sequence,
};

/// What the targeting player pays to keep their spell or ability.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum WardCostNode {
    /// A resolution cost program (mana, a fixed life amount, sacrifice,
    /// discard, exile, tap, return, counters, or several joined parts).
    Program(ResolutionCostNode),
    /// `pay life equal to EXPR`, evaluated as the Ward trigger resolves.
    EvaluatedLife(PayLifeCostNode),
}

impl WardCostNode {
    /// The printed mana or life form shared by `Ward {N}` and the dash.
    pub(in crate::oracle::canonical) fn resource(payment: ResourcePaymentNode) -> Self {
        Self::Program(ResolutionCostNode::Payment(payment))
    }

    /// A reminder restates the printed cost: mana symbols compare as
    /// symbols, every other cost as its typed node.
    pub(in crate::oracle::canonical) fn same_cost(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Program(ResolutionCostNode::Payment(left)),
                Self::Program(ResolutionCostNode::Payment(right)),
            ) => left.same_resource(right),
            _ => self == other,
        }
    }

    /// Whether `paid` is the mana of this waterbend cost (CR 701.67a): the
    /// reminder of `Ward—Waterbend {N}` states the payment as `pays {N}`,
    /// then how the payer's artifacts and creatures help.
    pub(in crate::oracle::canonical) fn waterbends_for(&self, paid: &Self) -> bool {
        matches!(
            (self, paid),
            (
                Self::Program(ResolutionCostNode::KeywordAction(
                    KeywordActionPaymentNode::Waterbend { mana, .. }
                )),
                Self::Program(ResolutionCostNode::Payment(ResourcePaymentNode::Mana(paid))),
            ) if paid.same_symbols(mana)
        )
    }
}

/// Reads the cost after `Ward—` in the payer's agreement (`form`): the
/// imperative printed cost, or the reminder's `that player pays ...`.
pub(in crate::oracle::canonical) fn recognize_ward_cost_sequence(
    cursor: &mut OracleTokenCursor<'_>,
    form: ActingSubject,
) -> MachineResult<WardCostNode> {
    // The Ward cost frame, then its shared cost sequence.
    cursor.enter("keyword.ward.cost");
    cursor.enter("keyword.ward.cost-sequence");
    let sequence = recognize_conjugated_cost_sequence(
        cursor,
        CostListGrammar {
            comma: true,
            and: true,
        },
        form,
    )?;
    if let [PaymentActionNode::Pay(ResourcePaymentNode::Life(life))] = sequence.costs.as_slice()
        && life.fixed_amount().is_none()
    {
        cursor.enter("keyword.ward.cost-life-amount");
        cursor.require(
            life.amount != NumericExpression::Atom(NumericAtom::VariableX),
            "a life amount the Ward trigger evaluates (Ward announces no X)",
        )?;
        return Ok(WardCostNode::EvaluatedLife(life.clone()));
    }
    let program = project_resolution_cost_sequence(cursor, sequence)?;
    cursor.enter("keyword.ward.cost-payer");
    cursor.require(
        payer_owned(&program),
        "a cost the targeting player pays with their own resources, not the warded permanent",
    )?;
    Ok(WardCostNode::Program(program))
}

/// No part pays with the warded permanent itself: it is the Ward trigger's
/// source, which the targeting player does not control. (A payment node's
/// `you control` is already relative to the payer, CR 118.3.)
fn payer_owned(cost: &ResolutionCostNode) -> bool {
    match cost {
        ResolutionCostNode::Sequence(parts) => parts.iter().all(payer_owned),
        ResolutionCostNode::SacrificeSource | ResolutionCostNode::RemoveSourceCounters { .. } => {
            false
        }
        ResolutionCostNode::Payment(_)
        | ResolutionCostNode::Sacrifice { .. }
        | ResolutionCostNode::ChosenObjects(_)
        | ResolutionCostNode::ReturnToHand { .. }
        | ResolutionCostNode::ExilePermanent { .. }
        | ResolutionCostNode::TapObjects(_)
        | ResolutionCostNode::DiscardCard { .. }
        | ResolutionCostNode::DiscardHand
        | ResolutionCostNode::Blight { .. }
        | ResolutionCostNode::ExileCard { .. }
        | ResolutionCostNode::ScaledMana { .. }
        // Keyword actions and graveyard/library payments use the payer's own
        // permanents, graveyard and library (collect evidence CR 701.59a, waterbend
        // CR 701.67a, forage, mill).
        | ResolutionCostNode::KeywordAction(_)
        | ResolutionCostNode::Mill { .. }
        | ResolutionCostNode::ExileGraveyardTop { .. }
        | ResolutionCostNode::PutGraveyardCardsInLibrary { .. } => true,
    }
}

#[cfg(test)]
#[path = "ward_cost_tests.rs"]
mod tests;
