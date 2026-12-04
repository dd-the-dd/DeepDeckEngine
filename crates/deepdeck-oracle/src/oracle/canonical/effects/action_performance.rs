//! Which lowered primitive of one instruction records whether the
//! instruction was performed (`... . If you can't, ...`, CR 608.2c, 609.3):
//! its `bind` holds the objects it acted on.
//!
//! An instruction whose objects are chosen while it resolves is two
//! primitives (`chooseCards` of N objects, at most as many as exist, then
//! the action over that decision): the consuming action records the
//! performance (`Return an artifact card from your graveyard to your hand.
//! If you can't, draw a card.`, `That player sacrifices a creature of their
//! choice. If the player can't, ...`). A discard of exactly one card records
//! the discarded card. An impossible instruction does only as much as
//! possible (CR 609.3), so `you can't` holds when fewer than N objects were
//! acted on: an empty binding for one object, a bound count below N for
//! more (`exile two cards from your graveyard. If you can't, ...`).
use super::*;

/// The literal N of a choice count: `N`, or the `minimum(N, available)`
/// bound of a choice of at most N objects.
fn chosen_count(count: &Value) -> Option<i64> {
    let literal = |value: &Value| {
        value.as_i64().or_else(|| {
            (value["kind"] == "integer")
                .then(|| value["value"].as_i64())
                .flatten()
        })
    };
    if let Some(value) = literal(count) {
        return Some(value);
    }
    if count["kind"] != "minimum" {
        return None;
    }
    let operands = count["operands"].as_array()?;
    let literals = operands.iter().filter_map(literal).collect::<Vec<_>>();
    match literals.as_slice() {
        [value] if operands.len() == 2 => Some(*value),
        _ => None,
    }
}

/// The count of the choice `id` among `instruction`.
fn choice_count(instruction: &[Value], id: &str) -> Option<i64> {
    instruction.iter().find_map(|effect| {
        (effect["kind"] == "chooseCards" && effect["id"].as_str() == Some(id))
            .then(|| chosen_count(&effect["count"]))
            .flatten()
    })
}

/// How many objects the action `instruction[position]` acts on when its
/// instruction is performed, when that action records the performance.
pub(super) fn recorded_performance_count(instruction: &[Value], position: usize) -> Option<i64> {
    let effect = instruction.get(position)?;
    let operand = match effect["kind"].as_str() {
        Some("moveCards") => &effect["cards"],
        Some("sacrificePermanents") => &effect["objects"],
        Some("discardCards") if effect.get("cards").is_none() => {
            return effect
                .get("count")
                .and_then(chosen_count)
                .filter(|count| *count == 1);
        }
        _ => return None,
    };
    if operand["kind"] != "decisionResult" {
        return None;
    }
    choice_count(instruction, operand["decisionId"].as_str()?).filter(|count| *count >= 1)
}

/// `If you can't` over an instruction of N > 1 objects (CR 609.3): the
/// condition the shared condition lowering wrote for one object (the
/// producer's binding is empty) becomes `fewer than N objects bound`.
pub(super) fn require_full_performance(effects: &mut [Value]) {
    fn producers(value: &Value, instruction: &[Value], found: &mut Vec<(String, i64)>) {
        if let Some(items) = value.as_array() {
            for (position, item) in items.iter().enumerate() {
                if let (Some(binding), Some(count)) = (
                    item["bind"].as_str(),
                    recorded_performance_count(items, position),
                ) && count > 1
                {
                    found.push((binding.to_owned(), count));
                }
                producers(item, items, found);
            }
        } else if let Some(map) = value.as_object() {
            for child in map.values() {
                producers(child, instruction, found);
            }
        }
    }
    fn rewrite(value: &mut Value, binding: &str, count: i64) {
        if value["kind"] == "not"
            && value["operand"]["kind"] == "bindingNotEmpty"
            && value["operand"]["binding"].as_str() == Some(binding)
        {
            *value = json!({
                "kind": "compare",
                "left": {"kind": "countBoundObjects", "binding": binding},
                "operator": "<",
                "right": {"kind": "integer", "value": count},
            });
            return;
        }
        match value {
            Value::Object(map) => map
                .values_mut()
                .for_each(|child| rewrite(child, binding, count)),
            Value::Array(items) => items
                .iter_mut()
                .for_each(|child| rewrite(child, binding, count)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    let tree = Value::Array(effects.to_vec());
    producers(&tree, &[], &mut found);
    for effect in effects.iter_mut() {
        for (binding, count) in &found {
            rewrite(effect, binding, *count);
        }
    }
}
