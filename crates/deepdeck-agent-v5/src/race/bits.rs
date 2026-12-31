//! A number for all that a value holds, its fractions to the last bit: two that differ in anything have different ones. No field
//! can be left out: each is named, or it does not compile.

use super::duel::{
    Begins, Body, Brake, Card, Cost, Grown, Growth, Line, Lock, Need, Seat, Source, Sweep, Table,
    Throw, Unit, Way, When,
};
use rustc_hash::FxHasher;
use std::hash::{Hash, Hasher};

pub trait Bits {
    fn bits(&self, into: &mut FxHasher);
}
pub fn key(of: &dyn Fn(&mut FxHasher)) -> u64 {
    let mut hasher = FxHasher::default();
    of(&mut hasher);
    hasher.finish()
}

/// The bits of a fraction with the high ones brought down: a small whole number has nothing else, and the hasher would lose them.
pub fn low(x: f64) -> u64 {
    x.to_bits() ^ x.to_bits() >> 32
}
impl Bits for f64 {
    fn bits(&self, into: &mut FxHasher) {
        into.write_u64(low(*self));
    }
}
macro_rules! whole {
    ($($t:ty),*) => {$(impl Bits for $t {
        fn bits(&self, into: &mut FxHasher) {
            self.hash(into);
        }
    })*};
}
whole!(
    u8, u16, u64, usize, bool, Cost, Source, Sweep, Throw, Lock, Begins
);

impl<T: Bits> Bits for [T] {
    fn bits(&self, into: &mut FxHasher) {
        into.write_usize(self.len());
        self.iter().for_each(|x| x.bits(into));
    }
}
impl<T: Bits, const N: usize> Bits for [T; N] {
    fn bits(&self, into: &mut FxHasher) {
        self[..].bits(into);
    }
}
impl<T: Bits> Bits for Vec<T> {
    fn bits(&self, into: &mut FxHasher) {
        self[..].bits(into);
    }
}
impl<T: Bits> Bits for Option<T> {
    fn bits(&self, into: &mut FxHasher) {
        into.write_u8(u8::from(self.is_some()));
        if let Some(x) = self {
            x.bits(into);
        }
    }
}
impl<T: Bits + ?Sized> Bits for &T {
    fn bits(&self, into: &mut FxHasher) {
        (**self).bits(into);
    }
}
impl<A: Bits, B: Bits> Bits for (A, B) {
    fn bits(&self, into: &mut FxHasher) {
        self.0.bits(into);
        self.1.bits(into);
    }
}
impl<A: Bits, B: Bits, C: Bits> Bits for (A, B, C) {
    fn bits(&self, into: &mut FxHasher) {
        self.0.bits(into);
        self.1.bits(into);
        self.2.bits(into);
    }
}

/// The bits of each field, all of them.
macro_rules! fields {
    ($($t:ident { $($f:ident),* })*) => {$(impl $crate::race::bits::Bits for $t {
        fn bits(&self, into: &mut rustc_hash::FxHasher) {
            let $t { $($f),* } = self;
            $($crate::race::bits::Bits::bits($f, into);)*
        }
    })*};
}
pub(super) use fields;

fields! {
    Body { power, toughness, flies, reaches, haste, apart }
    Growth { by, each, to, yard }
    Grown { body, when }
    Way { card, cost, delay, finds, to_play }
    Need { ways, stays, binned, passing }
    Line { needs, wins, burn, body }
    Table { cards, lines }
    Unit { body, card, tapped, since }
    Seat { life, hand, hidden, pool, library, graveyard, play, units, sources, ready, locks, top, types }
    Card { cost, land, makes, slow, drops, body, burn, gain, draws, sees, mills, brake, stays, opens, face, sends, returns,
        ability, wastes, frail, ties, bins, spent, types, grows, grown, misses, pins, rent, sweeps, throws, fits, full }
}
impl Bits for When {
    fn bits(&self, into: &mut FxHasher) {
        match self {
            When::Types(n) => (0u8, *n).bits(into),
            When::Top(cards) => (1u8, *cards).bits(into),
        }
    }
}
impl Bits for Brake {
    fn bits(&self, into: &mut FxHasher) {
        match self {
            Brake::Counter { unless } => (0u8, *unless).bits(into),
            Brake::Kill { upto } => (1u8, *upto).bits(into),
            Brake::Take => 2u8.bits(into),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_that_differ_have_different_numbers() {
        let of = |seat: &Seat| key(&|into| seat.bits(into));
        let seat = |hand: &[u8], top: &[u8], life: f64| Seat {
            hand: hand.to_vec(),
            top: top.to_vec(),
            life,
            ..Seat::default()
        };
        let one = seat(&[1, 2], &[3], 20.0);
        assert_eq!(of(&one), of(&one.clone()));
        // (the same cards elsewhere, and the least change of a fraction)
        assert_ne!(of(&one), of(&seat(&[1], &[2, 3], 20.0)));
        assert_ne!(of(&one), of(&seat(&[1, 2], &[3], 20.0f64.next_up())));
        // (small whole numbers side by side)
        let pairs = (0..200u8).flat_map(|a| (0..200u8).map(move |b| [f64::from(a), f64::from(b)]));
        let all: rustc_hash::FxHashSet<u64> = pairs.map(|p| key(&|into| p.bits(into))).collect();
        assert_eq!(all.len(), 40_000);
    }
}
