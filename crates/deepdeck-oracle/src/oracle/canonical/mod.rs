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

/// The final `X can't be BOUND.` sentence of an ability (CR 107.3, 601.2b):
/// the byte offset where it starts, so the ability is parsed without it, and
/// the bound its parent applies with [`apply_x_value_constraint_sentence`].
/// A sentence whose bound cannot be read is an explicit diagnostic.
#[derive(Clone)]
pub(crate) struct XValueConstraintSentence {
    pub(crate) start: usize,
    constraint: Result<XValueConstraint, crate::oracle::model::ParserDiagnostic>,
}

pub(crate) fn final_x_value_constraint(
    tokens: &[crate::oracle::model::RecognizedEntity],
) -> Option<XValueConstraintSentence> {
    let (start, reading) = effects::final_x_value_constraint_sentence(tokens)?;
    Some(XValueConstraintSentence {
        start,
        constraint: reading.map_err(effects::x_value_constraint_reading_diagnostic),
    })
}

/// Writes the sentence's bound onto the `xValue` declaration of `rule`.
pub(crate) fn apply_x_value_constraint_sentence(
    rule: &mut Value,
    sentence: &XValueConstraintSentence,
    face_mana_cost_has_x: bool,
    text_len: usize,
) -> Result<(), crate::oracle::model::ParserDiagnostic> {
    let constraint = sentence.constraint.as_ref().map_err(Clone::clone)?;
    effects::apply_x_value_constraint(rule, constraint, face_mana_cost_has_x)
        .map_err(|expected| effects::x_value_constraint_diagnostic(expected, text_len))
}

/// The diagnostic of a bounding paragraph with no ability of its face that
/// announces X before it.
pub(crate) fn x_value_constraint_without_announcer(
    text_len: usize,
) -> crate::oracle::model::ParserDiagnostic {
    effects::x_value_constraint_diagnostic(
        "a preceding ability of this face that announces X",
        text_len,
    )
}

impl XValueConstraintSentence {
    /// The diagnostic of a sentence whose bound could not be read.
    pub(crate) fn reading_failure(&self) -> Option<&crate::oracle::model::ParserDiagnostic> {
        self.constraint.as_ref().err()
    }
}

pub(crate) fn compile_named_token_catalog_rules(
    token_name: &str,
    type_line: &str,
    oracle: &str,
) -> Option<Vec<Value>> {
    automata::compile_named_token_catalog_rules(token_name, type_line, oracle)
}

pub(crate) fn card_zone_observed_event_kinds() -> &'static [&'static str] {
    effects::trigger_card_zone_event_kinds()
}
