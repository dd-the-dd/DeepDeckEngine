use super::*;
use crate::oracle::syntax::recognize_entities;

fn ward_cost(text: &str, form: ActingSubject) -> MachineResult<WardCostNode> {
    let tokens = recognize_entities(text);
    let mut cursor = OracleTokenCursor::new("test.ward-cost", &tokens);
    let cost = recognize_ward_cost_sequence(&mut cursor, form)?;
    assert_eq!(
        cursor.peek(),
        Some("."),
        "{text}: the parent owns the period"
    );
    Ok(cost)
}

#[test]
fn dash_cost_is_the_shared_resolution_cost_sequence() {
    // Gisa: a verbless mana head and a life payment are one sequence.
    let WardCostNode::Program(ResolutionCostNode::Sequence(parts)) =
        ward_cost("{2}, Pay 2 life.", ActingSubject::CONTROLLER).unwrap()
    else {
        panic!("mana and life join one resolution cost sequence")
    };
    assert!(matches!(
        parts.as_slice(),
        [
            ResolutionCostNode::Payment(ResourcePaymentNode::Mana(_)),
            ResolutionCostNode::Payment(ResourcePaymentNode::Life(_)),
        ]
    ));
    for (text, sacrifice) in [
        ("Sacrifice a creature.", true),
        (
            "Sacrifice a legendary artifact or legendary creature.",
            true,
        ),
        ("Discard an enchantment, instant, or sorcery card.", false),
    ] {
        let cost = ward_cost(text, ActingSubject::CONTROLLER).unwrap();
        assert_eq!(
            matches!(
                cost,
                WardCostNode::Program(ResolutionCostNode::Sacrifice { .. })
            ),
            sacrifice,
            "{text}"
        );
        assert!(
            matches!(
                cost,
                WardCostNode::Program(
                    ResolutionCostNode::Sacrifice { .. } | ResolutionCostNode::DiscardCard { .. }
                )
            ),
            "{text}"
        );
    }
}

#[test]
fn life_equal_to_an_evaluated_amount_is_the_one_evaluated_ward_payment() {
    let cost = ward_cost(
        "Pay life equal to this creature's power.",
        ActingSubject::CONTROLLER,
    )
    .unwrap();
    let WardCostNode::EvaluatedLife(life) = cost else {
        panic!("an evaluated life payment")
    };
    assert_eq!(life.fixed_amount(), None);
}

#[test]
fn reminder_conjugation_reads_the_same_cost() {
    // No-code combination: a third-person reminder of a discard plus life
    // payment, reusing the shared conjugated cost list.
    for (printed, reminder) in [
        ("Discard a card.", "discards a card."),
        (
            "Sacrifice a creature and pay 2 life.",
            "sacrifices a creature and pays 2 life.",
        ),
    ] {
        let printed = ward_cost(printed, ActingSubject::CONTROLLER).unwrap();
        let reminder = ward_cost(reminder, ActingSubject::THIRD_SINGULAR).unwrap();
        assert!(printed.same_cost(&reminder), "{printed:?} / {reminder:?}");
    }
    let discard = ward_cost("Discard a card.", ActingSubject::CONTROLLER).unwrap();
    let life = ward_cost("pays 2 life.", ActingSubject::THIRD_SINGULAR).unwrap();
    assert!(!discard.same_cost(&life));
}

#[test]
fn ward_costs_without_a_payer_reading_fail_explicitly() {
    let tokens = recognize_entities("Pay X life.");
    let mut cursor = OracleTokenCursor::new("test.ward-cost-negative", &tokens);
    let failure = recognize_ward_cost_sequence(&mut cursor, ActingSubject::CONTROLLER).unwrap_err();
    // The shared life payment refuses an unannounced X before Ward sees it.
    assert_eq!(failure.state, "cost.pay-life.amount-supported");
    // The warded permanent itself, and a dangling `equal to` without operand.
    for text in [
        "Sacrifice this creature.",
        "Sacrifice this permanent.",
        "Pay life equal to.",
    ] {
        let tokens = recognize_entities(text);
        let mut cursor = OracleTokenCursor::new("test.ward-cost-negative", &tokens);
        assert!(
            recognize_ward_cost_sequence(&mut cursor, ActingSubject::CONTROLLER).is_err(),
            "{text}"
        );
    }
}
