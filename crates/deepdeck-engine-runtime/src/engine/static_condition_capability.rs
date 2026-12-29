//! Shared capability proof for characteristic-independent static conditions.
use super::*;

/// Capability check only; the established shared condition evaluator executes it.
/// A genuine P/T-dependent color rule needs a layered characteristic evaluator.
pub(super) fn condition_is_closed_without_characteristic_reads(
    condition: &Value,
    depth: usize,
) -> bool {
    if depth >= 64 {
        return false;
    }
    match value_kind(condition) {
        Some("compare") => {
            integer_value(&condition["left"]).is_some()
                && integer_value(&condition["right"]).is_some()
                && condition_supported(condition)
        }
        Some("sourceOnBattlefield" | "sourceFlagSet") => condition_supported(condition),
        // Whose turn it is, its phase or step, and the tapped status are no
        // characteristics (CR 109.3).
        Some(
            "duringControllerTurn"
            | "notYourTurn"
            | "duringControllerMainPhase"
            | "duringSteps"
            | "isTapped",
        ) => condition_supported(condition),
        // `as long as this has a loyalty counter on it`: counters on the
        // source are no characteristic either (CR 109.3, 122.1).
        Some("objectMatchesFilter") => {
            value_kind(&condition["object"]) == Some("self")
                && value_kind(&condition["where"]) == Some("hasCounter")
                && condition_supported(condition)
        }
        Some("and" | "or") => condition["operands"].as_array().is_some_and(|operands| {
            !operands.is_empty()
                && operands.iter().all(|operand| {
                    condition_is_closed_without_characteristic_reads(operand, depth + 1)
                })
        }),
        Some("not") => {
            condition_is_closed_without_characteristic_reads(&condition["operand"], depth + 1)
        }
        _ => false,
    }
}

/// Whether no payment out of fixed-output producers can change the answer of
/// a static condition. Such a payment only taps permanents and sacrifices
/// some of its producers: the turn and its step stay what they are, and so
/// do the counters on a source that is still there.
pub(super) fn condition_is_fixed_during_payment(condition: &Value) -> bool {
    fn fixed(condition: &Value) -> bool {
        match value_kind(condition) {
            Some("isTapped" | "sourceFlagSet") => false,
            Some("and" | "or") => condition["operands"]
                .as_array()
                .is_some_and(|operands| operands.iter().all(fixed)),
            Some("not") => fixed(&condition["operand"]),
            _ => true,
        }
    }
    condition_is_closed_without_characteristic_reads(condition, 0) && fixed(condition)
}
