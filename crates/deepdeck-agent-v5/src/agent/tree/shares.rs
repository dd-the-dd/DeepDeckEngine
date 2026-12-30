//! The ways to share an amount of mana between colours, one after the other, in the order they are worth trying: for each lot of
//! cards of my hand a way that pays for it, the dearest lots first; then the others. None is left out.

use deepdeck_net::cards::readers::mana_value;
use deepdeck_net::{Ir, Map, Set};
use std::cmp::Reverse;

/// How many units of each type.
type Counts = Vec<usize>;

/// How many ways there are to share so many units between so many types.
pub(super) fn ways(types: usize, units: usize) -> f64 {
    // (Pascal's rule, a factor at a time)
    let more = |ways: f64, i: usize| ways * (units + i) as f64 / i as f64;
    (1..types).fold(1.0, more).round()
}

/// Every way, each made as it is asked for.
fn every(types: usize, units: usize) -> impl Iterator<Item = Counts> {
    let first = (types > 0).then(|| {
        let mut all = vec![0; types];
        all[0] = units;
        all
    });
    std::iter::successors(first, move |counts| {
        let (last, before) = counts.split_last()?;
        let from = before.iter().rposition(|n| *n > 0)?;
        let mut next = counts.clone();
        next[types - 1] = 0;
        next[from] -= 1;
        next[from + 1] = last + 1;
        Some(next)
    })
}

/// The ways to share `left` units between `types`, `taken` beside them.
pub(super) fn in_order(
    cards: &[Ir],
    taken: &str,
    types: &[String],
    left: usize,
) -> impl Iterator<Item = Vec<String>> {
    let asks = |card: &Ir| -> Vec<String> {
        let cost = card.get("manaCost").py_str();
        let symbols = cost.split(['{', '}']);
        let coloured = symbols.filter(|s| ["W", "U", "B", "R", "G"].contains(s));
        coloured.map(str::to_string).collect()
    };
    let mut lots: Vec<(Vec<String>, f64)> = vec![];
    for (i, card) in cards.iter().enumerate() {
        lots.push((asks(card), mana_value(card)));
        for other in &cards[i + 1..] {
            let both = [asks(card), asks(other)].concat();
            lots.push((both, mana_value(card) + mana_value(other)));
        }
    }
    let had = |colour: &str| taken.matches(colour).count();
    // what each lot still asks of each type; none when these units cannot pay for it
    let lots: Vec<(Counts, f64)> = lots
        .into_iter()
        .filter_map(|(asked, worth)| {
            let owed = |colour: &String| {
                let asked = asked.iter().filter(|c| *c == colour).count();
                asked.saturating_sub(had(colour))
            };
            let payable = asked.iter().all(|c| types.contains(c) || owed(c) == 0);
            let owed: Counts = types.iter().map(owed).collect();
            (payable && owed.iter().sum::<usize>() <= left).then_some((owed, worth))
        })
        .collect();
    // for each lot what it asks, the rest spread over the types; and nothing asked, all spread
    let nothing = vec![0; types.len()];
    let asked = lots.iter().map(|(owed, _)| owed).chain([&nothing]);
    let mut made: Vec<Counts> = asked
        .map(|owed| {
            let mut counts = owed.clone();
            for _ in owed.iter().sum::<usize>()..left {
                if let Some(fewest) = counts.iter_mut().min_by_key(|n| **n) {
                    *fewest += 1;
                }
            }
            counts
        })
        .filter(|counts| !counts.is_empty())
        .collect();
    let kinds = |counts: &Counts| counts.iter().filter(|n| **n > 0).count();
    made.sort_by_key(|counts| Reverse(kinds(counts)));
    let paid = |counts: &Counts| -> Vec<bool> {
        let pays = |owed: &Counts| owed.iter().zip(counts).all(|(owed, n)| owed <= n);
        lots.iter().map(|(owed, _)| pays(owed)).collect()
    };
    // of those that pay for the same cards, one goes first, the one with the most types
    let mut alike: Map<Vec<bool>, usize> = Map::default();
    let mut ranked: Vec<(usize, f64, Counts)> = made
        .into_iter()
        .map(|counts| {
            let paid = paid(&counts);
            let bought = lots.iter().zip(&paid).filter(|(_, paid)| **paid);
            let dearest = bought.map(|((_, worth), _)| *worth).fold(0.0, f64::max);
            let before = alike.entry(paid).or_insert(0);
            *before += 1;
            (*before, dearest, counts)
        })
        .collect();
    ranked.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));
    let mut seen: Set<Counts> = Set::default();
    let ranked: Vec<Counts> = ranked
        .into_iter()
        .map(|(_, _, counts)| counts)
        .filter(|counts| seen.insert(counts.clone()))
        .collect();
    let others = every(types.len(), left).filter(move |counts| !seen.contains(counts));
    let types = types.to_vec();
    ranked.into_iter().chain(others).map(move |counts| {
        let units = types.iter().zip(counts);
        units.flat_map(|(kind, n)| vec![kind.clone(); n]).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use deepdeck_net::ir;

    #[test]
    fn each_way_is_tried_once_and_those_that_pay_come_first() {
        let types: Vec<String> = ["W", "U", "B", "R", "G"].map(String::from).to_vec();
        let cards = [
            ir!({"manaCost": "{1}{G}{G}", "manaValue": 3_i64}),
            ir!({"manaCost": "{3}{U}{U}{U}{U}", "manaValue": 7_i64}),
        ];
        let all: Vec<String> = in_order(&cards, "", &types, 7)
            .map(|w| w.concat())
            .collect();
        assert_eq!(all.len() as f64, ways(5, 7));
        assert_eq!(all.iter().collect::<Set<&String>>().len(), all.len());
        assert!(all.iter().all(|way| way.len() == 7));
        assert!(all[0].matches('U').count() >= 4, "{}", all[0]);
        // (what was taken before counts)
        let mut rest = in_order(&cards, "UUU", &types[1..], 4);
        assert!(
            rest.next()
                .is_some_and(|way| way.contains(&"U".to_string()))
        );
    }

    #[test]
    fn a_large_amount_is_not_listed() {
        let types: Vec<String> = ["W", "U", "B", "R", "G"].map(String::from).to_vec();
        assert_eq!(in_order(&[], "", &types, 1000).take(3).count(), 3);
        assert!(ways(5, 1000) > 1e10);
    }
}
