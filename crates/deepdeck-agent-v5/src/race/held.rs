//! The cards of a hidden hand that nobody has named yet, as its player knows them: some are not this card nor that one, for it
//! was asked and held none, or no more than those already named; the cards drawn since then may be anything.
//!
//! Exact: every order of the cards nobody has named is as likely as any other, and these are the only cards told apart. So two
//! hands that differ by a card nothing has asked for are one, at the sum of their odds.

use deepdeck_net::Sym;

/// Cards nobody has named, hand and library together: the name, its copies, its rank in the list of its owner.
pub type Pool = [(Sym, i64, u8)];
/// The rank of a card that cannot be asked for: past the end of `Lot::not`.
pub const LATE: u8 = u8::MAX;

/// So many cards that came to the hand before the next lots, none of which has a name in `not`, by rank.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Lot {
    cards: i64,
    not: u128,
}
/// The oldest first: what is known not to be in one is known of all those before it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Lots(Vec<Lot>);

fn ways(n: i64, k: i64) -> f64 {
    if k < 0 || k > n {
        return 0.0;
    }
    (0..k.min(n - k)).fold(1.0, |all, i| all * (n - i) as f64 / (i + 1) as f64)
}

impl Lot {
    fn may(&self, rank: u8) -> bool {
        rank == LATE || self.not >> rank & 1 == 0
    }
    /// How many cards of the pool it may be made of, those of the lots before it left out.
    fn among(&self, pool: &Pool, before: i64) -> i64 {
        let own = pool.iter().filter(|c| self.may(c.2));
        own.map(|c| c.1).sum::<i64>() - before
    }
}

