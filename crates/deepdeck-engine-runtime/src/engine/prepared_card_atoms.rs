//! Card-collection atoms read through the resolving ability's preparation
//! (`prepare_runtime_object_filter`) before any card is matched:
//!
//! - A shared characteristic (`cards with the same name as that land`, `a
//!   creature card that shares a creature type with it`, CR 201.2, 205.3).
//!   The relation atom is the shared object-query relation
//!   (`object_relation_eval.rs`): its anchor is prepared once against the
//!   resolving ability (`prepare_object_relation`, which reads the anchor
//!   where it is now or its last known information, CR 608.2h), and each
//!   candidate card is tested on its definition
//!   (`ObjectFilterView::Definition`).
//! - A mana value compared with an amount (`with mana value less than or
//!   equal to its power`): the preparation evaluates the amount into an
//!   integer (`objectQuery.compare.right`), then the definition comparison
//!   reads it.
//!
//! Every card-collection consumer that prepares its filter admits these
//! atoms here: a card zone query (`cardsInZone`), a filter over bound
//! objects (`filterObjects`), the `where` of an ordinary bound card choice
//! and a reveal-until predicate. A consumer that does not prepare its filter
//! keeps refusing them, and the other relation kinds read battlefield state
//! (attachments, blocks) that a card has not, so they stay refused in card
//! domains.
use super::*;

/// One `sharesCharacteristic` leaf whose characteristic and anchor the
/// shared relation evaluator prepares.
fn card_share_supported(leaf: &Value) -> bool {
    value_kind(leaf) == Some("sharesCharacteristic")
        && object_relation_eval::relation_atom_supported(leaf)
}

/// `manaValueOf(candidate) OP amount` whose amount is not a literal: the
/// preparation reads it once for the resolving ability.
fn prepared_mana_value_comparison_supported(leaf: &Value) -> bool {
    value_kind(leaf) == Some("compare")
        && value_kind(&leaf["left"]) == Some("manaValueOf")
        && value_kind(&leaf["left"]["object"]) == Some("candidate")
        && matches!(
            leaf["operator"].as_str(),
            Some(">=" | ">" | "<=" | "<" | "==")
        )
        && integer_value(&leaf["right"]).is_none()
        && numeric_expression_supported(&leaf["right"])
}

/// One `couldEnchant` leaf (`an Aura card that could enchant it`, CR
/// 303.4a): its anchor is prepared like a share's, and each candidate card's
/// printed enchant ability is tested against it.
fn card_could_enchant_supported(leaf: &Value) -> bool {
    value_kind(leaf) == Some(object_relation_eval::COULD_ENCHANT)
        && object_relation_eval::relation_atom_supported(leaf)
}

/// One leaf this module admits in a prepared card collection.
pub(super) fn prepared_card_atom_supported(leaf: &Value) -> bool {
    card_share_supported(leaf)
        || card_could_enchant_supported(leaf)
        || prepared_mana_value_comparison_supported(leaf)
}

/// A card filter whose leaves are ordinary card atoms or prepared atoms.
pub(super) fn card_filter_with_prepared_atoms_supported(filter: &Value) -> bool {
    match value_kind(filter) {
        Some("and" | "or") => filter["operands"].as_array().is_some_and(|operands| {
            !operands.is_empty()
                && operands
                    .iter()
                    .all(card_filter_with_prepared_atoms_supported)
        }),
        Some("not") => card_filter_with_prepared_atoms_supported(&filter["operand"]),
        _ => prepared_card_atom_supported(filter) || card_filter_supported(filter),
    }
}

/// Whether `filter` contains a prepared atom anywhere.
pub(super) fn filter_has_prepared_card_atom(filter: &Value) -> bool {
    match value_kind(filter) {
        Some("and" | "or") => filter["operands"]
            .as_array()
            .is_some_and(|operands| operands.iter().any(filter_has_prepared_card_atom)),
        Some("not") => filter_has_prepared_card_atom(&filter["operand"]),
        _ => prepared_card_atom_supported(filter),
    }
}
