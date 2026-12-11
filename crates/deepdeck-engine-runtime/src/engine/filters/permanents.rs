use super::super::*;

pub(in crate::engine) fn matches_permanent_filter(card: &CardInstance, filter: &Value) -> bool {
    match value_kind(filter) {
        Some("isTapped") => card.tapped,
        Some("isAttacking") => card.flags.get("attacking").copied().unwrap_or(false),
        Some("isBlocking") => card.flags.get("blocking").copied().unwrap_or(false),
        Some("hasCounter") => counter_presence_matches(&card.counters, filter),
        Some("hasDesignation") => permanent_has_designation(card, filter),
        Some("enteredThisTurn") => card.flags.get("enteredThisTurn").copied().unwrap_or(false),
        Some("or") => filter["operands"].as_array().is_some_and(|values| {
            values
                .iter()
                .any(|value| matches_permanent_filter(card, value))
        }),
        Some("and") => filter["operands"].as_array().is_some_and(|values| {
            values
                .iter()
                .all(|value| matches_permanent_filter(card, value))
        }),
        Some("not") => !matches_permanent_filter(card, &filter["operand"]),
        _ => matches_card_filter(
            object_predicate::DefinitionView::for_permanent(card),
            filter,
        ),
    }
}

/// CR 701.37b, 702.112b, 701.60b: a designation stays on the permanent
/// until it leaves the battlefield; it is the permanent's flag of that name.
pub(in crate::engine) fn permanent_has_designation(card: &CardInstance, filter: &Value) -> bool {
    filter["designation"]
        .as_str()
        .is_some_and(|designation| card.flags.get(designation).copied().unwrap_or(false))
}
