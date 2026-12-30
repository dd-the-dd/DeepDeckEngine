//! Port of `rule_language.py`, the part v5 uses: a card filter asked of a card.

use crate::cards::card_fields::mana_value;
use crate::cards::own_subtypes::own_subtypes;
use crate::{Ir, Sym};

/// `_field`: `card["definition"][key]` when it is there, else `card.get(key)`.
pub fn field(card: &Ir, key: &str) -> Ir {
    let definition = card.find("definition").unwrap_or(card);
    definition
        .find(key)
        .unwrap_or_else(|| card.get(key))
        .clone()
}

fn text(value: &Ir) -> Sym {
    if value.truthy() {
        value.py_str().into()
    } else {
        "".into()
    }
}

pub fn type_line(card: &Ir) -> Sym {
    text(&field(card, "typeLine"))
}

pub fn name(card: &Ir) -> Sym {
    text(&field(card, "name"))
}

pub fn stat(card: &Ir, key: &str) -> i64 {
    let held = field(card, key);
    if held.truthy() {
        held.py_str().trim().parse().unwrap_or(0)
    } else {
        0
    }
}

/// A comparison named by the IR; None for a name `OPERATORS` does not have.
pub fn compared(operator: &str, a: f64, b: f64) -> Option<bool> {
    Some(match operator {
        ">=" => a >= b,
        ">" => a > b,
        "<=" => a <= b,
        "<" => a < b,
        "==" => a == b,
        "!=" => a != b,
        _ => return None,
    })
}

/// `matches_card`: None where Python raises (a filter without the entry it needs).
pub fn matches_card(card: &Ir, expression: &Ir) -> Option<bool> {
    let value = || expression.find("value").map(|v| v.py_str().to_lowercase());
    Some(match expression.find("kind")?.text() {
        "any" => true,
        "and" => {
            let operands = expression.find("operands")?;
            if !operands.is_list() {
                return None;
            }
            for item in operands.items() {
                if !matches_card(card, item)? {
                    return Some(false);
                }
            }
            true
        }
        "or" => {
            let operands = expression.find("operands")?;
            if !operands.is_list() {
                return None;
            }
            for item in operands.items() {
                if matches_card(card, item)? {
                    return Some(true);
                }
            }
            false
        }
        "not" => !matches_card(card, expression.find("operand")?)?,
        "cardTypeContains" | "typeLineContains" => {
            type_line(card).to_lowercase().contains(&value()?)
        }
        "subtypeContains" => {
            let line = type_line(card);
            let wanted = value()?;
            let tail = line
                .split_once('—')
                .map_or("", |(_, tail)| tail)
                .to_lowercase();
            tail.split_whitespace().any(|s| s == wanted)
                || own_subtypes(&field(card, "rules"))
                    .iter()
                    .any(|s| s.to_lowercase() == wanted)
        }
        "nameEquals" => name(card).to_lowercase() == value()?,
        "isLegendary" => {
            // (a token's line begins with "Token"; the back face of a card is not what it is)
            let line = type_line(card);
            let front = line.split(" // ").next().unwrap_or_default();
            let types = front.split('—').next().unwrap_or_default();
            types.split_whitespace().any(|word| word == "Legendary")
        }
        "compare" => {
            let left = card_number(card, expression.find("left")?)?;
            let right = card_number(card, expression.find("right")?)?;
            compared(expression.find("operator")?.text(), left, right)?
        }
        _ => false,
    })
}

pub fn card_number(card: &Ir, expression: &Ir) -> Option<f64> {
    Some(match expression.find("kind")?.text() {
        "integer" => expression.find("value")?.num()?,
        "manaValueOf" => mana_value(card) as f64,
        "powerOf" => stat(card, "power") as f64,
        _ => stat(card, "toughness") as f64,
    })
}

// Not used by v5, not ported: _kind, validate_card_filter, validate_condition, _validate_compare, _validate_number, _validate_player, normalize_card_roles, _players, _cards_in, game_number, holds, zone_bonus, card_role_language
