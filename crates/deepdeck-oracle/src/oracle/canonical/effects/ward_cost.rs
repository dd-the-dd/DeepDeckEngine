//! Lowers the Ward cost (CR 702.21a) the targeting player pays as the Ward
//! trigger resolves: the shared resolution `CostProgram`, or an evaluated
//! life payment whose amount reads the warded permanent (the trigger source).
use super::super::*;

pub(in crate::oracle::canonical) fn lower_ward_cost(
    cursor: &OracleTokenCursor<'_>,
    cost: &WardCostNode,
) -> MachineResult<Value> {
    match cost {
        // The printed mana or fixed life form keeps the shared Ward payer.
        WardCostNode::Program(ResolutionCostNode::Payment(payment)) => {
            lower_payable_resource_payment(
                cursor,
                payment,
                ResourcePaymentPayer::WardTargetingPlayer,
            )
        }
        WardCostNode::Program(program) => {
            lower_resolution_cost(program).map_err(|expected| cursor.fail(expected))
        }
        // The payer is the trigger's `tryPayCost` player, never written here.
        WardCostNode::EvaluatedLife(life) => lower_numeric_expression(&life.amount)
            .map(|amount| json!({ "kind": "payLife", "amount": amount }))
            .ok_or_else(|| cursor.fail("a life amount the Ward trigger can evaluate")),
    }
}
