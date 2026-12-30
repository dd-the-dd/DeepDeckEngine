//! Resource mechanics shared by activation and keyword consumers. Payer roles
//! remain explicit: Ward's targeting player is bound by the trigger runtime.
use super::super::*;

#[derive(Clone, Copy)]
pub(in crate::oracle::canonical) enum ResourcePaymentPayer {
    ActivationController,
    WardTargetingPlayer,
}

pub(in crate::oracle::canonical) fn lower_resource_mana_payment(cost: &ManaCostNode) -> Value {
    json!({"kind":"payMana","manaCost":cost.as_oracle_cost()})
}

/// `{1} for each ...` is the written cost paid once per counted object
/// (`times`); `{2} plus an additional {1} for each ...` is one generic
/// amount, base plus the additional amount per counted object (CR 107.3).
/// `None` when the count or a generic amount has no typed lowering.
pub(in crate::oracle::canonical) fn lower_scaled_mana_payment(
    base: Option<&ManaCostNode>,
    per: &ManaCostNode,
    count: &NumericExpression,
) -> Option<Value> {
    let Some(base) = base else {
        return Some(json!({
            "kind": "payMana",
            "manaCost": per.as_oracle_cost(),
            "times": lower_numeric_expression(count)?,
        }));
    };
    let amount = NumericExpression::add(
        base.generic_payment_expression()?,
        NumericExpression::multiply(per.generic_payment_expression()?, count.clone()),
    );
    Some(json!({
        "kind": "payMana",
        "genericAmount": lower_numeric_expression(&amount)?,
    }))
}

/// A life payment (CR 119.4). An evaluated amount (`pay half your life,
/// rounded up`, CR 107.1a) is the shared numeric lowering of its
/// expression, whose `your` is the activating controller; Ward's targeting
/// player pays only a fixed amount. `None` when the payer cannot pay the
/// amount as written, which the parent refuses.
pub(in crate::oracle::canonical) fn lower_resource_life_payment(
    cost: &PayLifeCostNode,
    payer: ResourcePaymentPayer,
) -> Option<Value> {
    let amount = match (cost.fixed_amount(), payer) {
        (Some(amount), _) => integer(amount),
        (None, ResourcePaymentPayer::ActivationController) => {
            lower_numeric_expression(&cost.amount)?
        }
        (None, ResourcePaymentPayer::WardTargetingPlayer) => return None,
    };
    let mut value = json!({"kind":"payLife","amount":amount});
    if matches!(payer, ResourcePaymentPayer::ActivationController) {
        value["player"] = controller();
    }
    Some(value)
}

/// `payPlayerCounters`: the payer removes N counters of one kind from
/// themself (CR 107.14 for `{E}`). An activation names its controller; a
/// resolution cost program is paid by its enclosing program's player. Only
/// an activation announces the X it pays; `None` for X anywhere else.
pub(in crate::oracle::canonical) fn lower_resource_player_counter_payment(
    cost: &PlayerCounterPaymentNode,
    payer: Option<ResourcePaymentPayer>,
) -> Option<Value> {
    let activation = matches!(payer, Some(ResourcePaymentPayer::ActivationController));
    let count = match cost.count {
        NumericAtom::Integer(count) => integer(count),
        NumericAtom::VariableX if activation => {
            json!({ "kind": "decisionResult", "decisionId": "xValue" })
        }
        NumericAtom::VariableX => return None,
    };
    let mut value = json!({
        "kind": "payPlayerCounters",
        "counter": cost.counter.as_str(),
        "count": count,
    });
    if activation {
        value["player"] = controller();
    }
    Some(value)
}

/// One resource payment for `payer`; `None` when that payer cannot pay the
/// amount as written (`lower_resource_life_payment`).
pub(in crate::oracle::canonical) fn lower_resource_payment(
    cost: &ResourcePaymentNode,
    payer: ResourcePaymentPayer,
) -> Option<Value> {
    Some(match cost {
        ResourcePaymentNode::Mana(cost) => lower_resource_mana_payment(cost),
        ResourcePaymentNode::Life(cost) => lower_resource_life_payment(cost, payer)?,
        ResourcePaymentNode::PlayerCounters(cost) => {
            lower_resource_player_counter_payment(cost, Some(payer))?
        }
    })
}

/// `lower_resource_payment` in a parent that refuses a payment its payer
/// cannot make.
pub(in crate::oracle::canonical) fn lower_payable_resource_payment(
    cursor: &OracleTokenCursor<'_>,
    cost: &ResourcePaymentNode,
    payer: ResourcePaymentPayer,
) -> MachineResult<Value> {
    lower_resource_payment(cost, payer)
        .ok_or_else(|| cursor.fail("a resource payment its payer can make as written"))
}

#[cfg(test)]
#[path = "resource_payment_tests.rs"]
mod tests;
