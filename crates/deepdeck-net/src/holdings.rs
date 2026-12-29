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

/// The unseen copies of each card of the opponent's deck, the unseen cards in all, the hidden hand's size.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Holdings {
    pub copies: Map<Sym, f64>,
    pub unseen: f64,
    pub hand: f64,
}

impl Holdings {
    pub fn p_holds(&self, card: Sym) -> f64 {
        at_least_one(
            self.unseen,
            self.copies.get(&card).copied().unwrap_or(0.0),
            self.hand,
        )
    }
}
