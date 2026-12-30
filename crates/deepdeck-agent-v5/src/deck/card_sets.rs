//! Port of `card_sets.py`: whether the cards chosen are a set the Engine admits.

use deepdeck_net::{Ir, Set, Sym};

const SEARCH_BUDGET: i64 = 20_000;

pub fn constraints_of(choice: &Ir) -> Vec<Ir> {
    choice
        .get("setConstraints")
        .items()
        .iter()
        .filter(|each| each.is_map())
        .cloned()
        .collect()
}

fn one_value_each(members: &[&Ir], used: &mut Vec<Ir>) -> bool {
    let Some((first, rest)) = members.split_first() else {
        return true;
    };
    first.items().iter().any(|value| {
        if used.contains(value) {
            return false;
        }
        used.push(value.clone());
        let found = one_value_each(rest, used);
        used.pop();
        found
    })
}

fn one_admits(constraint: &Ir, ids: &[Sym]) -> bool {
    let (kind, values) = (constraint.kind(), constraint.get("values"));
    if kind == "sharedValue" && constraint.get("onlyBetweenCards").truthy() && ids.len() < 2 {
        return true;
    }
    // a card whose value cannot be read is never part of a constrained set
    let Some(read) = ids
        .iter()
        .map(|i| values.find(i))
        .collect::<Option<Vec<&Ir>>>()
    else {
        return false;
    };
    let bound = || constraint.get("value").num().unwrap_or(0.0).trunc();
    let total = || read.iter().filter_map(|v| v.num()).fold(0.0, |s, v| s + v);
    let distinct = || read.iter().copied().collect::<Set<&Ir>>().len();
    match kind {
        "distinctValues" => distinct() == read.len(),
        "equalValues" => distinct() <= 1,
        "totalAtMost" => total() <= bound(),
        "totalAtLeast" => total() >= bound(),
        "sharedValue" => read.first().is_some_and(|first| {
            first
                .items()
                .iter()
                .any(|v| read[1..].iter().all(|other| other.items().contains(v)))
        }),
        "oneValueEach" => one_value_each(&read, &mut vec![]),
        "distinctValueCountAtLeast" => {
            read.iter()
                .flat_map(|m| m.items())
                .collect::<Set<&Ir>>()
                .len() as f64
                >= bound()
        }
        _ => true, // a kind this version does not know: the Engine has the last word
    }
}

/// Whether the cards are a legal set for every constraint the choice states.
pub fn admits(choice: &Ir, ids: &[Sym]) -> bool {
    choice
        .get("setConstraints")
        .items()
        .iter()
        .filter(|each| each.is_map())
        .all(|each| one_admits(each, ids))
}

/// Whether more cards may still make a legal set of these.
fn may_be_completed(constraint: &Ir, ids: &[Sym]) -> bool {
    match constraint.kind() {
        "totalAtLeast" | "distinctValueCountAtLeast" => true,
        "totalAtMost"
            if constraint
                .get("values")
                .entries()
                .iter()
                .any(|(_, v)| v.num().is_some_and(|n| n < 0.0)) =>
        {
            true
        }
        _ => ids.is_empty() || one_admits(constraint, ids),
    }
}

/// The same for every constraint the choice states.
pub fn may_grow(choice: &Ir, ids: &[Sym]) -> bool {
    choice
        .get("setConstraints")
        .items()
        .iter()
        .filter(|each| each.is_map())
        .all(|each| may_be_completed(each, ids))
}

/// `legal_set`'s search of a set of one size.
struct Search<'a> {
    choice: &'a Ir,
    stated: Vec<Ir>,
    order: Vec<Sym>,
    budget: i64,
}

impl Search<'_> {
    fn fits(&self, ids: &[Sym]) -> bool {
        self.stated.iter().all(|each| may_be_completed(each, ids))
    }
    fn of(&mut self, chosen: &mut Vec<Sym>, start: usize, size: usize) -> Option<Vec<Sym>> {
        if chosen.len() == size {
            return admits(self.choice, chosen).then(|| chosen.clone());
        }
        for index in start..(self.order.len() + chosen.len() + 1).saturating_sub(size) {
            if self.budget <= 0 {
                return None;
            }
            self.budget -= 1;
            chosen.push(self.order[index]);
            let found = if self.fits(chosen) {
                self.of(chosen, index + 1, size)
            } else {
                None
            };
            chosen.pop();
            if found.is_some() {
                return found;
            }
        }
        None
    }
}

/// `wanted` when the choice admits it; otherwise the set closest to it that the choice admits: the cards of `preferred`, best
/// first, that go together. `wanted` as it is when no legal set was found.
pub fn legal_set(choice: &Ir, wanted: &[Sym], preferred: &[Sym]) -> Vec<Sym> {
    let stated = constraints_of(choice);
    if stated.is_empty() || admits(choice, wanted) {
        return wanted.to_vec();
    }
    let order: Vec<Sym> = wanted
        .iter()
        .chain(preferred)
        .copied()
        .collect::<Set<Sym>>()
        .into_iter()
        .collect();
    let count = |key: &str, default: usize| {
        choice
            .find(key)
            .map_or(default as i64, |n| n.num().unwrap_or(0.0) as i64)
            .max(0) as usize
    };
    let minimum = count("minimum", 0);
    let maximum = order.len().min(minimum.max(count("maximum", order.len())));
    let mut search = Search {
        choice,
        stated,
        order,
        budget: SEARCH_BUDGET,
    };
    let mut kept: Vec<Sym> = Vec::new();
    for card in search.order.clone() {
        if kept.len() >= maximum || kept.len() >= minimum.max(wanted.len()) && admits(choice, &kept)
        {
            break;
        }
        kept.push(card);
        if !search.fits(&kept) {
            kept.pop();
        }
    }
    if kept.len() >= minimum && admits(choice, &kept) {
        return kept;
    }
    let aim = maximum.min(minimum.max(wanted.len()));
    (minimum..=aim)
        .rev()
        .chain(aim + 1..=maximum)
        .find_map(|size| search.of(&mut vec![], 0, size))
        .unwrap_or_else(|| wanted.to_vec())
}
