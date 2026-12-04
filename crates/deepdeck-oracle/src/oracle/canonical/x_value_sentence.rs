//! The parent-facing API of the sentences that declare X (CR 107.3, 601.2b,
//! 602.2b): `X can't be BOUND.`, `X is NUMERIC.` and, repeated by every
//! mode, `Spend only TYPE mana on X.`. The ability boundary in `pipeline.rs`
//! removes the sentences, parses the ability without them and then writes
//! the declarations onto the ability that announces X. The grammar and the
//! application live in `effects/x_value_constraint.rs`; this module only
//! keeps the crate-level wrappers out of the composition root.
use serde_json::Value;

use super::XValueConstraint;
use super::effects;

/// The declaration sentences of X in an ability: the byte ranges the
/// ability is parsed without, and the declarations its parent applies with
/// [`apply_x_value_constraint_sentence`]. A sentence whose value cannot be
/// read is an explicit diagnostic.
#[derive(Clone)]
pub(crate) struct XValueConstraintSentence {
    ranges: Vec<(usize, usize)>,
    constraints: Result<Vec<XValueConstraint>, crate::oracle::model::ParserDiagnostic>,
}

pub(crate) fn final_x_value_constraint(
    tokens: &[crate::oracle::model::RecognizedEntity],
) -> Option<XValueConstraintSentence> {
    let sentences = effects::x_declaration_sentences(tokens)?;
    Some(XValueConstraintSentence {
        ranges: sentences.ranges,
        constraints: sentences
            .reading
            .map_err(effects::x_value_constraint_reading_diagnostic),
    })
}

/// Writes the sentence's declarations, in text order, onto the rule that
/// announces X.
pub(crate) fn apply_x_value_constraint_sentence(
    rule: &mut Value,
    sentence: &XValueConstraintSentence,
    face_mana_cost_has_x: bool,
    text_len: usize,
) -> Result<(), crate::oracle::model::ParserDiagnostic> {
    let constraints = sentence.constraints.as_ref().map_err(Clone::clone)?;
    constraints.iter().try_for_each(|constraint| {
        effects::apply_x_value_constraint(rule, constraint, face_mana_cost_has_x)
            .map_err(|expected| effects::x_value_constraint_diagnostic(expected, text_len))
    })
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
    /// The diagnostic of a sentence whose value could not be read.
    pub(crate) fn reading_failure(&self) -> Option<&crate::oracle::model::ParserDiagnostic> {
        self.constraints.as_ref().err()
    }

    /// The paragraph text without its declaration sentences.
    pub(crate) fn remaining_text(&self, text: &str) -> String {
        effects::text_without_x_declarations(text, &self.ranges)
    }

    /// Whether the paragraph is only declaration sentences: it amends the
    /// ability announcing X instead of being an ability of its own.
    pub(crate) fn covers_paragraph(&self, text: &str) -> bool {
        self.remaining_text(text).is_empty()
    }
}