impl Lots {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// So many cards, none of which has been asked for.
    pub fn of(cards: i64) -> Self {
        let mut out = Self::default();
        out.holds(cards.max(0));
        out
    }
    pub fn cards(&self) -> i64 {
        self.0.iter().map(|lot| lot.cards).sum()
    }
    /// The same cards but one, for each lot it may come from: its player knows which. One alone when as much is known of all of
    /// them, for the cards of this pool: any one is then as good as another.
    pub fn less(&self, pool: &Pool) -> Vec<Self> {
        let lots = if self.alike(pool) { 1 } else { self.0.len() };
        let made = (0..lots).map(|i| {
            let mut out = self.0.clone();
            let from = out.len() - 1 - i;
            out[from].cards -= 1;
            out.retain(|lot| lot.cards > 0);
            Self(out)
        });
        made.collect()
    }
    fn alike(&self, pool: &Pool) -> bool {
        let same = |c: &(Sym, i64, u8)| {
            self.0
                .windows(2)
                .all(|two| two[0].may(c.2) == two[1].may(c.2))
        };
        pool.iter().all(same)
    }
    pub fn may_hold(&self, rank: u8) -> bool {
        rank != LATE && self.0.iter().any(|lot| lot.may(rank))
    }
    /// The hand has so many unnamed cards now: the new ones were drawn. The cards lost with no name are taken from the last ones,
    /// and how many of them could have been others is what is returned: 0 is exact.
    pub fn holds(&mut self, cards: i64) -> usize {
        let now = self.cards();
        if cards > now {
            match self.0.last_mut().filter(|lot| lot.not == 0) {
                Some(last) => last.cards += cards - now,
                None => self.0.push(Lot {
                    cards: cards - now,
                    not: 0,
                }),
            }
        }
        let mut lost = 0;
        for _ in cards..now {
            // (any card of a single lot is as good as another)
            lost += usize::from(self.0.len() > 1);
            let last = self.0.last_mut().expect("some cards");
            last.cards -= 1;
            self.0.retain(|lot| lot.cards > 0);
        }
        lost
    }
    /// How many copies of this card the hand holds: each number that may be, its odds, and what is known of the others then.
    pub fn asked(&self, pool: &Pool, card: Sym, rank: u8) -> Vec<(f64, i64, Self)> {
        let copies = pool.iter().find(|c| c.0 == card).map_or(0, |c| c.1);
        // (the lots one after the other: the odds so far, the copies in them, the lots without them)
        let mut all: Vec<(f64, i64, Vec<Lot>)> = vec![(1.0, 0, vec![])];
        let mut before = 0;
        for lot in &self.0 {
            let among = lot.among(pool, before);
            before += lot.cards;
            let own = lot.may(rank);
            let mut next = vec![];
            for (p, k, lots) in all {
                let left = copies - k;
                let most = if own { left.min(lot.cards) } else { 0 };
                for x in 0..=most {
                    let q = if own {
                        ways(left, x) * ways(among - left, lot.cards - x) / ways(among, lot.cards)
                    } else {
                        1.0
                    };
                    if q.is_nan() || q <= 0.0 {
                        continue;
                    }
                    let mut lots = lots.clone();
                    lots.push(Lot {
                        cards: lot.cards - x,
                        not: lot.not | 1 << rank,
                    });
                    next.push((p * q, k + x, lots));
                }
            }
            all = next;
        }
        let mut out: Vec<(f64, i64, Self)> = vec![];
        for (p, k, lots) in all {
            let lots = Self(lots).neat();
            match out.iter_mut().find(|o| o.1 == k && o.2 == lots) {
                Some(same) => same.0 += p,
                None => out.push((p, k, lots)),
            }
        }
        out.sort_by_key(|o| o.1);
        out
    }
    fn neat(self) -> Self {
        let mut out: Vec<Lot> = vec![];
        for lot in self.0.into_iter().filter(|lot| lot.cards > 0) {
            match out.last_mut().filter(|last| last.not == lot.not) {
                Some(last) => last.cards += lot.cards,
                None => out.push(lot),
            }
        }
        Self(out)
    }
    /// By card, how many copies the library holds on average: the odds of each to be any one of its cards.
    pub fn library(&self, pool: &Pool) -> Vec<(Sym, f64)> {
        let mut left: Vec<f64> = pool.iter().map(|c| c.1 as f64).collect();
        let mut before = 0;
        for lot in &self.0 {
            let share = lot.cards as f64 / lot.among(pool, before).max(1) as f64;
            before += lot.cards;
            for (n, card) in left.iter_mut().zip(pool) {
                if lot.may(card.2) {
                    *n -= share * *n;
                }
            }
        }
        pool.iter().zip(left).map(|(c, n)| (c.0, n)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every order of the cards of the pool, copies told apart, as far as `n`.
    fn orders(pool: &Pool, n: usize) -> Vec<Vec<Sym>> {
        let deck: Vec<Sym> = pool.iter().flat_map(|c| vec![c.0; c.1 as usize]).collect();
        let mut out: Vec<Vec<usize>> = vec![vec![]];
        for _ in 0..n {
            let longer = out.iter().flat_map(|o| {
                let free = (0..deck.len()).filter(|i| !o.contains(i));
                free.map(|i| [o.as_slice(), &[i]].concat())
                    .collect::<Vec<_>>()
            });
            out = longer.collect();
        }
        let named = |o: Vec<usize>| o.into_iter().map(|i| deck[i]).collect();
        out.into_iter().map(named).collect()
    }

    #[test]
    fn a_hand_named_on_demand_has_the_odds_of_all_the_hands() {
        // three cards of seven, asked for an "a"; one more is drawn, asked for a "b", then again for an "a"
        let [a, b, c] = ["a", "b", "c"].map(Sym::new);
        let full = [(a, 2, 0), (b, 2, 1), (c, 3, 2)];
        let all = orders(&full, 5);
        let is = |found: f64, holds: &dyn Fn(&[Sym]) -> bool, given: &dyn Fn(&[Sym]) -> bool| {
            let given: Vec<&Vec<Sym>> = all.iter().filter(|o| given(o)).collect();
            let right = given.iter().filter(|o| holds(o)).count() as f64 / given.len() as f64;
            assert!((found - right).abs() < 1e-9, "{found}, not {right}");
        };
        let has = |of: &[Sym], card: Sym| of.iter().filter(|x| **x == card).count() as i64;
        let mut lots = Lots::default();
        assert_eq!(lots.holds(3), 0);
        for (p, k, _) in lots.asked(&full, a, 0) {
            is(p, &|o| has(&o[..3], a) == k, &|_| true);
        }
        // none was held, and one is drawn
        let mut none = lots.asked(&full, a, 0).swap_remove(0).2;
        assert_eq!(none.holds(4), 0);
        let given = |o: &[Sym]| has(&o[..3], a) == 0;
        for (card, n) in none.library(&full) {
            is(n / 3.0, &|o| o[4] == card, &given);
        }
        let held = none.asked(&full, a, 0);
        is(held[1].0, &|o| has(&o[..4], a) == 1, &given);
        let two: f64 = none
            .asked(&full, b, 1)
            .iter()
            .filter(|x| x.1 == 2)
            .map(|x| x.0)
            .sum();
        is(two, &|o| has(&o[..4], b) == 2, &given);
        // and asked for the other after that: both together
        let both: f64 = none
            .asked(&full, b, 1)
            .into_iter()
            .filter(|x| x.1 == 1)
            .map(|(p, _, then)| {
                let left = [(a, 2, 0), (b, 1, 1), (c, 3, 2)];
                let found = then.asked(&left, a, 0);
                p * found.iter().filter(|x| x.1 == 1).map(|x| x.0).sum::<f64>()
            })
            .sum();
        is(
            both,
            &|o| has(&o[..4], a) == 1 && has(&o[..4], b) == 1,
            &given,
        );
    }
}
