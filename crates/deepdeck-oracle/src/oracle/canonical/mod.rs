use serde_json::{Value, json};

mod abilities;
mod automata;
mod card_composition;

mod context;

mod dispatch;
mod effects;
mod engine_gap;
mod failure_owner;

mod ir;
mod machine;
#[cfg(test)]
mod machine_tests;
mod numeric;
mod primitive_helpers;

pub(crate) use abilities::keyword_template_expansion::{
    compile_class_level_up_line, expand_keyword_template_line, keyword_expansion_rules,
};
use abilities::*;
use automata::*;
pub(crate) use card_composition::compose_card_rules_for_request;

pub(crate) use context::CanonicalRuleDraft;

#[cfg(test)]
pub(crate) use dispatch::parse_canonical_rule;
pub(crate) use dispatch::{CanonicalParseOutcome, parse_canonical_rule_native};
use effects::*;

use ir::*;
use machine::*;
use numeric::*;
use primitive_helpers::*;

/// The byte offset of the body of a labeled spell paragraph whose failure
/// is an antecedent the paragraph before it may bind (CR 207.2c, 608.2c).
pub(crate) fn spell_paragraph_continuation(
    tokens: &[crate::oracle::model::RecognizedEntity],
    failure_state: &str,
) -> Option<usize> {
    automata::spell_paragraph_continuation(tokens, failure_state)
}

pub(crate) fn compile_named_token_catalog_rules(
    token_name: &str,
    type_line: &str,
    oracle: &str,
) -> Option<Vec<Value>> {
    automata::compile_named_token_catalog_rules(token_name, type_line, oracle)
}

/// The event kinds a triggered ability functioning from a card zone (CR
/// 113.6) is admitted for by kind alone; the parser/runtime contract test
/// compares them with the runtime's observers.
pub(crate) fn card_zone_observed_event_kinds() -> &'static [&'static str] {
    effects::trigger_card_zone_event_kinds()
}
