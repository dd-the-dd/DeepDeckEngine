//! Applies the sentences that declare X (CR 107.3, 601.2b, 602.2b) to the
//! declaration that announces X: a bound (`X can't be 0.`), a definition
//! (`X is the number of pin counters on this artifact.`) and, inside modal
//! bullets, the mana type of its units (`Spend only white mana on X.`).
//!
//! Such a sentence is a rule of the ability that announces X, not an effect:
//! it bounds, determines or restricts the `xValue` number chosen while
//! casting the spell or activating the ability. The ability boundary hands
//! this module the ability's tokens; the sentences are removed wherever they
//! stand at the top level (or once per mode, when every mode repeats the same
//! declaration), the ability parent is parsed without them and the
//! declarations are then written onto its own `xValue` declaration. A rule
//! that announces no X (a triggered `you may pay {X}`, a spell without {X} in
//! its mana cost) fails explicitly; a declaration is never dropped and never
//! borrowed by another face.
use super::super::*;
use crate::oracle::model::{ParserDiagnostic, RecognizedEntity};

const X_VALUE: &str = "xValue";

/// The declaration sentences of X in an ability's tokens: the byte ranges
/// the ability is parsed without, and their readings in text order.
pub(in crate::oracle::canonical) struct XDeclarationSentences {
    /// Half-open byte ranges in the ability text, each one sentence with the
    /// whitespace before it, in text order.
    pub ranges: Vec<(usize, usize)>,
    /// The declarations, or the first sentence whose value cannot be read.
    pub reading: MachineResult<Vec<XValueConstraint>>,
}

/// The quotation marks that open or close a quoted ability.
fn is_quotation_mark(raw: &str) -> bool {
    matches!(raw, "\"" | "\u{201c}" | "\u{201d}")
}

const BULLET: &str = "\u{2022}";

/// One declaration sentence found at a top-level sentence start.
struct FoundDeclaration {
    /// The modal segment it stands in: 0 before the first bullet, `n` in the
    /// `n`th bullet.
    segment: usize,
    range: (usize, usize),
    reading: MachineResult<XValueConstraint>,
}

/// Reads the declaration sentence at the start of `tokens`, if one starts
/// there: its width in tokens and its reading. A mana-type sentence is a
/// declaration only inside a mode: at the top level its readers are the
/// activation and cast restrictions (`activation_restriction.rs`).
fn declaration_at(
    tokens: &[RecognizedEntity],
    in_mode: bool,
) -> Option<(usize, MachineResult<XValueConstraint>)> {
    let probe = OracleTokenCursor::new("x-value-declaration", tokens);
    let read: fn(&mut OracleTokenCursor<'_>) -> MachineResult<XValueConstraint> =
        if x_value_constraint_starts(&probe) {
            recognize_x_value_constraint
        } else if x_value_definition_starts(&probe) {
            recognize_x_value_definition
        } else if in_mode && x_mana_restriction_starts(&probe) {
            recognize_x_mana_type_declaration
        } else {
            return None;
        };
    let mut cursor = OracleTokenCursor::new("x-value-declaration", tokens);
    let reading = read(&mut cursor);
    Some((cursor.position(), reading))
}

/// The sentences of an ability's tokens that declare X (CR 107.3): each one
/// starts a top-level sentence (outside parentheses) and ends with its own
/// terminator. Inside modal bullets a declaration is removed only when every
/// mode repeats the same declarations, which then apply once to the ability
/// that announces X; any other placement in modes, and every quoted ability,
/// is left to the ordinary parser, which reads (and reports) the whole text.
/// `None` when no declaration sentence is present.
pub(in crate::oracle::canonical) fn x_declaration_sentences(
    tokens: &[RecognizedEntity],
) -> Option<XDeclarationSentences> {
    if tokens.iter().any(|token| is_quotation_mark(&token.raw)) {
        return None;
    }
    let mut found = Vec::new();
    let mut depth = 0_i32;
    let mut segment = 0_usize;
    let mut index = 0_usize;
    while index < tokens.len() {
        match tokens[index].raw.as_str() {
            "(" => depth += 1,
            ")" => depth -= 1,
            BULLET => segment += 1,
            _ => {}
        }
        let sentence_start = index == 0 || matches!(tokens[index - 1].raw.as_str(), "." | BULLET);
        let declaration = (depth == 0 && sentence_start)
            .then(|| declaration_at(&tokens[index..], segment > 0))
            .flatten();
        let Some((width, reading)) = declaration else {
            index += 1;
            continue;
        };
        let start = index
            .checked_sub(1)
            .map_or(0, |previous| tokens[previous].span_end);
        if reading.is_err() {
            // The first sentence whose value cannot be read is the
            // diagnostic of the whole ability.
            let end = tokens.last().map_or(start, |token| token.span_end);
            return Some(XDeclarationSentences {
                ranges: vec![(start, end)],
                reading: reading.map(|constraint| vec![constraint]),
            });
        }
        let width = width.max(1);
        found.push(FoundDeclaration {
            segment,
            range: (start, tokens[index + width - 1].span_end),
            reading,
        });
        index += width;
    }
    if found.is_empty() {
        return None;
    }
    let mut ranges = Vec::new();
    let mut declarations = Vec::new();
    let mut per_mode: Vec<Vec<XValueConstraint>> = vec![Vec::new(); segment];
    for found in found {
        ranges.push(found.range);
        let Ok(constraint) = found.reading else {
            return None;
        };
        match found.segment.checked_sub(1) {
            None => declarations.push(constraint),
            Some(mode) => per_mode[mode].push(constraint),
        }
    }
    // A mode's declaration bounds only that mode's X; it is a declaration
    // of the announcing ability only when every mode states the same ones
    // (CR 700.2, 107.3).
    if per_mode.iter().any(|mode| !mode.is_empty()) {
        let first = &per_mode[0];
        if per_mode.iter().any(|mode| mode != first) {
            return None;
        }
        declarations.extend(first.iter().cloned());
    }
    Some(XDeclarationSentences {
        ranges,
        reading: Ok(declarations),
    })
}

/// The ability text without its declaration sentences, trimmed.
pub(in crate::oracle::canonical) fn text_without_x_declarations(
    text: &str,
    ranges: &[(usize, usize)],
) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut position = 0;
    for &(start, end) in ranges {
        if let Some(piece) = text.get(position..start) {
            kept.push_str(piece);
        }
        position = position.max(end);
    }
    if let Some(rest) = text.get(position..) {
        kept.push_str(rest);
    }
    kept.trim().to_string()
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
    match constraint {
        XValueConstraint::Defined(expression) => return define_activation_x(rule, expression),
        XValueConstraint::ManaType(mana) => return restrict_activation_x_mana(rule, *mana),
        XValueConstraint::NonZero | XValueConstraint::AtMost(_) => {}
    }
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
        XValueConstraint::Defined(_) | XValueConstraint::ManaType(_) => {
            unreachable!("handled before the xValue declaration is located")
        }
    }
    Ok(())
}

