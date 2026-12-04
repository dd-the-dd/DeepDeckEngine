use super::*;
use crate::oracle::syntax::recognize_entities;

#[test]
fn shared_resource_lowerer_keeps_activation_controller_and_ward_payer_distinct() {
    let tokens = recognize_entities("Pay 3 life");
    let mut cursor = OracleTokenCursor::new("test.resource-lowering", &tokens);
    let payment = recognize_resource_payment(&mut cursor).unwrap();
    assert_eq!(
        lower_resource_payment(&payment, ResourcePaymentPayer::WardTargetingPlayer),
        Some(json!({"kind":"payLife","amount":{"kind":"integer","value":3}}))
    );
    assert_eq!(
        lower_resource_payment(&payment, ResourcePaymentPayer::ActivationController),
        Some(json!({"kind":"payLife","player":controller(),"amount":{"kind":"integer","value":3}}))
    );
    let ResourcePaymentNode::Life(life) = payment else {
        panic!("life payment")
    };
    assert_eq!(
        super::super::super::lower_local_activation_cost(&LocalActivationCostNode::PayLife(
            life.clone()
        ))
        .ok(),
        lower_resource_life_payment(&life, ResourcePaymentPayer::ActivationController)
    );
}

/// `pay half your life, rounded up` (CR 107.1a): the amount is the shared
/// numeric expression over the activating controller's life; Ward's
/// targeting player has no route for it, so that payer is refused rather
/// than given an unlowered amount.
#[test]
fn an_evaluated_life_amount_lowers_only_for_the_activating_controller() {
    let life = PayLifeCostNode {
        amount: NumericExpression::Divide {
            left: Box::new(NumericExpression::PlayerFact {
                player: LocalPlayerReference::Controller,
                fact: PlayerNumericFact::LifeTotal,
            }),
            right: Box::new(NumericExpression::from(2)),
            rounding: NumericRounding::Up,
        },
    };
    assert_eq!(life.fixed_amount(), None);
    let lowered = lower_resource_life_payment(&life, ResourcePaymentPayer::ActivationController)
        .expect("the activating controller pays half their life");
    assert_eq!(lowered["player"], controller());
    assert_eq!(lowered["amount"]["kind"], "divide", "{lowered:#}");
    assert_eq!(
        lower_resource_life_payment(&life, ResourcePaymentPayer::WardTargetingPlayer),
        None
    );
}

#[test]
fn mana_resource_lowering_preserves_old_ward_and_activation_ir() {
    let tokens = recognize_entities("{2}{W}");
    let mut cursor = OracleTokenCursor::new("test.mana-resource-lowering", &tokens);
    let payment = recognize_resource_payment(&mut cursor).unwrap();
    let expected = json!({"kind":"payMana","manaCost":"{2}{W}"});
    assert_eq!(
        lower_resource_payment(&payment, ResourcePaymentPayer::WardTargetingPlayer),
        Some(expected.clone())
    );
    assert_eq!(
        lower_resource_payment(&payment, ResourcePaymentPayer::ActivationController),
        Some(expected)
    );
}

/// A life amount no payment program represents is a typed refusal of the
/// parent, never a panic: the activation lowering names the missing
/// payment, and a resolution cost refuses an evaluated life amount.
#[test]
fn unlowerable_life_amounts_are_typed_refusals() {
    let unbound = PayLifeCostNode {
        amount: NumericExpression::CountersOnRecipient {
            counter: crate::oracle::counter_name::CounterName::from_parts(["charge"])
                .expect("a counter name"),
        },
    };
    assert_eq!(
        super::super::super::lower_local_activation_cost(&LocalActivationCostNode::PayLife(
            unbound.clone()
        )),
        Err("a life amount the activating controller pays as written")
    );
    let half = PayLifeCostNode {
        amount: NumericExpression::Divide {
            left: Box::new(NumericExpression::PlayerFact {
                player: LocalPlayerReference::Controller,
                fact: PlayerNumericFact::LifeTotal,
            }),
            right: Box::new(NumericExpression::from(2)),
            rounding: NumericRounding::Up,
        },
    };
    assert!(
        lower_resolution_cost(&ResolutionCostNode::Payment(ResourcePaymentNode::Life(
            half
        )))
        .is_err()
    );
    assert_eq!(
        lower_resolution_cost(&ResolutionCostNode::Payment(ResourcePaymentNode::Life(
            PayLifeCostNode::fixed(2)
        ))),
        Ok(json!({ "kind": "payLife", "amount": { "kind": "integer", "value": 2 } }))
    );
}
