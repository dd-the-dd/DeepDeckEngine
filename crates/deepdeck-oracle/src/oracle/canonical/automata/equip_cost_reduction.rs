//! `Equip {N}. This ability costs {M} less to activate ...` (CR 601.2f via
//! 602.2b, 702.6a).
//!
//! ```text
//! Reduction := ActivationReduction                (the shared frame)
//!            | "this ability costs" Generic "less to activate for each"
//!              COUNTER "counter on" Targeted "."
//!            | "this ability costs" Generic "less to activate for each color
//!              of" Targeted "."
//!            | "this ability costs {X} less to activate, where X is the power
//!              of" Targeted "."
//! Targeted  := "the creature it targets"
//! ```
//!
//! The target is chosen before the cost is determined (CR 601.2c, 601.2f), so
//! the creature's counters, colors and power are those it has then.
use crate::oracle::counter_name::CounterName;

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    ActivationCostReductionNode, recognize_activation_cost_reduction, recognize_counter_name,
    recognize_mana_cost,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum EquipCostReductionNode {
    /// The shared reduction, independent of the target.
    Activation(ActivationCostReductionNode),
    /// `{N} less for each COUNTER counter on the creature it targets`.
    TargetCounters { counter: CounterName, generic: i64 },
    /// `{N} less for each color of the creature it targets`.
    TargetColors { generic: i64 },
    /// `{X} less, where X is the power of the creature it targets`.
    TargetPower,
}

const TARGETED: [&str; 4] = ["the", "creature", "it", "targets"];

fn at_phrase(cursor: &OracleTokenCursor<'_>, offset: usize, words: &[&str]) -> bool {
    words.iter().enumerate().all(|(index, word)| {
        cursor
            .peek_ahead(offset + index)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
    })
}

/// Whether the sentence ends in `the creature it targets.`
fn reads_targeted_creature(cursor: &OracleTokenCursor<'_>) -> bool {
    (0..)
        .take_while(|offset| {
            cursor
                .peek_ahead(*offset)
                .is_some_and(|raw| !matches!(raw, "." | "("))
        })
        .any(|offset| at_phrase(cursor, offset, &TARGETED))
}

/// Whether the optional reduction sentence starts at the cursor.
pub(in crate::oracle::canonical) fn equip_cost_reduction_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    at_phrase(cursor, 0, &["this", "ability", "costs"])
}

/// Reads the reduction sentence with its period.
pub(in crate::oracle::canonical) fn recognize_equip_cost_reduction(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<EquipCostReductionNode> {
    if !reads_targeted_creature(cursor) {
        return recognize_activation_cost_reduction(cursor).map(EquipCostReductionNode::Activation);
    }
    cursor.enter("keyword.equip.reduction.targeted");
    cursor.consume_phrase(&["this", "ability", "costs"])?;
    let delta = recognize_mana_cost(cursor)?;
    cursor.enter("keyword.equip.reduction.targeted.delta");
    let delta = cursor.require_value(
        super::ReductionDelta::of(&delta),
        "a positive generic mana symbol or {X}",
    )?;
    cursor.consume_phrase(&["less", "to", "activate"])?;
    let reduction = match delta {
        super::ReductionDelta::Variable => {
            cursor.enter("keyword.equip.reduction.targeted.power");
            cursor.consume(",")?;
            cursor.consume_phrase(&["where", "X", "is", "the", "power", "of"])?;
            EquipCostReductionNode::TargetPower
        }
        super::ReductionDelta::Generic(generic) => {
            let generic = i64::from(generic);
            cursor.consume_phrase(&["for", "each"])?;
            if at_phrase(cursor, 0, &["color", "of"]) {
                cursor.enter("keyword.equip.reduction.targeted.colors");
                cursor.consume_phrase(&["color", "of"])?;
                EquipCostReductionNode::TargetColors { generic }
            } else {
                cursor.enter("keyword.equip.reduction.targeted.counters");
                let counter = recognize_counter_name(cursor)?;
                cursor.consume_phrase(&["counter", "on"])?;
                EquipCostReductionNode::TargetCounters { counter, generic }
            }
        }
    };
    cursor.enter("keyword.equip.reduction.targeted.creature");
    cursor.consume_phrase(&TARGETED)?;
    cursor.consume(".")?;
    Ok(reduction)
}
