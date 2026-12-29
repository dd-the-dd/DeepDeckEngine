//! Port of `proof_tree.py`: only `BestWalk`, the block declarations of one position best defence first.
//!
//! `Node`, `BlockWalk` and `AdversarialResult` are the proof search's (`AndOrSearch.prove`), which no
//! decision of v5 runs: they are not ported.

use crate::search::step::{MarkingKey, Moved, Step};
use deepdeck_net::{Marking, Sym, Transition};
use rustc_hash::{FxHashMap, FxHashSet};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, VecDeque};
use std::sync::Arc;

/// A declaration to give, or a group of declarations to open: Python's heap entry
/// `(-priority, serial, to give, first, score, steps)`. `serial` is unique: nothing after it is compared.
pub struct Entry {
    pub key: f64,
    pub serial: i64,
    pub give: bool,
    pub first: usize,
    pub score: f64,
    pub steps: Vec<Step>,
}

impl Ord for Entry {
    /// `BinaryHeap` gives its largest, `heapq` its smallest.
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .key
            .partial_cmp(&self.key)
            .unwrap_or(Ordering::Equal)
            .then(other.serial.cmp(&self.serial))
    }
}
impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Entry {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Entry {}

/// `proof_tree.py:157`, on the position of its node (`Node.marking`).
pub struct BestWalk {
    pub marking: Marking,
    pub order: Vec<Arc<Transition>>,
    pub gains: Vec<f64>,
    pub takes: Vec<Vec<(Sym, f64)>>,
    pub blockers: Option<Vec<Sym>>,
    pub heap: BinaryHeap<Entry>,
    pub serial: i64,
    pub ready: Option<VecDeque<Moved>>,
    pub outcomes: FxHashMap<MarkingKey, (i64, Marking, Vec<Step>)>,
    pub seen: FxHashSet<MarkingKey>,
    pub finished: bool,
}

impl BestWalk {
    pub fn new(
        marking: &Marking,
        order: Vec<Arc<Transition>>,
        gains: Vec<f64>,
        takes: Vec<Vec<(Sym, f64)>>,
        blockers: Option<Vec<Sym>>,
    ) -> Self {
        Self {
            marking: marking.clone(),
            order,
            gains,
            takes,
            blockers,
            heap: BinaryHeap::new(),
            serial: 0,
            ready: None,
            outcomes: FxHashMap::default(),
            seen: FxHashSet::default(),
            finished: false,
        }
    }
}
