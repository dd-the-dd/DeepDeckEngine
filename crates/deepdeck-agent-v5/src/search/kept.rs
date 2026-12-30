//! What was read of the positions of the last turns.

use rustc_hash::FxHashMap;
use std::cell::Cell;
use std::hash::Hash;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// Study: hits by table and by the turns since the last use; the turns kept.
pub static HITS: [[AtomicU64; 12]; 8] = [const { [const { AtomicU64::new(0) }; 12] }; 8];
pub static KEEP: AtomicU32 = AtomicU32::new(1000);

/// A table of what was worked out, each entry with the turn it last served at.
pub struct Kept<K, V> {
    held: FxHashMap<K, (Cell<u32>, V)>,
    turn: u32,
    table: usize,
}

impl<K: Hash + Eq, V> Kept<K, V> {
    pub fn new(table: usize) -> Self {
        Self {
            held: FxHashMap::default(),
            turn: 0,
            table,
        }
    }
    pub fn get(&self, key: &K) -> Option<&V> {
        let (last, value) = self.held.get(key)?;
        HITS[self.table][(self.turn - last.get()).min(11) as usize].fetch_add(1, Ordering::Relaxed);
        last.set(self.turn);
        Some(value)
    }
    pub fn insert(&mut self, key: K, value: V) {
        self.held.insert(key, (Cell::new(self.turn), value));
    }
    pub fn len(&self) -> usize {
        self.held.len()
    }
    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }
    pub fn clear(&mut self) {
        self.held.clear();
    }
    pub fn empty(&mut self) {
        self.held = FxHashMap::default();
    }
    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.held.values().map(|(_, v)| v)
    }
    /// Another turn begins.
    pub fn turned(&mut self) {
        self.turn += 1;
        let keep = KEEP.load(Ordering::Relaxed);
        self.held.retain(|_, (last, _)| last.get() + keep > self.turn);
        self.held.shrink_to_fit();
    }
}
