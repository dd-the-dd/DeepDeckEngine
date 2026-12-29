//! Port of `repeated_process.py`: a process that may start over.

use crate::{Ir, Map, Marking, Sym, Transition, ir, sym};

/// The colour a card in play adds to all the others.
pub const CHOSEN: &str = "chosen";

/// One pass: the cards milled, and the least number of them that must share a trait.
#[derive(Clone, Debug)]
pub struct Process {
    pub count: i64,
    pub common: i64,
    pub trait_: Option<Sym>,
    pub where_: Ir,
    pub then: Vec<Ir>,
}

pub fn processes(definition: &Ir) -> Vec<(i64, Ir)> {
    let kept = definition.get("processes");
    let mut out = Vec::new();
    for (index, rule) in definition.get("rules").items().iter().enumerate() {
        let effects = rule.get("effects").items();
        let own: Vec<&Ir> = effects
            .iter()
            .filter(|e| e.kind() == "repeatableProcess")
            .collect();
        if let Some(process) = kept.find(&index.to_string()) {
            out.push((index as i64, process.clone()));
        } else if effects.len() == 1 && own.len() == 1 {
            out.push((index as i64, own[0].clone()));
        }
    }
    out
}

fn repeats(effect: &Ir) -> bool {
    effect.repr().contains("'repeatProcess'")
}

pub fn read_process(process: &Ir) -> Option<Process> {
    let effects: Vec<&Ir> = process
        .get("effects")
        .items()
        .iter()
        .filter(|e| e.is_map())
        .collect();
    let mills: Vec<&Ir> = effects
        .iter()
        .copied()
        .filter(|e| e.kind() == "mill" && e.get("bind").truthy())
        .collect();
    let asks: Vec<&Ir> = effects.iter().copied().filter(|e| repeats(e)).collect();
    if mills.len() != 1
        || asks.len() != 1
        || !std::ptr::eq(asks[0], *effects.last()?)
        || asks[0].kind() != "conditional"
        || asks[0].get("else").truthy()
    {
        return None;
    }
    let count = mills[0].get("count");
    let test = asks[0].get("condition");
    let (left, right) = (test.get("left"), test.get("right"));
    let (mut objects, mut where_) = (left.get("objects"), Ir::Null);
    if objects.kind() == "filterObjects" {
        where_ = objects.get("where").clone();
        objects = objects.get("objects");
    }
    let common = right.get("value").num().unwrap_or(0.0) as i64;
    if count.kind() != "integer"
        || test.kind() != "compare"
        || test.get("operator").text() != ">="
        || right.kind() != "integer"
        || common < 1
        || *objects != ir!({"kind": "boundObjects", "binding": mills[0].get("bind")})
    {
        return None;
    }
    let trait_ = if left.kind() == "countObjects" {
        None
    } else if left.kind() == "aggregateObjects"
        && left.get("function").text() == "mostCommon"
        && matches!(left.get("property").text(), "colors" | "cardTypes")
    {
        left.get("property").sym()
    } else {
        return None;
    };
    let then = asks[0]
        .get("then")
        .items()
        .iter()
        .filter(|e| e.kind() != "repeatProcess")
        .cloned()
        .collect();
    Some(Process {
        count: count.get("value").num()? as i64,
        common,
        trait_,
        where_,
        then,
    })
}

pub fn passes_again(milled: &[Sym], again: &Ir, painted: bool) -> bool {
    let mut shared: Map<Sym, i64> = Map::default();
    for name in milled {
        for held in again.get("traits").get(name).items() {
            *shared.entry(held.py_str().into()).or_insert(0) += 1;
        }
        if painted {
            *shared.entry(CHOSEN.into()).or_insert(0) += 1;
        }
    }
    shared.values().copied().max().unwrap_or(0) >= again.get("common").num().unwrap_or(0.0) as i64
}

fn comb(n: i64, k: i64) -> i128 {
    if k < 0 || k > n {
        return 0;
    }
    (0..k.min(n - k)).fold(1_i128, |held, i| {
        held * i128::from(n - i) / i128::from(i + 1)
    })
}

pub fn again_odds(marking: &Marking, t: &Transition) -> f64 {
    let again = t.told("again");
    let library = sym!("lib:{}:", again.get("of").py_str());
    let mut groups: Map<Vec<Sym>, i64> = Map::default();
    for (place, held) in marking.iter() {
        if held >= 1.0
            && let Some(name) = place.as_str().strip_prefix(library.as_str())
        {
            let traits: Vec<Sym> = again
                .get("traits")
                .get(name)
                .items()
                .iter()
                .map(|t| t.py_str().into())
                .collect();
            *groups.entry(traits).or_insert(0) += held as i64;
        }
    }
    let size: i64 = groups.values().sum();
    let count = again.get("count").num().unwrap_or(0.0) as i64;
    let common = again.get("common").num().unwrap_or(0.0) as i64;
    if size < count {
        return 0.5; // (nothing known of the library)
    }
    let mut held_by: Vec<(Vec<Sym>, i64)> = groups.into_iter().collect();
    held_by.sort();

    // The ways to take `left` cards of the groups from the i-th on without the test ever passing.
    fn failing(
        held_by: &[(Vec<Sym>, i64)],
        common: i64,
        left: i64,
        shared: &Map<Sym, i64>,
    ) -> i128 {
        if left == 0 {
            return 1;
        }
        let Some(((traits, copies), rest)) = held_by.split_first() else {
            return 0;
        };
        let mut total = 0;
        for k in 0..=left.min(*copies) {
            let mut after = shared.clone();
            let mut once: Vec<Sym> = Vec::new();
            for held in traits {
                if k > 0 && !once.contains(held) {
                    once.push(*held);
                    *after.entry(*held).or_insert(0) += k;
                }
            }
            if after.values().copied().max().unwrap_or(0) < common {
                total += comb(*copies, k) * failing(rest, common, left - k, &after);
            }
        }
        total
    }

    let stops = failing(&held_by, common, count, &Map::default()) as f64 / comb(size, count) as f64;
    if t.told("passes").truthy() {
        1.0 - stops
    } else {
        stops
    }
}

pub fn colours_every_card(rule: &Ir) -> bool {
    if rule.get("condition").truthy() {
        return false;
    }
    let outside = ir!({"kind": "cardsOutsideBattlefield"});
    rule.get("modifiers").items().iter().any(|modifier| {
        let empty = Ir::empty();
        let cards = if modifier.kind() == "addCardColors" {
            modifier.get("cards").or(&empty)
        } else {
            &empty
        };
        let sets = cards.get("sets");
        if sets.truthy() {
            sets.items().contains(&outside)
        } else {
            *cards == outside
        }
    })
}
