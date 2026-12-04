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

pub(in crate::oracle::canonical) fn lower_resource_life_payment(
    cost: &PayLifeCostNode,
    payer: ResourcePaymentPayer,
) -> Value {
    // `pay half your life, rounded up` (CR 107.1a, 119.4): the activating
    // controller's life total as the cost is paid, halved with the stated
    // rounding by the shared numeric lowering. Another payer has no share
    // route: its amount stays unlowered and the runtime refuses it.
    let amount = match (cost.share, payer) {
        (None, _) => integer(cost.amount),
        (Some(rounding), ResourcePaymentPayer::ActivationController) => {
            lower_numeric_expression(&NumericExpression::Divide {
                left: Box::new(NumericExpression::PlayerFact {
                    player: LocalPlayerReference::Controller,
                    fact: PlayerNumericFact::LifeTotal,
                }),
                right: Box::new(NumericExpression::from(2)),
                rounding,
            })
            .unwrap_or(Value::Null)
        }
        (Some(_), ResourcePaymentPayer::WardTargetingPlayer) => Value::Null,
    };
    let mut value = json!({"kind":"payLife","amount":amount});
    if matches!(payer, ResourcePaymentPayer::ActivationController) {
        value["player"] = controller();
    }
    value
}

/// `payPlayerCounters`: the payer removes N counters of one kind from
/// themself (CR 107.14 for `{E}`). An activation names its controller; a
/// resolution cost program is paid by its enclosing program's player.
pub(in crate::oracle::canonical) fn lower_resource_player_counter_payment(
    cost: &PlayerCounterPaymentNode,
    payer: Option<ResourcePaymentPayer>,
) -> Value {
    let mut value = json!({
        "kind": "payPlayerCounters",
        "counter": cost.counter.as_str(),
        "count": integer(cost.count),
    });
    if matches!(payer, Some(ResourcePaymentPayer::ActivationController)) {
        value["player"] = controller();
    }
    value
}

pub(in crate::oracle::canonical) fn lower_resource_payment(
    cost: &ResourcePaymentNode,
    payer: ResourcePaymentPayer,
) -> Value {
    match cost {
        ResourcePaymentNode::Mana(cost) => lower_resource_mana_payment(cost),
        ResourcePaymentNode::Life(cost) => lower_resource_life_payment(cost, payer),
        ResourcePaymentNode::PlayerCounters(cost) => {
            lower_resource_player_counter_payment(cost, Some(payer))
        }
    }
}

#[cfg(test)]
#[path = "resource_payment_tests.rs"]
mod tests;
