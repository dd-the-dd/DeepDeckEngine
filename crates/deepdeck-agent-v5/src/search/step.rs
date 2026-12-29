//! Port of `search.py` (56 live lines): one step of a line, and what every search calls a position.

use deepdeck_net::{Marking, Sym};

pub use deepdeck_net::marking::{MarkingKey, marking_key};

pub const MAX_BATCH: i64 = 64;
pub const MAX_CHAIN: usize = 400;
pub const PLENTY: f64 = 1000.0;

/// `search.py:44`: `transition` fired `times` times in a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Step {
    pub transition: Sym,
    pub times: i64,
}

impl Step {
    pub fn new(transition: Sym) -> Self {
        Self {
            transition,
            times: 1,
        }
    }
}

/// A move: its steps (mana first), and the settled position after it.
pub type Moved = (Vec<Step>, Marking);

/// A count as part of a key: `-0.0` and `0.0` are one.
#[inline]
pub fn bits(x: f64) -> u64 {
    (x + 0.0).to_bits()
}

/// `steps` with `more` after them.
pub fn joined(steps: &[Step], more: &[Step]) -> Vec<Step> {
    let mut out = Vec::with_capacity(steps.len() + more.len());
    out.extend_from_slice(steps);
    out.extend_from_slice(more);
    out
}

// Not used by v5, not ported: SearchResult, NetSearch
