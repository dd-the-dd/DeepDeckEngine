//! Port of `quantities.py`: the quantity formulas carried by effect-graph edges.

use crate::cards::cast_profile::matches;
use crate::cards::rule_language::matches_card;
use crate::pynum::{pymax, pymin};
use crate::{Ir, Map, Sym, ir};

pub fn land_filter() -> Ir {
    ir!({"kind": "cardTypeContains", "value": "Land"})
}

pub fn evaluate_quantity(
    quantity: &Ir,
    library: &[Ir],
    resources: Option<&Map<Sym, f64>>,
) -> Option<f64> {
    let read = |q: &Ir| evaluate_quantity(q, library, resources);
    match quantity.kind() {
        "integer" => match quantity.find("value") {
            None => Some(0.0),
            Some(value @ (Ir::Int(_) | Ir::Float(_))) => value.num(),
            _ => None,
        },
        "revealUntil" => Some(reveal_until(quantity, library)),
        "revealTake" => {
            if library.is_empty() {
                return Some(0.0);
            }
            let count = read(quantity.get("count"))?;
            let taken = library
                .iter()
                .filter(|c| matches(c, quantity.get("take")))
                .count();
            let share = taken as f64 / library.len() as f64;
            Some(match read(quantity.get("atMost")) {
                Some(cap) => pymin(count * share, cap),
                None => count * share,
            })
        }
        "all" => resources?
            .get(&Sym::from(quantity.get("of").py_str()))
            .copied(),
        kind @ ("minimum" | "maximum") => {
            let values: Vec<Option<f64>> =
                quantity.get("operands").items().iter().map(read).collect();
            let known: Vec<f64> = values.iter().flatten().copied().collect();
            if known.is_empty() {
                return None;
            }
            if kind == "minimum" {
                return known.into_iter().reduce(pymin);
            }
            if known.len() == values.len() {
                known.into_iter().reduce(pymax)
            } else {
                None
            }
        }
        "multiply" => {
            let operands = quantity.get("operands");
            if operands.truthy() {
                product(operands.items().iter().map(read))
            } else {
                product(
                    [quantity.get("left"), quantity.get("right")]
                        .into_iter()
                        .map(read),
                )
            }
        }
        "product" => product(quantity.get("of").items().iter().map(read)),
        _ => None,
    }
}

fn product(values: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    let values: Vec<f64> = values.collect::<Option<_>>()?;
    if values.is_empty() {
        return None;
    }
    let mut result = 1.0;
    for value in values {
        result *= value;
    }
    Some(result)
}

/// The filter asked of a card (Python would raise on a filter it cannot read: false here).
fn accepted(card: &Ir, filter: &Ir) -> bool {
    matches_card(card, filter).unwrap_or(false)
}

pub fn reveal_until(quantity: &Ir, library: &[Ir]) -> f64 {
    if library.is_empty() {
        return 0.0;
    }
    let any = ir!({"kind": "any"});
    let stop = quantity.get("stop").or(&any);
    let count = quantity.get("count").num().map_or(1, |n| n as i64);
    let (matching, others): (Vec<&Ir>, Vec<&Ir>) = library.iter().partition(|c| accepted(c, stop));
    let k = matching.len() as i64;
    let count = count.min(k);
    let before = if k != 0 {
        (others.len() as i64 * count) as f64 / (k + 1) as f64
    } else {
        others.len() as f64
    };
    let track = quantity.get("track");
    if track.is_null() {
        return before + count as f64;
    }
    let share = |cards: &[&Ir]| {
        if cards.is_empty() {
            0.0
        } else {
            cards.iter().filter(|c| accepted(c, track)).count() as f64 / cards.len() as f64
        }
    };
    before * share(&others) + count as f64 * share(&matching)
}
