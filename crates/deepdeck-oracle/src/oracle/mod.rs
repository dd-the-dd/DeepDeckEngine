mod ability_catalog;
mod audit;
#[cfg(feature = "automata-trace")]
mod automata_trace;
mod band_gate;
mod canonical;
mod card_structure;
mod characteristic_vocabulary;
mod contextual_binding;
mod cost_paid_set_binding;
mod counter_name;
mod entry_choice_binding;
mod model;
mod pipeline;
mod syntax;

#[cfg(test)]
mod ability_catalog_tests;
#[cfg(test)]
mod audit_tests;
#[cfg(test)]
mod contextual_binding_tests;

#[cfg(feature = "automata-trace")]
pub use automata_trace::{
    AutomataTrace, AutomataTraceEvent, AutomataTraceEventKind, TracedOracleCardParseResult,
    parse_oracle_card_native_traced,
};
pub use card_structure::{
    CardPartRole, CardStructureFailure, CardStructureKind, CardStructurePart, CardStructurePlan,
    CommandZoneFace, attraction_face, command_zone_face, contraption_face, emblem_face,
    plan_card_structure,
};
pub use model::{
    AbilitySource, OracleAuditStage, OracleCardFace, OracleCardParseRequest, OracleCardParseResult,
    ParsedOracleAbility, RecognizerProvenance,
};
pub use pipeline::{parse_oracle_card, parse_oracle_card_native};

pub fn compile_named_token_catalog_rules(
    token_name: &str,
    type_line: &str,
    oracle: &str,
) -> Option<Vec<serde_json::Value>> {
    canonical::compile_named_token_catalog_rules(token_name, type_line, oracle)
}

/// The event kinds the parser admits by kind alone for a triggered ability
/// that functions from a card zone (CR 113.6). The runtime's own observers
/// must observe each of them (parser/runtime contract test).
pub fn card_zone_observed_event_kinds() -> &'static [&'static str] {
    canonical::card_zone_observed_event_kinds()
}

/// The playable rules of one parsed ability rule. A template keyword (CR 702)
/// is parsed as one `keywordExpansion` holding the rules of its definition;
/// they are returned with the keyword's provenance. Any other rule is
/// returned unchanged.
pub fn keyword_expansion_rules(rule: &serde_json::Value) -> Vec<serde_json::Value> {
    canonical::keyword_expansion_rules(rule)
}
