//! A marking: Python's `dict[str, float]`, its keys in insertion order.

use crate::pynum::round_to;
use crate::sym::Sym;
use crate::{Map, Set};

/// Something a weight reads its places from.
pub trait Tokens {
    /// `marking.get(place, 0.0)`.
    fn tokens(&self, place: Sym) -> f64;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marking(pub Map<Sym, f64>);

impl Marking {
    pub fn new() -> Self {
        Self::default()
    }
    /// `marking.get(place, 0.0)`.
    #[inline]
    pub fn at(&self, place: Sym) -> f64 {
        self.0.get(&place).copied().unwrap_or(0.0)
    }
    /// The same for a name written in the code.
    pub fn of(&self, place: &str) -> f64 {
        self.at(Sym::new(place))
    }
    /// `place in marking`.
    pub fn has(&self, place: Sym) -> bool {
        self.0.contains_key(&place)
    }
    /// `marking[place] = value`: a known key keeps its place in the order.
    #[inline]
    pub fn set(&mut self, place: Sym, value: f64) {
        self.0.insert(place, value);
    }
    /// `marking[place] = marking.get(place, 0.0) + more`.
    #[inline]
    pub fn add(&mut self, place: Sym, more: f64) {
        *self.0.entry(place).or_insert(0.0) += more;
    }
    /// `marking.pop(place, None)`: the others keep their order.
    pub fn take(&mut self, place: Sym) -> Option<f64> {
        self.0.shift_remove(&place)
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (Sym, f64)> + ExactSizeIterator + '_ {
        self.0.iter().map(|(p, v)| (*p, *v))
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// `{p: v for p, v in marking.items() if v != 0.0}`.
    pub fn compact(mut self) -> Self {
        self.0.retain(|_, v| *v != 0.0);
        self
    }
    /// `{**marking, place: value}`.
    pub fn with(&self, place: Sym, value: f64) -> Self {
        let mut out = self.clone();
        out.set(place, value);
        out
    }
    pub fn key(&self) -> MarkingKey {
        marking_key(self)
    }
}

impl Tokens for Marking {
    #[inline]
    fn tokens(&self, place: Sym) -> f64 {
        self.at(place)
    }
}
impl FromIterator<(Sym, f64)> for Marking {
    fn from_iter<I: IntoIterator<Item = (Sym, f64)>>(items: I) -> Self {
        Self(items.into_iter().collect())
    }
}

/// `ChainMap(over, under)`: `over`'s keys first, then `under`'s.
pub struct Over<'a, M: Tokens + ?Sized> {
    pub over: &'a Marking,
    pub under: &'a M,
}
impl<M: Tokens + ?Sized> Tokens for Over<'_, M> {
    fn tokens(&self, place: Sym) -> f64 {
        self.over
            .0
            .get(&place)
            .copied()
            .unwrap_or_else(|| self.under.tokens(place))
    }
}

/// `search.marking_key`: the places with tokens, sorted by name, their counts rounded to 6 places
/// (a count is held by its bits, for the key to hash).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct MarkingKey(pub Box<[(Sym, u64)]>);

impl MarkingKey {
    pub fn iter(&self) -> impl Iterator<Item = (Sym, f64)> + '_ {
        self.0.iter().map(|(p, v)| (*p, f64::from_bits(*v)))
    }
}

pub fn marking_key(marking: &Marking) -> MarkingKey {
    let mut items: Vec<(Sym, u64)> = marking
        .iter()
        .filter(|(_, v)| v.abs() > 1e-9)
        .map(|(p, v)| (p, (round_to(v, 6) + 0.0).to_bits()))
        .collect();
    items.sort_unstable_by_key(|(p, _)| *p);
    MarkingKey(items.into_boxed_slice())
}

/// The places of `marking` that hold tokens.
pub fn marked(marking: &Marking) -> Set<Sym> {
    marking
        .iter()
        .filter(|(_, v)| *v > 0.0)
        .map(|(p, _)| p)
        .collect()
}
