//! Lowering of the counters the permanent a cast spell becomes enters with
//! (`cast_spell_entry.rs`, CR 614.1c, 400.7): the runtime records them on
//! the triggering spell while it is on the stack, and its entry replacement
//! puts them on the permanent that spell becomes.
use super::super::*;

/// `addTriggeringSpellEntryCounters` with the amount the sequence lowered
/// (`count`), evaluated when the trigger resolves.
pub(in crate::oracle::canonical) fn lower_cast_spell_entry_counters(
    node: &CastSpellEntryCountersNode,
    count: Value,
) -> Value {
    json!({
        "kind": "addTriggeringSpellEntryCounters",
        "counter": node.counter.as_str(),
        "count": count,
    })
}
