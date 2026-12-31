//! `holdings.py`: what the opponent may hold in its hidden hand.

use crate::Map;
use crate::pynum::pymax;
use crate::sym::Sym;

/// Hypergeometric P(at least one of `copies` cards among `drawn` cards taken from `unseen`).
pub fn at_least_one(unseen: f64, copies: f64, drawn: f64) -> f64 {
    let (u, k, h) = (unseen as i64, copies as i64, drawn as i64);
    if k <= 0 || h <= 0 || u <= 0 {
        return 0.0;
    }
    if h >= u || k >= u {
        return 1.0;
    }
    let mut none = 1.0;
    for i in 0..h {
        none *= pymax(0.0, (u - k - i) as f64 / (u - i) as f64);
    }
    1.0 - none
}

/// The cards of a hidden hand looked at one by one and known to pay for nothing: `unfit:<player>`.
pub const UNFIT: &str = "unfit:";

/// The ways to take `k` cards among `n`.
fn ways(n: i64, k: i64) -> f64 {
    if k < 0 || k > n {
        return 0.0;
    }
    (0..k).fold(1.0, |ways, i| ways * (n - i) as f64 / (i + 1) as f64)
}

/// The unseen copies of each card of the opponent's deck, the unseen cards in all, the hidden hand's size.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Holdings {
    pub copies: Map<Sym, f64>,
    pub unseen: f64,
    pub hand: f64,
    /// The copies are those of a decklist, not what the deck may play.
    pub listed: bool,
}

impl Holdings {
    pub fn p_holds(&self, card: Sym) -> f64 {
        at_least_one(
            self.unseen,
            self.copies.get(&card).copied().unwrap_or(0.0),
            self.hand,
        )
    }

    /// P(the hidden hand holds `card` and, beside it, `n` cards among `fits`), over every hand it may be; of `n` such cards
    /// alone when `card` is None. A deck whose list is not known may have any card: that it holds `card` is all there is to
    /// count.
    pub fn p_pays(&self, card: Option<Sym>, fits: &[Sym], n: i64) -> f64 {
        if !self.listed {
            return card.map_or(1.0, |card| self.p_holds(card));
        }
        let copies = |card: &Sym| self.copies.get(card).copied().unwrap_or(0.0) as i64;
        let own = card.map_or(0, |card| copies(&card));
        let itself = i64::from(card.is_some_and(|card| fits.contains(&card)));
        let others = fits.iter().filter(|c| Some(**c) != card).map(copies);
        let (others, hand) = (others.sum::<i64>(), self.hand as i64);
        let rest = (self.unseen as i64 - own - others).max(0);
        let all = ways(own + others + rest, hand);
        if all <= 0.0 {
            return 0.0;
        }
        let least = i64::from(card.is_some());
        let mut held = 0.0;
        for a in least..=own.min(hand) {
            for b in (n - itself * (a - least)).max(0)..=others.min(hand - a) {
                held += ways(own, a) * ways(others, b) * ways(rest, hand - a - b);
            }
        }
        held / all
    }
}

#[cfg(test)]
mod tests {
    use super::Holdings;
    use crate::Sym;

    /// Ten cards not seen, three in hand: one Force, two other blue cards. Of the 120 hands, 36 hold the Force, and 21 of
    /// these no other blue card.
    #[test]
    fn a_card_and_another_that_pays_for_it() {
        let [force, blue] = ["Force", "Blue"].map(Sym::new);
        let mut hidden = Holdings {
            copies: [(force, 1.0), (blue, 2.0)].into_iter().collect(),
            unseen: 10.0,
            hand: 3.0,
            listed: true,
        };
        let near = |found: f64, hands: f64| assert!((found - hands / 120.0).abs() < 1e-12);
        near(hidden.p_holds(force), 36.0);
        near(hidden.p_pays(Some(force), &[force, blue], 1), 15.0);
        // the Force is known to be in hand: another blue card among the three
        near(hidden.p_pays(None, &[blue], 1), 64.0);
        // a second Force pays for the first
        hidden.copies = [(force, 2.0)].into_iter().collect();
        near(hidden.p_pays(Some(force), &[force, blue], 1), 8.0);
    }
}