/// Whether an activated ability pays `{X}` in one of its mana costs: only
/// such an ability announces X while it is activated (CR 107.3, 602.2b).
fn activation_pays_x(rule: &Value) -> bool {
    rule["kind"].as_str() == Some("activatedAbility")
        && rule["costs"].as_array().into_iter().flatten().any(|cost| {
            cost["kind"].as_str() == Some("payMana")
                && cost["manaCost"]
                    .as_str()
                    .is_some_and(|mana| mana.contains("{X}"))
        })
}

/// `X is NUMERIC.` on an activated ability that pays {X}: the value of X is
/// determined by the definition when the ability is activated instead of
/// being chosen (CR 107.3, 602.2b), so the announced `xValue` decision is
/// replaced by the rule's `activationXValue` expression. An ability without
/// an {X} cost, a second definition, or an already bounded choice fails.
fn define_activation_x(
    rule: &mut Value,
    expression: &NumericExpression,
) -> Result<(), &'static str> {
    if !activation_pays_x(rule) {
        return Err("an activated ability that pays {X} for the value X is defined as");
    }
    if rule.get("activationXValue").is_some() {
        return Err("an activated ability without another definition of X");
    }
    let value = lower_numeric_expression(expression).ok_or("an executable definition of X")?;
    if let Some(decisions) = rule["declaration"]["decisions"].as_array_mut() {
        let unbounded = x_value();
        let mut announced = decisions
            .iter()
            .filter(|decision| decision["id"].as_str() == Some(X_VALUE));
        if announced.any(|decision| decision != &unbounded) {
            return Err("an xValue declaration that no other sentence bounds");
        }
        decisions.retain(|decision| decision["id"].as_str() != Some(X_VALUE));
    }
    rule["activationXValue"] = value;
    Ok(())
}

/// `Spend only COLOR mana on X.` inside a modal activated ability whose
/// every mode repeats it: the units paid for {X} must be of that type
/// (CR 107.3), the same `xManaRestriction` an activation restriction
/// sentence writes. A second, different restriction fails.
fn restrict_activation_x_mana(rule: &mut Value, mana: ManaTypeNode) -> Result<(), &'static str> {
    if !activation_pays_x(rule) {
        return Err("an {X} in the activation cost whose units the restriction pays (CR 107.3)");
    }
    let restriction = json!({
        "mana": mana.ir_symbol(),
        "amount": { "kind": "decisionResult", "decisionId": X_VALUE },
    });
    match rule.get("xManaRestriction") {
        Some(existing) if existing != &restriction => {
            Err("an activated ability without another mana restriction on X")
        }
        _ => {
            rule["xManaRestriction"] = restriction;
            Ok(())
        }
    }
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
        message: format!(
            "A sentence declaring X applies to the X its ability announces, but the ability needs {expected}."
        ),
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
