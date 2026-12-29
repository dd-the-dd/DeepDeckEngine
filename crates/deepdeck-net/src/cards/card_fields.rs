//! Port of `card_fields.py`: a card's cost and mana value, from its compiled definition.

use crate::{Ir, Sym};

pub fn definition(value: &Ir) -> Ir {
    let candidate = value.find("definition").unwrap_or(value);
    if candidate.is_map() {
        candidate.clone()
    } else {
        value.clone()
    }
}

pub fn card_mana_cost(value: &Ir) -> Sym {
    let fields = definition(value);
    let cost = fields.get("manaCost").or(value.get("manaCost"));
    if cost.truthy() {
        cost.py_str().into()
    } else {
        "".into()
    }
}

/// `re.findall(r"\{([^}]+)\}", text)`: the symbols between braces.
pub fn symbols(text: &str) -> Vec<&str> {
    let (mut out, mut rest) = (Vec::new(), text);
    while let Some(at) = rest.find('{') {
        let after = &rest[at + 1..];
        match after.find('}') {
            Some(0) => rest = after,
            Some(end) => {
                out.push(&after[..end]);
                rest = &after[end + 1..];
            }
            None => break,
        }
    }
    out
}

/// `text.isdigit()` of an ASCII text.
pub fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

pub fn mana_value(value: &Ir) -> i64 {
    if value.is_null() {
        return 0;
    }
    let fields = definition(value);
    let mut explicit = fields.get("manaValue");
    if explicit.is_null() {
        explicit = value.get("manaValue");
    }
    if explicit.is_number() {
        return (explicit.num().unwrap_or(0.0) as i64).max(0);
    }
    let mut result = 0;
    for symbol in symbols(&card_mana_cost(value)) {
        if is_digits(symbol) {
            result += symbol.parse::<i64>().unwrap_or(0);
        } else if !matches!(symbol.to_uppercase().as_str(), "X" | "Y" | "Z") {
            result += symbol
                .split('/')
                .filter(|p| is_digits(p))
                .filter_map(|p| p.parse::<i64>().ok())
                .max()
                .unwrap_or(1);
        }
    }
    result
}
