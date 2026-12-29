//! `put a KIND counter on each of those creatures you don't control`: the
//! members of a set fixed by an earlier action, kept by their controller
//! while the counters are put (CR 109.4, 608.2c). The restriction is a
//! condition of each member's pass of the shared object iteration, whose
//! passes are one simultaneous event.
use super::super::*;

/// `None` refuses what the iteration cannot represent: listed or chosen
/// kinds, an amount relative to each recipient (`null` here), a scalar
/// object, or a controller other than the ability's own.
pub(super) fn lower_member_controller_counters(
    node: &PutCountersOnObjectEffectNode,
    scope: ObjectControllerScope,
    objects: Value,
    amount: &Value,
    binding: &str,
) -> Option<Value> {
    if !matches!(node.kinds, CounterKindsNode::Single)
        || amount.is_null()
        || !matches!(
            objects["kind"].as_str(),
            Some("chosenTargets" | "boundObjects" | "decisionResult")
        )
    {
        return None;
    }
    let member = json!({ "kind": "boundValue", "id": binding });
    let controlled = json!({
        "kind": "playersEqual",
        "left": { "kind": "controllerOf", "object": member },
        "right": controller(),
    });
    let condition = match scope {
        ObjectControllerScope::AbilityController => controlled,
        ObjectControllerScope::NotAbilityController => {
            json!({ "kind": "not", "operand": controlled })
        }
        _ => return None,
    };
    Some(json!({
        "kind": "forEachObject",
        "objects": objects,
        "bind": binding,
        "effects": [{
            "kind": "conditional",
            "condition": condition,
            "then": [{
                "kind": "putCounters",
                "permanent": member,
                "counter": node.counter.as_str(),
                "count": amount,
            }],
            "else": [],
        }],
    }))
}
