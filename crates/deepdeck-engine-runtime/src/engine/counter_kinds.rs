//! `double the number of each kind of counter on OBJECTS` (CR 701.10e).
//!
//! `doubleEachKindOfCounter { permanent }` gives each object as many counters
//! of every kind as it already has. It is the ordinary `putCounters` of the
//! object's own count, once per kind: the kinds are read before any counter
//! is put, and each placement keeps the shared operand resolution, the
//! counter replacements (CR 614.16) and the placement events.
use super::*;

pub(super) const DOUBLE_EACH_KIND: &str = "doubleEachKindOfCounter";

/// The ordinary placement of one counter kind.
pub(super) fn placement_of_kind(effect: &Value, counter: &str) -> Value {
    let permanent = &effect["permanent"];
    json!({
        "kind": "putCounters",
        "permanent": permanent,
        "counter": counter,
        "count": { "kind": "counterCountOf", "object": permanent, "counter": counter },
    })
}

impl GameEngine {
    /// The placements of a doubling. A kind that none of the doubled objects
    /// has is placed zero times, so the kinds of every permanent are listed.
    pub(super) fn each_kind_placements(&self, effect: &Value) -> Vec<Value> {
        self.state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .flat_map(|permanent| permanent.counters.iter())
            .filter(|(_, count)| **count > 0)
            .map(|(counter, _)| counter.as_str())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|counter| placement_of_kind(effect, counter))
            .collect()
    }
}
