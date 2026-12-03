//! Static selectors whose filter relates each permanent to an anchor the
//! static source binds alone (`creatures attacking you`, `creatures blocking
//! or blocked by this creature`, CR 506.3, 509.1, 611.3a).
//!
//! A battlefield static has no resolving ability, so the relation leaves are
//! prepared on the static source (`prepare_relations_for_source`) each time
//! the selector is read: a player role relative to the source's controller,
//! the source itself, the permanent it is attached to, or a query whose
//! filter and controllers need no binding. Every other leaf keeps the printed
//! static permanent matcher, as for any static selector.
//!
//! Event observers bind the same relation leaves on the observing source
//! (`permanent_matches_source_related_filter`).
//!
//! Only the consumers that dispatch here admit such a selector
//! (`modifyPowerToughness`, and `grantKeyword` for keywords read through the
//! shared keyword query). Any other static modifier keeps refusing a relation
//! in its selector: its matcher would never see the relation.

use serde_json::Value;

use super::object_relation_eval::{
    filter_has_relation, is_relation_kind, target_filter_supported_with_relations,
};
use super::{
    CardInstance, GameEngine, described_object_anchor, matches_permanent_filter,
    object_predicate_eval, permanent_filter_supported, player_reference_supported,
    runtime_object_filter::ObjectFilterView, value_kind,
};

/// A permanent filter whose relation leaves a source binds alone
/// (`prepare_relations_for_source`): a player role relative to the source's
/// controller, an extremum among a source-relative group, the source, the
/// permanent it is attached to, a query that needs no binding, or a share of
/// a characteristic with its linked exile (`the exiled card`). An ownership
/// relation names a player query, not a source anchor, and refuses. Every
/// other leaf is the shared permanent filter.
pub(super) fn source_relation_filter_supported(filter: &Value) -> bool {
    match value_kind(filter) {
        Some(object_predicate_eval::OWNED_BY) => false,
        Some(kind) if is_relation_kind(kind) => {
            target_filter_supported_with_relations(filter)
                || described_object_anchor::static_spell_filter_supported(filter)
        }
        Some("and" | "or") => filter["operands"].as_array().is_some_and(|operands| {
            !operands.is_empty() && operands.iter().all(source_relation_filter_supported)
        }),
        Some("not") => source_relation_filter_supported(&filter["operand"]),
        _ => permanent_filter_supported(filter),
    }
}

/// A filter with at least one relation, every one of them bound by the
/// observing or static source (`source_relation_filter_supported`).
pub(super) fn related_source_filter_supported(filter: &Value) -> bool {
    filter_has_relation(filter) && source_relation_filter_supported(filter)
}

/// The source-relative controller scopes `static_selector_relations_match`
/// reads.
fn static_controller_supported(controller: &Value) -> bool {
    match value_kind(controller) {
        Some("controllerOf") => {
            player_reference_supported(controller)
                && matches!(
                    value_kind(&controller["object"]),
                    Some("self" | "abilitySource")
                )
        }
        Some("opponentsOf") => {
            value_kind(&controller["player"]) == Some("controllerOf")
                && matches!(
                    value_kind(&controller["player"]["object"]),
                    Some("self" | "abilitySource")
                )
        }
        _ => false,
    }
}

/// A `permanents` selector whose filter has a relation the static source
/// prepares, with the selector fields the static matcher reads.
pub(super) fn related_static_selector_supported(objects: &Value) -> bool {
    value_kind(objects) == Some("permanents")
        && related_source_filter_supported(&objects["where"])
        && objects.get("history").is_none()
        && objects.get("excludeSource").is_none_or(Value::is_boolean)
        && objects
            .get("ownership")
            .is_none_or(|value| matches!(value.as_str(), Some("owned" | "notOwned")))
        && objects
            .get("controller")
            .is_none_or(static_controller_supported)
}

/// Whether `objects` is a related static selector (the dispatch test of the
/// consumers; their validators admitted it).
pub(super) fn is_related_static_selector(objects: &Value) -> bool {
    value_kind(objects) == Some("permanents") && filter_has_relation(&objects["where"])
}

impl GameEngine {
    /// Whether `permanent` matches a related static selector of `source`. A
    /// relation the source cannot prepare matches nothing.
    pub(super) fn related_static_selector_matches(
        &self,
        source: &CardInstance,
        selector: &Value,
        permanent: &CardInstance,
    ) -> bool {
        if !is_related_static_selector(selector) {
            return false;
        }
        let Some(filter) = self.prepare_relations_for_source(&selector["where"], Some(source))
        else {
            return false;
        };
        Self::static_selector_relations_match(source, selector, permanent)
            && !(selector["excludeSource"].as_bool().unwrap_or(false)
                && source.instance_id == permanent.instance_id)
            && self.permanent_matches_prepared_static_filter(permanent, &filter)
    }

    /// A static selector of `source`, related or printed.
    pub(super) fn static_or_related_selector_matches(
        &self,
        source: &CardInstance,
        selector: &Value,
        permanent: &CardInstance,
    ) -> bool {
        if is_related_static_selector(selector) {
            self.related_static_selector_matches(source, selector, permanent)
        } else {
            Self::static_selector_matches(source, selector, permanent)
        }
    }

    /// Whether `permanent` matches a filter whose relation leaves `source`
    /// binds (`related_source_filter_supported`), every other leaf read on
    /// the permanent's effective characteristics: an event observer's
    /// subject (`a land with the same name as the exiled card`). A relation
    /// the source cannot prepare matches nothing.
    pub(super) fn permanent_matches_source_related_filter(
        &self,
        source: &CardInstance,
        permanent: &CardInstance,
        filter: &Value,
    ) -> bool {
        self.prepare_relations_for_source(filter, Some(source))
            .is_some_and(|prepared| self.permanent_matches_effective_filter(permanent, &prepared))
    }

    /// The prepared relation leaves read from game state; every other leaf
    /// is the printed static permanent matcher.
    fn permanent_matches_prepared_static_filter(
        &self,
        permanent: &CardInstance,
        filter: &Value,
    ) -> bool {
        match value_kind(filter) {
            Some(kind) if is_relation_kind(kind) => {
                self.eval_object_relation(filter, ObjectFilterView::Permanent(permanent))
            }
            Some("and") => filter["operands"].as_array().is_some_and(|operands| {
                operands.iter().all(|operand| {
                    self.permanent_matches_prepared_static_filter(permanent, operand)
                })
            }),
            Some("or") => filter["operands"].as_array().is_some_and(|operands| {
                operands.iter().any(|operand| {
                    self.permanent_matches_prepared_static_filter(permanent, operand)
                })
            }),
            Some("not") => {
                !self.permanent_matches_prepared_static_filter(permanent, &filter["operand"])
            }
            _ => matches_permanent_filter(permanent, filter),
        }
    }
}

#[cfg(test)]
#[path = "static_related_selector_tests.rs"]
mod tests;
