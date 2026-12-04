//! The parent-facing API of a final `X can't be BOUND.` sentence (CR 107.3,
//! 601.2b): the ability boundary in `pipeline.rs` splits the sentence off,
//! parses the ability without it and then writes the bound onto the
//! ability's own `xValue` declaration. The grammar and the application live
//! in `effects/x_value_constraint.rs`; this module only keeps the crate-level
//! wrappers out of the composition root.
use serde_json::Value;

use super::XValueConstraint;
use super::effects;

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
