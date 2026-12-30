//! Ways to answer that can be too many to list (orders, cards to put away): from one, those next to it are looked at, those of
//! the best one first. With the time for it that is every way there is; only the clock leaves some out, and it is said.

use std::collections::HashSet;
use std::hash::Hash;

/// The ways looked at, the best first; between equal ones, as they were met.
pub(super) struct Looked<W> {
    pub ways: Vec<(W, f64)>,
    /// Whether there was the time for all of them.
    pub every: bool,
}

impl<W> Looked<W> {
    pub(super) fn told(&self, played: usize) -> String {
        let looked = self.ways.len();
        if self.every {
            format!("all {looked} ways looked at, {played} played out")
        } else {
            format!("{looked} ways looked at before the time ended, {played} played out")
        }
    }
}

/// `first` is always looked at. `look`: what tells two ways apart; `go`: whether there is time once so many were looked at.
pub(super) fn from_best<W, K: Hash + Eq>(
    first: W,
    look: &dyn Fn(&W) -> K,
    near: &dyn Fn(&W) -> Vec<W>,
    value: &mut dyn FnMut(&W) -> f64,
    go: &dyn Fn(usize) -> bool,
) -> Looked<W> {
    let mut seen: HashSet<K> = HashSet::from([look(&first)]);
    let worth = value(&first);
    let mut ways = vec![(first, worth)];
    let mut open = vec![0_usize];
    let mut every = true;
    'looking: while !open.is_empty() {
        let mut best = 0;
        for at in 1..open.len() {
            if ways[open[at]].1 > ways[open[best]].1 {
                best = at;
            }
        }
        let from = open.swap_remove(best);
        for way in near(&ways[from].0) {
            if !seen.insert(look(&way)) {
                continue;
            }
            if !go(ways.len()) {
                every = false;
                break 'looking;
            }
            let worth = value(&way);
            open.push(ways.len());
            ways.push((way, worth));
        }
    }
    ways.sort_by(|a, b| b.1.total_cmp(&a.1));
    Looked { ways, every }
}

/// The orders that differ from this one by two places exchanged.
pub(super) fn swapped<T: Clone>(order: &[T]) -> Vec<Vec<T>> {
    let mut out = vec![];
    for i in 0..order.len() {
        for j in i + 1..order.len() {
            let mut other = order.to_vec();
            other.swap(i, j);
            out.push(other);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn orders_of(n: usize, go: &dyn Fn(usize) -> bool) -> Looked<Vec<usize>> {
        // (the greatest number first is worth the most)
        let mut value = |order: &Vec<usize>| {
            let places = order.iter().enumerate();
            places.map(|(at, card)| (card * (n - at)) as f64).sum()
        };
        let first: Vec<usize> = (0..n).collect();
        from_best(first, &Vec::clone, &|order| swapped(order), &mut value, go)
    }

    #[test]
    fn every_order_is_looked_at_once() {
        let looked = orders_of(5, &|_| true);
        assert_eq!((looked.ways.len(), looked.every), (120, true));
        assert_eq!(looked.ways[0].0, [4, 3, 2, 1, 0]);
    }

    #[test]
    fn the_best_of_many_orders_is_found_without_listing_them() {
        let looked = orders_of(12, &|looked| looked < 2_000);
        assert_eq!((looked.ways.len(), looked.every), (2_000, false));
        assert_eq!(looked.ways[0].0, (0..12).rev().collect::<Vec<usize>>());
    }

    #[test]
    fn there_is_a_way_when_there_is_no_time() {
        let looked = orders_of(12, &|_| false);
        assert_eq!((looked.ways.len(), looked.every), (1, false));
    }
}
