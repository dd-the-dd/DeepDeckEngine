//! What their plays say of the cards they still hold: the odds of their hidden hand once one of its cards was used, or was not
//! while it would have been. Exact, by Bayes' rule on the counts: only the cards their plays speak of are told apart, all the
//! others stay as likely as their copies.
//!
//! `pool` is all that nobody has named, hidden hand and library together; `hidden` how many of them are in the hand.

use deepdeck_net::Sym;

/// How many ways to hold the cards told apart are kept at most; past that, one card is told apart no more.
const MOST: usize = 600;

/// Nothing said (`cards` empty): any hand is as likely as any other.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Belief {
    cards: Vec<Sym>,
    /// By number held of each of `cards`, the odds.
    odds: Vec<(Vec<u8>, f64)>,
}

pub type Pool = [(Sym, i64)];

fn ways(n: i64, k: i64) -> f64 {
    if k < 0 || k > n {
        return 0.0;
    }
    (0..k.min(n - k)).fold(1.0, |all, i| all * (n - i) as f64 / (i + 1) as f64)
}
fn copies(pool: &Pool, card: Sym) -> i64 {
    pool.iter().find(|(c, _)| *c == card).map_or(0, |c| c.1)
}
fn held(of: &[u8]) -> i64 {
    of.iter().map(|n| i64::from(*n)).sum()
}

