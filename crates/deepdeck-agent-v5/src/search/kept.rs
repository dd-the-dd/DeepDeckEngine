//! What was read of the positions of the last turns.

use rustc_hash::FxHashMap;
use std::cell::Cell;
use std::hash::Hash;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// Study: hits by table and by the turns since the last use; the turns kept.
pub static HITS: [[AtomicU64; 12]; 8] = [const { [const { AtomicU64::new(0) }; 12] }; 8];
pub static KEEP: AtomicU32 = AtomicU32::new(1000);
/// The decisions made, and the hits by decisions since the entry was last used: 0, 1, 2, 3, 4, 5-8, 9-16, 17-32, more.
pub static NOW: AtomicU32 = AtomicU32::new(0);
pub static BY: [[AtomicU64; 9]; 8] = [const { [const { AtomicU64::new(0) }; 9] }; 8];
pub static MADE: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

/// A table of what was worked out, each entry with the turn it last served at.
pub struct Kept<K, V> {
    held: FxHashMap<K, (Cell<u32>, Cell<u32>, V)>,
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
        let (last, by, value) = self.held.get(key)?;
        let now = NOW.load(Ordering::Relaxed);
        let age = now - by.replace(now);
        let at = match age { 0..=4 => age, 5..=8 => 5, 9..=16 => 6, 17..=32 => 7, _ => 8 };
        BY[self.table][at as usize].fetch_add(1, Ordering::Relaxed);
        HITS[self.table][(self.turn - last.get()).min(11) as usize].fetch_add(1, Ordering::Relaxed);
        last.set(self.turn);
        Some(value)
    }
    pub fn insert(&mut self, key: K, value: V) {
        MADE[self.table].fetch_add(1, Ordering::Relaxed);
        self.held.insert(key, (Cell::new(self.turn), Cell::new(NOW.load(Ordering::Relaxed)), value));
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
        self.held.values().map(|(_, _, v)| v)
    }
    /// Another turn begins.
    pub fn turned(&mut self) {
        self.turn += 1;
        let keep = KEEP.load(Ordering::Relaxed);
        let keep = if self.table == 4 || self.table == 5 { keep.max(2) } else { keep };
        self.held.retain(|_, (last, _, _)| last.get() + keep > self.turn);
        self.held.shrink_to_fit();
    }
}
