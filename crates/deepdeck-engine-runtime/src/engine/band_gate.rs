//! Threshold bands (level symbols CR 711.2, station symbols CR 722.2, Case
//! `Solved` CR 702.169) gate the abilities printed inside them. The parser
//! lowers each band body as an ordinary rule carrying a typed `bandGate`;
//! this module is the one runtime reader of that gate.
//!
//! A gate is honoured only where the runtime consults rule metadata for the
//! source (`rule_metadata_active_for_source`): battlefield statics and
//! keywords, triggered abilities, battlefield activated abilities and mana
//! abilities (every mana planner admits a mana ability only while
//! `rule_active_for_source` holds, and the produced-type reader below
//! filters by the same gate). Any
//! other rule kind, and any gate kind without a runtime producer, is
//! reported unsupported instead of running ungated. The solved designation
//! (CR 720.3b) is the permanent's `solved` flag, given by its `To solve`
//! ability (CR 720.3a) and kept until it leaves the battlefield.
use std::collections::BTreeMap;

use serde_json::Value;

use super::{CardInstance, integer_value, value_kind};

fn counter_range(gate: &Value) -> Option<(&str, i32, Option<i32>)> {
    let counter = gate["counter"].as_str().filter(|name| !name.is_empty())?;
    let minimum = integer_value(&gate["minimum"]).filter(|minimum| *minimum >= 0)?;
    let maximum = match gate.get("maximum") {
        None => None,
        Some(maximum) => Some(integer_value(maximum).filter(|maximum| *maximum >= minimum)?),
    };
    Some((counter, minimum, maximum))
}

/// Whether the gate is well formed and the rule kind reads it at runtime.
/// A rule without a gate is unaffected.
pub(super) fn band_gate_supported(rule: &Value) -> bool {
    let Some(gate) = rule.get("bandGate") else {
        return true;
    };
    let gate_supported = match value_kind(gate) {
        Some("counterRange") => counter_range(gate).is_some(),
        Some("designation") => designation(gate).is_some(),
        _ => false,
    };
    let kind_reads_gate = match value_kind(rule) {
        // A mana ability is admitted by every mana planner only while
        // `rule_active_for_source` holds (CR 605.1a, 711.2, 722.2).
        Some(
            "staticAbility"
            | "keywordAbility"
            | "keywordAbilityGroup"
            | "triggeredAbility"
            | "manaAbility",
        ) => true,
        // Only battlefield activations consult the source's rule metadata.
        Some("activatedAbility") => rule
            .get("activationZone")
            .is_none_or(|zone| zone.as_str() == Some("battlefield")),
        _ => false,
    };
    gate_supported && kind_reads_gate
}

/// Whether the band containing this rule is currently open for `source`
/// (CR 711.2a-b, 722.2a). A rule without a gate is always open.
pub(super) fn band_gate_open(source: &CardInstance, rule: &Value) -> bool {
    // CR 702.169b-d, 720.3c: a `Solved` ability works only while the Case
    // permanent has the solved designation (CR 720.3b).
    if let Some(gate) = rule.get("bandGate")
        && value_kind(gate) == Some("designation")
    {
        return designation(gate)
            .is_some_and(|designation| source.flags.get(designation).copied().unwrap_or(false));
    }
    band_gate_open_for_counters(&source.counters, rule)
}

/// The designation a gate reads. Only the solved designation gates a band
/// (CR 702.169a).
fn designation(gate: &Value) -> Option<&str> {
    gate["designation"]
        .as_str()
        .filter(|name| *name == "solved")
}

/// The same gate read against an object's counters. An object off the
/// battlefield has no counters (CR 122.2), so its level and station bands
/// with a positive threshold are closed.
pub(super) fn band_gate_open_for_counters(counters: &BTreeMap<String, i32>, rule: &Value) -> bool {
    let Some(gate) = rule.get("bandGate") else {
        return true;
    };
    match value_kind(gate) {
        Some("counterRange") => {
            let Some((counter, minimum, maximum)) = counter_range(gate) else {
                return false;
            };
            let count = counters.get(counter).copied().unwrap_or(0);
            count >= minimum && maximum.is_none_or(|maximum| count <= maximum)
        }
        // A designation is a battlefield status (CR 720.3b): an object off
        // the battlefield, read here, never has it.
        _ => false,
    }
}

#[cfg(test)]
#[path = "band_gate_tests.rs"]
mod tests;