impl Belief {
    pub fn says_nothing(&self) -> bool {
        self.cards.is_empty()
    }
    /// For a key: the same odds, the same number.
    pub fn told(&self) -> impl std::hash::Hash + '_ {
        let odds = self
            .odds
            .iter()
            .map(|(n, p)| (n, (p * 1e12).round() as i64));
        (&self.cards, odds.collect::<Vec<_>>())
    }

    /// The same odds with these cards told apart too.
    fn telling(&self, pool: &Pool, hidden: i64, cards: impl Iterator<Item = Sym>) -> Self {
        let mut out = self.clone();
        if out.odds.is_empty() {
            out.odds.push((vec![], 1.0));
        }
        let size: i64 = pool.iter().map(|c| c.1).sum();
        for card in cards {
            if out.cards.contains(&card) {
                continue;
            }
            // (among the cards that are not told apart yet)
            let left = size - out.cards.iter().map(|c| copies(pool, *c)).sum::<i64>();
            let own = copies(pool, card);
            let all = std::mem::take(&mut out.odds);
            for (counts, p) in all {
                let rest = hidden - held(&counts);
                let whole = ways(left, rest);
                for k in 0..=own.min(rest) {
                    let q = p * ways(own, k) * ways(left - own, rest - k) / whole;
                    if q > 0.0 {
                        let mut counts = counts.clone();
                        counts.push(k as u8);
                        out.odds.push((counts, q));
                    }
                }
            }
            out.cards.push(card);
        }
        out
    }
    fn at(&self, card: Sym) -> usize {
        self.cards
            .iter()
            .position(|c| *c == card)
            .expect("told apart")
    }
    fn meets(&self, counts: &[u8], need: &[Sym]) -> bool {
        need.iter().all(|card| {
            let times = need.iter().filter(|c| *c == card).count();
            usize::from(counts[self.at(*card)]) >= times
        })
    }
    /// Odds that make one, equal hands together, cards nobody holds a copy of left out.
    fn neat(mut self, pool: &Pool, hidden: i64) -> Self {
        let gone: Vec<usize> = (0..self.cards.len())
            .filter(|i| copies(pool, self.cards[*i]) == 0)
            .collect();
        for i in gone.into_iter().rev() {
            self.forget(i);
        }
        self.odds.sort_by(|a, b| a.0.cmp(&b.0));
        self.odds.dedup_by(|b, a| {
            let same = a.0 == b.0;
            if same {
                a.1 += b.1;
            }
            same
        });
        let all: f64 = self.odds.iter().map(|o| o.1).sum();
        if all <= 0.0 || self.cards.is_empty() || hidden <= 0 {
            return Self::default();
        }
        self.odds.iter_mut().for_each(|o| o.1 /= all);
        if self.odds.len() > MOST {
            self.forget(0);
            return self.neat(pool, hidden);
        }
        self
    }
    fn forget(&mut self, i: usize) {
        self.cards.remove(i);
        self.odds.iter_mut().for_each(|(counts, _)| {
            counts.remove(i);
        });
    }

    /// By rank, the chance that the hand has what is needed and nothing of what is ranked before.
    pub fn firsts(&self, pool: &Pool, hidden: i64, needs: &[Vec<Sym>]) -> Vec<f64> {
        let all = self.telling(pool, hidden, needs.iter().flatten().copied());
        let mut out = vec![0.0; needs.len()];
        for (counts, p) in &all.odds {
            if let Some(first) = needs.iter().position(|need| all.meets(counts, need)) {
                out[first] += p;
            }
        }
        out
    }
    /// Once `used` have left the hand, and none of `not` could have been used. `pool` and `hidden` are those of before.
    pub fn after(&self, pool: &Pool, hidden: i64, used: &[Sym], not: &[Vec<Sym>]) -> Self {
        let cards = used.iter().chain(not.iter().flatten()).copied();
        let mut all = self.telling(pool, hidden, cards);
        let kept = std::mem::take(&mut all.odds)
            .into_iter()
            .filter(|(counts, _)| {
                all.meets(counts, used) && !not.iter().any(|need| all.meets(counts, need))
            });
        let mut kept: Vec<(Vec<u8>, f64)> = kept.collect();
        for card in used {
            let i = all.at(*card);
            kept.iter_mut().for_each(|(counts, _)| counts[i] -= 1);
        }
        all.odds = kept;
        let mut left = pool.to_vec();
        for card in used {
            left.iter_mut()
                .filter(|c| c.0 == *card)
                .for_each(|c| c.1 -= 1);
        }
        all.neat(&left, hidden - used.len() as i64)
    }
    /// Once a card of the library, not seen, has gone to the hand.
    pub fn draws(&self, pool: &Pool, hidden: i64) -> Self {
        let left = pool.iter().map(|c| c.1).sum::<i64>() - hidden;
        if self.says_nothing() || left <= 0 {
            return self.clone();
        }
        let mut out = Self {
            cards: self.cards.clone(),
            odds: vec![],
        };
        for (counts, p) in &self.odds {
            let mut others = 1.0;
            for (i, card) in self.cards.iter().enumerate() {
                let q = (copies(pool, *card) - i64::from(counts[i])) as f64 / left as f64;
                others -= q;
                if q > 0.0 {
                    let mut counts = counts.clone();
                    counts[i] += 1;
                    out.odds.push((counts, p * q));
                }
            }
            if others > 1e-12 {
                out.odds.push((counts.clone(), p * others));
            }
        }
        out.neat(pool, hidden + 1)
    }
    /// Once a card nobody saw, any of them as likely, has left the hand.
    pub fn loses(&self, pool: &Pool, hidden: i64) -> Self {
        let mut out = Self {
            cards: self.cards.clone(),
            odds: vec![],
        };
        for (counts, p) in &self.odds {
            let others = hidden - held(counts);
            if others > 0 {
                out.odds
                    .push((counts.clone(), p * others as f64 / hidden as f64));
            }
            for i in (0..counts.len()).filter(|i| counts[*i] > 0) {
                let mut less = counts.clone();
                less[i] -= 1;
                out.odds
                    .push((less, p * f64::from(counts[i]) / hidden as f64));
            }
        }
        out.neat(pool, hidden - 1)
    }
    /// How many copies of `card` the library holds on average.
    pub fn left(&self, pool: &Pool, hidden: i64, card: Sym) -> f64 {
        let own = copies(pool, card) as f64;
        let size: i64 = pool.iter().map(|c| c.1).sum();
        if self.says_nothing() {
            return own * (size - hidden) as f64 / size as f64;
        }
        if let Some(i) = self.cards.iter().position(|c| *c == card) {
            return own
                - self
                    .odds
                    .iter()
                    .map(|(n, p)| p * f64::from(n[i]))
                    .sum::<f64>();
        }
        let others = size - self.cards.iter().map(|c| copies(pool, *c)).sum::<i64>();
        let rest: f64 = self
            .odds
            .iter()
            .map(|(n, p)| p * (hidden - held(n)) as f64)
            .sum();
        own * (1.0 - rest / others as f64)
    }
    /// Once `card` was seen in the library, and left what nobody has named. `pool` is that of before.
    pub fn seen(&self, pool: &Pool, hidden: i64, card: Sym) -> Self {
        if self.says_nothing() {
            return Self::default();
        }
        let mut out = self.telling(pool, hidden, std::iter::once(card));
        let (i, own) = (out.at(card), copies(pool, card));
        out.odds
            .iter_mut()
            .for_each(|(counts, p)| *p *= (own - i64::from(counts[i])) as f64);
        out.odds.retain(|o| o.1 > 0.0);
        let mut left = pool.to_vec();
        left.iter_mut()
            .filter(|c| c.0 == card)
            .for_each(|c| c.1 -= 1);
        out.neat(&left, hidden)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool() -> Vec<(Sym, i64)> {
        [("a", 3), ("b", 2), ("c", 5)]
            .map(|(c, n)| (Sym::new(c), n))
            .to_vec()
    }
    /// Every order of the first `n` cards of the ten, copies told apart: the hand of four, then what is drawn.
    fn orders(n: usize) -> Vec<Vec<Sym>> {
        let deck: Vec<Sym> = pool()
            .iter()
            .flat_map(|(c, k)| vec![*c; *k as usize])
            .collect();
        let mut out: Vec<Vec<usize>> = vec![vec![]];
        for _ in 0..n {
            let longer = out.iter().flat_map(|o| {
                let free = (0..deck.len()).filter(|i| !o.contains(i));
                free.map(|i| [o.as_slice(), &[i]].concat())
                    .collect::<Vec<_>>()
            });
            out = longer.collect();
        }
        out.into_iter()
            .map(|o| o.into_iter().map(|i| deck[i]).collect())
            .collect()
    }
    fn chance(of: &[Vec<Sym>], holds: impl Fn(&[Sym]) -> bool) -> f64 {
        of.iter().filter(|o| holds(o)).count() as f64 / of.len() as f64
    }
    fn count(hand: &[Sym], card: Sym) -> usize {
        hand.iter().filter(|c| **c == card).count()
    }
    fn is(found: f64, expected: f64) {
        assert!((found - expected).abs() < 1e-9, "{found}, not {expected}");
    }

    #[test]
    fn a_card_used_makes_a_second_one_as_likely_as_over_all_the_hands() {
        let [a, b, _] = ["a", "b", "c"].map(Sym::new);
        let all = orders(4);
        let with: Vec<Vec<Sym>> = all.into_iter().filter(|h| count(h, a) > 0).collect();
        let said = Belief::default().after(&pool(), 4, &[a], &[]);
        let left: Vec<(Sym, i64)> = vec![(a, 2), (b, 2), (Sym::new("c"), 5)];
        let found = said.firsts(&left, 3, &[vec![a], vec![b]]);
        is(found[0], chance(&with, |h| count(h, a) > 1));
        is(
            found[1],
            chance(&with, |h| count(h, a) == 1 && count(h, b) > 0),
        );
        // (as if one copy had been taken out of the cards, it would be more)
        let taken = Belief::default().firsts(&left, 3, &[vec![a]])[0];
        assert!(taken > found[0] + 0.05, "{taken} {found:?}");
    }

    #[test]
    fn a_card_not_used_is_not_held_until_one_is_drawn() {
        let [a, b, _] = ["a", "b", "c"].map(Sym::new);
        let without: Vec<Vec<Sym>> = orders(5)
            .into_iter()
            .filter(|h| count(&h[..4], a) == 0)
            .collect();
        let said = Belief::default().after(&pool(), 4, &[], &[vec![a]]);
        is(said.firsts(&pool(), 4, &[vec![a]])[0], 0.0);
        is(
            said.firsts(&pool(), 4, &[vec![b]])[0],
            chance(&without, |h| count(&h[..4], b) > 0),
        );
        is(said.left(&pool(), 4, a), 3.0);
        is(
            said.left(&pool(), 4, b) / 6.0,
            chance(&without, |h| h[4] == b),
        );
        let then = said.draws(&pool(), 4);
        is(
            then.firsts(&pool(), 5, &[vec![a]])[0],
            chance(&without, |h| h[4] == a),
        );
        is(
            then.firsts(&pool(), 5, &[vec![b, b]])[0],
            chance(&without, |h| count(h, b) > 1),
        );
    }

    #[test]
    fn a_card_seen_in_the_library_or_lost_from_the_hand_moves_the_odds() {
        let [a, b, _] = ["a", "b", "c"].map(Sym::new);
        // they hold an a; then a b is seen on top of the library
        let with: Vec<Vec<Sym>> = orders(5)
            .into_iter()
            .filter(|h| count(&h[..4], a) > 0 && h[4] == b)
            .collect();
        let said = Belief::default().after(&pool(), 4, &[a], &[]);
        let left = vec![(a, 2), (b, 2), (Sym::new("c"), 5)];
        let then = said.seen(&left, 3, b);
        let less = vec![(a, 2), (b, 1), (Sym::new("c"), 5)];
        is(
            then.firsts(&less, 3, &[vec![b]])[0],
            chance(&with, |h| count(&h[..4], b) > 0),
        );
        // not holding an a, a card lost is one of the others
        let none = Belief::default().after(&pool(), 4, &[], &[vec![a]]);
        is(
            none.loses(&pool(), 4).firsts(&pool(), 3, &[vec![a]])[0],
            0.0,
        );
    }
}
