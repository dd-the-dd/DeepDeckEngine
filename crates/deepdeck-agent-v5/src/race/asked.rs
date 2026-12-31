//! What is asked of a hand below a position: two hands are one there when each move is open to both, each chance has the same odds
//! for both, and each end is worth the same with either. Told apart where a card makes a difference, one again where it makes none
//! any more. It is a symmetry of what has been read, and nothing is averaged: whoever holds one of the two would play and win as
//! with the other.

use super::bits::low;
use super::hands::Moved;
use rustc_hash::{FxHashMap, FxHasher};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// Every hand stays itself.
pub const SAME: u32 = u32::MAX;
/// The numbers kept from one reading to the next, at most: a hundred megabytes.
const KEPT: usize = 25_000_000;

/// The hands of a set by class: of each hand its class, numbered as they come; of each class its first hand.
#[derive(Debug, Default)]
pub struct Part {
    pub of: Box<[u32]>,
    pub firsts: Box<[u32]>,
}

#[derive(Default)]
pub struct Parts {
    all: Vec<Rc<Part>>,
    numbers: FxHashMap<u64, u32>,
    moves: Vec<Rc<Moved>>,
    ranks: FxHashMap<*const Moved, u32>,
    pulled: FxHashMap<(u32, u32), u32>,
    joined: FxHashMap<(u32, u32), u32>,
    coarser: FxHashMap<(u32, u64), u32>,
    lumped: FxHashMap<(u32, u32, u32), Option<Rc<Moved>>>,
    kept: usize,
}

fn key(of: impl Hash) -> u64 {
    let mut hasher = FxHasher::default();
    of.hash(&mut hasher);
    hasher.finish()
}

impl Moved {
    /// What becomes of this hand.
    pub fn from(&self, hand: u32) -> impl Iterator<Item = (u32, f64)> {
        let first = self.from.partition_point(|h| *h < hand);
        let rest = self.from[first..].iter().take_while(move |h| **h == hand);
        rest.zip(self.to[first..].iter().zip(&self.by[first..]))
            .map(|(_, (to, p))| (*to, *p))
    }
}

impl Parts {
    pub fn get(&self, id: u32) -> &Rc<Part> {
        &self.all[id as usize]
    }
    pub fn size(&self, id: u32) -> usize {
        self.all[id as usize].firsts.len()
    }
    /// Too much is kept: what was found is to be found again.
    pub fn full(&self) -> bool {
        self.kept > KEPT
    }
    /// The hands told apart by these marks.
    pub fn by(&mut self, marks: impl Iterator<Item = u64>) -> u32 {
        let mut known: FxHashMap<u64, u32> = FxHashMap::default();
        let mut firsts = vec![];
        let of = marks.enumerate().map(|(hand, mark)| {
            *known.entry(mark).or_insert_with(|| {
                firsts.push(hand as u32);
                firsts.len() as u32 - 1
            })
        });
        let of: Box<[u32]> = of.collect();
        let next = self.all.len() as u32;
        let id = *self.numbers.entry(key(&of)).or_insert(next);
        if id == next {
            self.kept += of.len() + firsts.len();
            self.all.push(Rc::new(Part {
                of,
                firsts: firsts.into(),
            }));
        }
        id
    }
    /// So many hands that nothing tells apart.
    pub fn one(&mut self, hands: usize) -> u32 {
        let known = key((hands, "one"));
        if let Some(id) = self.coarser.get(&(SAME, known)) {
            return *id;
        }
        let id = self.by((0..hands).map(|_| 0));
        self.coarser.insert((SAME, known), id);
        id
    }
    /// The classes of a part brought together by these marks, one a class.
    pub fn merge(&mut self, part: u32, marks: &[u64]) -> u32 {
        let known = (part, key(marks));
        if let Some(id) = self.coarser.get(&known) {
            return *id;
        }
        let from = self.get(part).clone();
        let id = self.by(from.of.iter().map(|c| marks[*c as usize]));
        self.coarser.insert(known, id);
        id
    }
    pub fn rank(&mut self, by: Option<&Rc<Moved>>) -> u32 {
        let Some(by) = by else { return SAME };
        let next = self.moves.len() as u32;
        let id = *self.ranks.entry(Rc::as_ptr(by)).or_insert(next);
        if id == next {
            self.moves.push(by.clone());
        }
        id
    }
    pub fn moved(&self, by: u32) -> Option<&Rc<Moved>> {
        self.moves.get(by as usize)
    }

