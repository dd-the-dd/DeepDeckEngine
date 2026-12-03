//! Lowering of a target slot's chooser (`of an opponent's choice`, `of
//! their choice`, `chosen at random`) onto its `chooseTargets` declaration,
//! and the program-level proof that every such chooser reached one.
//!
//! The chooser is part of the slot, not of its query: the slot's candidate
//! lowering (`lower_target_slot_candidates`) carries it, and the shared
//! declaration builder (`target_decision`) moves it onto the declaration,
//! where the engine reads it (`engine::target_chooser`). A lowerer that
//! builds the declaration from the slot's query alone would drop it; the
//! sequence lowering refuses that explicitly
//! ([`require_lowered_target_choosers`]) instead of declaring the slot for
//! the controller.
use super::super::*;

/// The key a slot's chooser travels under, from the candidate lowering to
/// the declaration.
pub(in crate::oracle::canonical) const TARGET_CHOOSER_KEY: &str = "chooser";

/// The typed chooser of a declared slot; `None` for the controller's own.
pub(in crate::oracle::canonical) fn lower_target_chooser(chooser: TargetChooser) -> Option<Value> {
    match chooser {
        TargetChooser::Controller => None,
        TargetChooser::AtRandom => Some(json!({ "kind": "random" })),
        TargetChooser::DelegatedTo(TargetChooserPlayer::AnOpponent) => {
            Some(json!({ "kind": "anOpponent" }))
        }
        // The defending player of an attack trigger is the player its event
        // records (CR 506.2), as a `defending player` subject lowers.
        TargetChooser::DelegatedTo(
            TargetChooserPlayer::EventPlayer | TargetChooserPlayer::DefendingPlayer,
        ) => Some(json!({ "kind": "triggeringPlayer" })),
    }
}

/// Moves a chooser the slot's candidate lowering carried onto the
/// declaration built from those candidates.
pub(in crate::oracle::canonical) fn hoist_target_chooser(decision: &mut Value) {
    let chooser = decision
        .get_mut("candidates")
        .and_then(Value::as_object_mut)
        .and_then(|candidates| candidates.remove(TARGET_CHOOSER_KEY));
    if let Some(chooser) = chooser {
        decision[TARGET_CHOOSER_KEY] = chooser;
    }
}

/// The number of delegated or random target slots a parsed node holds,
/// read from its structural rendering (every node derives `Debug`; the
/// variant names are unique to the slot chooser).
fn parsed_delegated_slots<T: std::fmt::Debug>(node: &T) -> usize {
    let rendered = format!("{node:?}");
    rendered.matches("chooser: DelegatedTo(").count()
        + rendered.matches("chooser: AtRandom").count()
}

/// The number of declarations of a lowered program that carry a chooser.
fn lowered_delegated_declarations(decisions: &[Value]) -> usize {
    decisions
        .iter()
        .filter(|decision| {
            decision["kind"] == "chooseTargets" && decision.get(TARGET_CHOOSER_KEY).is_some()
        })
        .count()
}

/// Refuses a lowered sequence whose delegated or random target slots did
/// not all reach a declaration carrying their chooser: such a slot would
/// otherwise be declared by the controller.
pub(in crate::oracle::canonical) fn require_lowered_target_choosers<T: std::fmt::Debug>(
    cursor: &mut OracleTokenCursor<'_>,
    sequence: &T,
    decisions: &[Value],
) -> MachineResult<()> {
    let parsed = parsed_delegated_slots(sequence);
    if parsed == 0 {
        return Ok(());
    }
    cursor.enter("lower.target-chooser.declaration");
    cursor.require(
        lowered_delegated_declarations(decisions) >= parsed,
        "a declaration for each target slot picked by another player or at random",
    )
}

#[cfg(test)]
#[path = "target_chooser_tests.rs"]
mod tests;
