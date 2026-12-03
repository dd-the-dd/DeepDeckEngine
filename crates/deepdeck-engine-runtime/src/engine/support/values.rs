use super::super::*;

pub(in crate::engine) fn value_kind(value: &Value) -> Option<&str> {
    value.as_object()?.get("kind")?.as_str()
}

pub(in crate::engine) fn value_contains_string(value: &Value, expected: &str) -> bool {
    match value {
        Value::String(value) => value == expected,
        Value::Array(values) => values
            .iter()
            .any(|value| value_contains_string(value, expected)),
        Value::Object(values) => values
            .values()
            .any(|value| value_contains_string(value, expected)),
        Value::Null | Value::Bool(_) | Value::Number(_) => false,
    }
}

pub(in crate::engine) fn integer_value(value: &Value) -> Option<i32> {
    if let Some(number) = value.as_i64() {
        return i32::try_from(number).ok();
    }
    if value_kind(value) == Some("integer") {
        return value["value"]
            .as_i64()
            .and_then(|number| i32::try_from(number).ok());
    }
    None
}

pub(in crate::engine) fn exact_quantity_value(value: &Value) -> Option<i32> {
    (value_kind(value) == Some("exactly"))
        .then(|| integer_value(&value["value"]))
        .flatten()
        .filter(|quantity| *quantity > 0)
}

pub(in crate::engine) fn divide_integer(left: i32, right: i32, rounding: &Value) -> Option<i32> {
    if right == 0 {
        return None;
    }
    let quotient = left.checked_div(right).unwrap_or(i32::MAX);
    let remainder = left.checked_rem(right).unwrap_or(0);
    if remainder == 0 {
        return Some(quotient);
    }
    let same_sign = (left < 0) == (right < 0);
    Some(match rounding.as_str().unwrap_or("down") {
        "up" if same_sign => quotient.saturating_add(1),
        "down" if !same_sign => quotient.saturating_sub(1),
        "up" | "down" => quotient,
        _ => return None,
    })
}

pub(in crate::engine) fn rule_contains_kind(value: &Value, expected: &str) -> bool {
    if value_kind(value) == Some(expected) {
        return true;
    }
    match value {
        Value::Array(values) => values
            .iter()
            .any(|child| rule_contains_kind(child, expected)),
        Value::Object(object) => object
            .values()
            .any(|child| rule_contains_kind(child, expected)),
        _ => false,
    }
}

pub(in crate::engine) fn count_rule_kind(value: &Value, expected: &str) -> usize {
    usize::from(value_kind(value) == Some(expected))
        + match value {
            Value::Array(values) => values
                .iter()
                .map(|child| count_rule_kind(child, expected))
                .sum(),
            Value::Object(object) => object
                .values()
                .map(|child| count_rule_kind(child, expected))
                .sum(),
            _ => 0,
        }
}
