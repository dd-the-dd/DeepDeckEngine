use serde_json::Value;

/// Validates the representations of the atomic `payMana` cost: a fixed
/// Oracle mana string, a generic amount computed from one numeric
/// expression, or both (`{X}{R}`: the chosen X as generic mana plus the
/// fixed symbols).
pub(super) fn mana_cost_supported(
    cost: &Value,
    fixed_supported: impl FnOnce(&str) -> bool,
    numeric_supported: impl FnOnce(&Value) -> bool,
) -> bool {
    match (
        cost.get("manaCost").and_then(Value::as_str),
        cost.get("genericAmount").filter(|value| !value.is_null()),
    ) {
        (Some(fixed), None) => fixed_supported(fixed),
        (None, Some(amount)) => numeric_supported(amount),
        (Some(fixed), Some(amount)) => fixed_supported(fixed) && numeric_supported(amount),
        _ => false,
    }
}

/// Materializes a payable Oracle mana cost at resolution. Dynamic amounts are
/// generic mana and clamp below zero, matching other numeric payment costs.
pub(super) fn resolve_mana_cost(
    cost: &Value,
    evaluate_numeric: impl FnOnce(&Value) -> Option<i32>,
) -> Option<String> {
    match (
        cost.get("manaCost").and_then(Value::as_str),
        cost.get("genericAmount").filter(|value| !value.is_null()),
    ) {
        (Some(fixed), None) => Some(fixed.to_string()),
        (None, Some(amount)) => Some(format!("{{{}}}", evaluate_numeric(amount)?.max(0))),
        (Some(fixed), Some(amount)) => {
            Some(format!("{{{}}}{fixed}", evaluate_numeric(amount)?.max(0)))
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "optional_payment_tests.rs"]
mod tests;