    /// The hands before a move told apart by what the move makes of them, those after it being so many classes.
    pub fn before(&mut self, by: u32, hands: usize, after: u32) -> u32 {
        if by == SAME {
            return after;
        }
        if let Some(id) = self.pulled.get(&(by, after)) {
            return *id;
        }
        let (moved, part) = (self.moves[by as usize].clone(), self.get(after).clone());
        let mut marks = vec![0u64; hands];
        let mut there: Vec<(u32, f64)> = vec![];
        let mut at = 0;
        while at < moved.from.len() {
            let hand = moved.from[at];
            there.clear();
            while moved.from.get(at) == Some(&hand) {
                adds(&mut there, part.of[moved.to[at] as usize], moved.by[at]);
                at += 1;
            }
            there.sort_unstable_by_key(|t| t.0);
            let mut hasher = FxHasher::default();
            for (class, p) in &there {
                (class, low(*p)).hash(&mut hasher);
            }
            marks[hand as usize] = hasher.finish() | 1;
        }
        let id = self.by(marks.into_iter());
        self.pulled.insert((by, after), id);
        id
    }
    /// The hands told apart by the one or by the other.
    pub fn both(&mut self, a: u32, b: u32) -> u32 {
        let (a, b) = (a.min(b), a.max(b));
        if a == b || self.size(b) <= 1 {
            return a;
        }
        if self.size(a) <= 1 {
            return b;
        }
        if let Some(id) = self.joined.get(&(a, b)) {
            return *id;
        }
        let (one, two) = (self.get(a).clone(), self.get(b).clone());
        let marks = one.of.iter().zip(&two.of);
        let id = self.by(marks.map(|(x, y)| u64::from(*x) << 32 | u64::from(*y)));
        self.joined.insert((a, b), id);
        id
    }
    /// The same move from class to class. None: each class stays itself.
    pub fn lump(&mut self, by: u32, before: u32, after: u32) -> Option<Rc<Moved>> {
        if by == SAME && before == after {
            return None;
        }
        if let Some(known) = self.lumped.get(&(by, before, after)) {
            return known.clone();
        }
        let (from, to) = (self.get(before).clone(), self.get(after).clone());
        let mut out = Moved::default();
        let mut there: Vec<(u32, f64)> = vec![];
        for (class, hand) in from.firsts.iter().enumerate() {
            there.clear();
            match self.moves.get(by as usize) {
                None => there.push((to.of[*hand as usize], 1.0)),
                Some(moved) => {
                    for (h, p) in moved.from(*hand) {
                        adds(&mut there, to.of[h as usize], p);
                    }
                }
            }
            for (h, p) in &there {
                out.from.push(class as u32);
                out.to.push(*h);
                out.by.push(*p);
            }
        }
        self.kept += 4 * out.from.len();
        let same = from.firsts.len() == to.firsts.len()
            && out.from == out.to
            && out.from.len() == from.firsts.len()
            && out.by.iter().all(|p| *p == 1.0);
        let out = (!same).then(|| Rc::new(out));
        self.lumped.insert((by, before, after), out.clone());
        out
    }
}

fn adds(there: &mut Vec<(u32, f64)>, class: u32, p: f64) {
    match there.iter_mut().find(|t| t.0 == class) {
        Some(known) => known.1 += p,
        None => there.push((class, p)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hands_are_one_until_a_card_makes_a_difference() {
        // four hands; a move only the last two can make, that leaves them the first two hands of what follows, which nothing tells
        // apart: with a chance, half and half, or not at all
        let mut parts = Parts::default();
        let moved = |from: &[u32], to: &[u32], by: &[f64]| {
            Rc::new(Moved {
                from: from.into(),
                to: to.into(),
                by: by.into(),
            })
        };
        let by = moved(&[2, 3, 3], &[0, 0, 1], &[1.0, 0.5, 0.5]);
        let by = parts.rank(Some(&by));
        let one = parts.one(2);
        let can = parts.before(by, 4, one);
        assert_eq!(*parts.get(can).of, [0, 0, 1, 1]);
        // (what follows tells them apart: so does the chance)
        let two = parts.by([7, 8].into_iter());
        let odds = parts.before(by, 4, two);
        assert_eq!(*parts.get(odds).of, [0, 0, 1, 2]);
        let lump = parts.lump(by, odds, two).expect("not all stay");
        assert_eq!(
            (&lump.from[..], &lump.to[..]),
            (&[1, 2, 2][..], &[0, 0, 1][..])
        );
        let other = parts.by([1, 2, 2, 2].into_iter());
        let both = parts.both(can, other);
        assert_eq!(*parts.get(both).of, [0, 1, 2, 2]);
    }
}
