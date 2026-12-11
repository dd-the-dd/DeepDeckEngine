//! The optional-cost lowering names every reader of the paid object by the
//! binding the runtime records when the cost is paid, and only those: a
//! reader of an instruction's own result keeps its producer binding.
use super::*;

fn reader(binding: &str) -> Value {
    json!({"kind": "powerOf", "object": {"kind": "singleBoundObject", "binding": binding}})
}

#[test]
fn paid_object_readers_are_rebound_and_reported() {
    let pending = action_result_binding(PRIOR_STEP_RESULT_OFFSET + RESOLUTION_COST_PRODUCER);
    let mut effects = vec![json!({
        "kind": "dealDamage",
        "amount": reader(&pending),
        "recipient": {"kind": "chosenTarget", "id": "anyTarget"},
    })];
    assert!(bind_resolution_cost_readers(&mut effects));
    assert_eq!(effects[0]["amount"], reader(RESOLUTION_COST_PAID_OBJECT));
}

#[test]
fn other_action_results_are_left_to_their_producers() {
    let own = action_result_binding(0);
    let crossed = action_result_binding(PRIOR_STEP_RESULT_OFFSET);
    let mut effects = vec![
        json!({"kind": "gainLife", "amount": reader(&own)}),
        json!({"kind": "gainLife", "amount": reader(&crossed)}),
    ];
    let before = effects.clone();
    assert!(!bind_resolution_cost_readers(&mut effects));
    assert_eq!(effects, before);
}
