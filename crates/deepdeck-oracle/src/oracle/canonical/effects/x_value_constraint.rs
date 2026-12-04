//! Applies an `X can't be BOUND.` sentence (CR 107.3, 601.2b, 602.2b) to the
//! declaration that announces X.
//!
//! The sentence is a rule of the ability that announces X, not an effect: it
//! bounds the `xValue` number chosen while casting the spell or activating the
//! ability. The ability boundary hands this module the last sentence of an
//! ability, or a paragraph that consists of nothing else; the ability parent
//! is parsed without it and the bound is then written onto its own `xValue`
//! declaration. A rule that announces no X (a triggered `you may pay {X}`,
//! a spell without {X} in its mana cost) fails explicitly; the bound is never
//! dropped and never borrowed by another face.
use super::super::*;
use crate::oracle::model::{ParserDiagnostic, RecognizedEntity};

const X_VALUE: &str = "xValue";

/// The final `X can't be BOUND.` sentence of an ability's tokens: the byte
/// offset where the sentence starts and its reading. `None` when the tokens
/// do not end with such a sentence at the top level (inside a modal bullet,
/// a quoted ability or a parenthesis it belongs to that inner text, which
/// keeps its own explicit failure).
pub(in crate::oracle::canonical) fn final_x_value_constraint_sentence(
    tokens: &[RecognizedEntity],
) -> Option<(usize, MachineResult<XValueConstraint>)> {
    let nested = tokens.iter().any(|token| {
        matches!(
            token.raw.as_str(),
            "\u{2022}" | "\"" | "\u{201c}" | "\u{201d}"
        )
    });
    if nested {
        return None;
    }
    let mut depth = 0_i32;
    let mut start = None;
    for (index, token) in tokens.iter().enumerate() {
        match token.raw.as_str() {
            "(" => depth += 1,
            ")" => depth -= 1,
            _ => {}
        }
        let sentence_start = index == 0 || tokens[index - 1].raw == ".";
        if depth == 0 && sentence_start {
            let cursor = OracleTokenCursor::new("x-value-constraint", &tokens[index..]);
            if x_value_constraint_starts(&cursor) {
                start = Some(index);
            }
        }
    }
    let start = start?;
    let mut cursor = OracleTokenCursor::new("x-value-constraint", &tokens[start..]);
    let reading = recognize_x_value_constraint(&mut cursor);
    // A complete sentence followed by further text is not the final
    // sentence: the ordinary parser reads (and reports) the whole ability.
    if reading.is_ok() && cursor.finish().is_err() {
        return None;
    }
    Some((tokens[start].span_start, reading))
}

/// Writes the bound onto the `xValue` declaration of `rule`. A spell face
/// with {X} in its mana cost announces X while casting (CR 601.2b); its
/// spell rule receives the explicit declaration that carries the bound. Any
/// other rule must already declare X. Returns the expected-grammar text of
/// the failure.
pub(in crate::oracle::canonical) fn apply_x_value_constraint(
    rule: &mut Value,
    constraint: &XValueConstraint,
    face_mana_cost_has_x: bool,
) -> Result<(), &'static str> {
    let declares_x = |rule: &Value| {
        rule["declaration"]["decisions"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|decision| {
                decision["id"].as_str() == Some(X_VALUE)
                    && decision["kind"].as_str() == Some("chooseNumber")
            })
    };
    if !declares_x(rule) {
        if rule["kind"].as_str() != Some("spellAbility") || !face_mana_cost_has_x {
            return Err(
                "an ability that announces X: an xValue declaration or {X} in this spell's mana cost",
            );
        }
        if rule["declaration"].is_null() {
            rule["declaration"] = json!({ "kind": "castingDeclaration", "decisions": [] });
        }
        let Some(decisions) = rule["declaration"]["decisions"].as_array_mut() else {
            return Err("a casting declaration with a decision list");
        };
        // X is announced before targets and other choices (CR 601.2b-c).
        decisions.insert(0, x_value());
    }
    let decision = rule["declaration"]["decisions"]
        .as_array_mut()
        .and_then(|decisions| {
            decisions.iter_mut().find(|decision| {
                decision["id"].as_str() == Some(X_VALUE)
                    && decision["kind"].as_str() == Some("chooseNumber")
            })
        })
        .ok_or("an xValue declaration")?;
    match constraint {
        XValueConstraint::NonZero => {
            let minimum = decision["minimum"]
                .as_i64()
                .ok_or("an xValue declaration with a literal minimum")?;
            decision["minimum"] = json!(minimum.max(1));
        }
        XValueConstraint::AtMost(expression) => {
            if decision.get("maximum").is_some() {
                return Err("an xValue declaration without another maximum");
            }
            let maximum = lower_numeric_expression(expression).ok_or("an executable bound of X")?;
            decision["maximum"] = maximum;
        }
    }
    Ok(())
}

/// The diagnostic of a constraint sentence whose bound the numeric grammar
/// cannot read (`X can't be greater than <unread>.`).
pub(in crate::oracle::canonical) fn x_value_constraint_reading_diagnostic(
    failure: MachineFailure,
) -> ParserDiagnostic {
    ParserDiagnostic {
        code: "oracle_machine_failure".to_string(),
        message: failure.to_string(),
        severity: "unsupported".to_string(),
        automaton: Some(failure.automaton.to_string()),
        state: Some(failure.state.to_string()),
        token_index: None,
        // The sentence's tokens keep their spans in the whole ability text.
        span_start: Some(failure.span_start),
        span_end: Some(failure.span_end),
        expected: Some(failure.expected),
        found: failure.actual,
        trace: Vec::new(),
        owner: None,
    }
}

/// The diagnostic of a constraint that cannot be applied to its ability.
pub(in crate::oracle::canonical) fn x_value_constraint_diagnostic(
    expected: &str,
    text_len: usize,
) -> ParserDiagnostic {
    ParserDiagnostic {
        code: "x_value_constraint_unsupported".to_string(),
        message: format!("`X can't be ...` bounds X, but the ability needs {expected}."),
        severity: "unsupported".to_string(),
        automaton: Some("x-value-constraint".to_string()),
        state: Some("numeric.x-constraint.declaration".to_string()),
        token_index: None,
        span_start: Some(0),
        span_end: Some(text_len),
        expected: Some(expected.to_string()),
        found: None,
        trace: Vec::new(),
        owner: None,
    }
}

#[cfg(test)]
#[path = "x_value_constraint_tests.rs"]
mod tests;
