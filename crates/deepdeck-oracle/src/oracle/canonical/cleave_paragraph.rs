//! The two readings of a spell paragraph on a face with Cleave (CR
//! 702.148a). A spell cast for its cleave cost has the words in square
//! brackets removed; otherwise the brackets are only punctuation and the
//! words stay. The bracket pairs are tokens of the paragraph's one token
//! stream: each reading is that stream without the bracket tokens, or
//! without each bracketed span, compiled by the ordinary per-ability parser
//! in the face's context. The two compiled rules then become one spell rule
//! whose effects branch on `wasCastWithAlternativeCost(cleave)`, the
//! condition the alternative-cost keyword's own lowering declares. No word
//! is reinterpreted here and no reading is approximated: either reading's
//! failure is the paragraph's failure.

use super::machine::{MachineFailure, OracleTokenCursor};
use super::{CanonicalParseOutcome, CanonicalRuleDraft};
use crate::oracle::model::RecognizedEntity;
use crate::oracle::syntax::recognize_oracle_entities;
use serde_json::{Value, json};

const CLEAVE_MODE: &str = "cleave";

/// The two texts of a bracketed paragraph: brackets removed (normal cast)
/// and bracketed words removed (cleave cast).
pub(crate) struct CleaveReadings {
    normal: String,
    cleaved: String,
}

/// Whether one paragraph of the face opens with the `Cleave {` keyword
/// introducer. A lexical gate only: the paragraph is tokenized once by its
/// own ability parser, which validates the keyword (`automata/cleave.rs`);
/// a bracketed paragraph of a face without that introducer keeps the
/// ordinary reading, whose brackets fail explicitly.
pub(crate) fn is_cleave_keyword_line(text: &str) -> bool {
    let mut words = text.split_whitespace();
    words
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("cleave"))
        && words.next().is_some_and(|cost| cost.starts_with('{'))
}

fn joined(text: &str, kept: &[(usize, usize)]) -> String {
    let mut out = String::new();
    for &(start, end) in kept {
        out.push_str(&text[start..end]);
    }
    // Removing words leaves the spaces around them and before punctuation.
    let mut collapsed = String::with_capacity(out.len());
    for word in out.split_whitespace() {
        let attaches = word.starts_with(['.', ',', ';', ':', ')']);
        if !collapsed.is_empty() && !attaches {
            collapsed.push(' ');
        }
        collapsed.push_str(word);
    }
    collapsed
}

/// The readings of `text` when the face has Cleave and the paragraph has
/// bracket tokens; `None` when it has neither. A bracket without its pair
/// or a nested bracket is an explicit failure.
pub(crate) fn cleave_readings(
    face_has_cleave: bool,
    text: &str,
) -> Option<Result<CleaveReadings, MachineFailure>> {
    if !face_has_cleave {
        return None;
    }
    let tokens: Vec<RecognizedEntity> = recognize_oracle_entities(text);
    if !tokens
        .iter()
        .any(|token| token.raw == "[" || token.raw == "]")
    {
        return None;
    }
    let mut cursor = OracleTokenCursor::new("cleave-paragraph", &tokens);
    cursor.enter("cleave.paragraph.brackets");
    let mut normal = Vec::new();
    let mut cleaved = Vec::new();
    let mut previous_end = 0;
    let mut open: Option<usize> = None;
    for (index, token) in tokens.iter().enumerate() {
        match (token.raw.as_str(), open) {
            ("[", None) => {
                normal.push((previous_end, token.span_start));
                cleaved.push((previous_end, token.span_start));
                previous_end = token.span_end;
                open = Some(index);
            }
            ("]", Some(_)) => {
                normal.push((previous_end, token.span_start));
                previous_end = token.span_end;
                open = None;
            }
            ("[" | "]", _) => {
                let _ = cursor.advance_to(index);
                return Some(Err(
                    cursor.fail("one pair of square brackets around removable words")
                ));
            }
            _ => {}
        }
    }
    if open.is_some() {
        let _ = cursor.advance_to(tokens.len());
        return Some(Err(
            cursor.fail("the closing square bracket of the removable words")
        ));
    }
    normal.push((previous_end, text.len()));
    cleaved.push((previous_end, text.len()));
    Some(Ok(CleaveReadings {
        normal: joined(text, &normal),
        cleaved: joined(text, &cleaved),
    }))
}

fn cleave_paid() -> Value {
    json!({"kind": "wasCastWithAlternativeCost", "mode": CLEAVE_MODE})
}

fn with_condition(mut decision: Value, condition: Value) -> Value {
    decision["condition"] = match decision.get("condition").cloned() {
        Some(previous) if !previous.is_null() => {
            json!({"kind": "and", "operands": [previous, condition]})
        }
        _ => condition,
    };
    decision
}

/// Renames the references of the cleave reading to one of its decisions.
fn rename_decision_references(value: &mut Value, from: &str, to: &str) -> usize {
    match value {
        Value::Object(map) => {
            let mut renamed = 0;
            let referring_key = match map.get("kind").and_then(Value::as_str) {
                Some("chosenTarget" | "chosenTargets") => Some("id"),
                Some("decisionResult") => Some("decisionId"),
                _ => None,
            };
            if let Some(key) = referring_key
                && map.get(key).and_then(Value::as_str) == Some(from)
            {
                map.insert(key.to_owned(), json!(to));
                renamed += 1;
            }
            renamed
                + map
                    .values_mut()
                    .map(|child| rename_decision_references(child, from, to))
                    .sum::<usize>()
        }
        Value::Array(items) => items
            .iter_mut()
            .map(|item| rename_decision_references(item, from, to))
            .sum(),
        _ => 0,
    }
}

fn mentions(value: &Value, text: &str) -> bool {
    match value {
        Value::String(value) => value == text,
        Value::Array(items) => items.iter().any(|item| mentions(item, text)),
        Value::Object(map) => map.values().any(|child| mentions(child, text)),
        _ => false,
    }
}

/// One spell rule from the normal and cleave rules: shared declarations
/// stay; a decision of only one reading is declared only when its reading
/// is cast; the effects branch on the cleave payment.
fn compose_readings(normal: &Value, cleaved: &Value) -> Result<Value, &'static str> {
    if normal["kind"].as_str() != Some("spellAbility")
        || cleaved["kind"].as_str() != Some("spellAbility")
    {
        return Err("a spell paragraph whose readings are both spell rules");
    }
    let strip = |rule: &Value| {
        let mut rule = rule.clone();
        if let Some(map) = rule.as_object_mut() {
            map.remove("effects");
            map.remove("declaration");
        }
        rule
    };
    if strip(normal) != strip(cleaved) {
        return Err("readings that differ only in their declarations and effects");
    }
    let mut rule = normal.clone();
    let mut cleaved_effects = cleaved["effects"].clone();
    if normal.get("declaration") != cleaved.get("declaration") {
        let declaration_rest = |rule: &Value| {
            let mut declaration = rule.get("declaration").cloned().unwrap_or(json!({}));
            if let Some(map) = declaration.as_object_mut() {
                map.remove("decisions");
            }
            declaration
        };
        if declaration_rest(normal) != declaration_rest(cleaved) {
            return Err("readings whose declarations differ only in their decisions");
        }
        let decisions = |rule: &Value| {
            rule["declaration"]["decisions"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        };
        let normal_decisions = decisions(normal);
        let cleaved_decisions = decisions(cleaved);
        let mut merged = Vec::new();
        for decision in &normal_decisions {
            if cleaved_decisions.contains(decision) {
                merged.push(decision.clone());
            } else {
                merged.push(with_condition(
                    decision.clone(),
                    json!({"kind": "not", "operand": cleave_paid()}),
                ));
            }
        }
        for decision in &cleaved_decisions {
            if normal_decisions.contains(decision) {
                continue;
            }
            let mut decision = decision.clone();
            if let Some(id) = decision["id"].as_str().map(str::to_owned)
                && normal_decisions
                    .iter()
                    .any(|other| other["id"].as_str() == Some(id.as_str()))
            {
                let renamed = format!("{id}:{CLEAVE_MODE}");
                rename_decision_references(&mut cleaved_effects, &id, &renamed);
                if mentions(&cleaved_effects, &id) {
                    return Err("decisions of the cleave reading referred to only by id");
                }
                decision["id"] = json!(renamed);
            }
            merged.push(with_condition(decision, cleave_paid()));
        }
        rule["declaration"]["decisions"] = Value::Array(merged);
    }
    rule["effects"] = json!([{
        "kind": "conditionalEffect",
        "condition": cleave_paid(),
        "then": cleaved_effects,
        "else": normal["effects"].clone(),
    }]);
    Ok(rule)
}

/// Compiles both readings with the face's per-ability parser and composes
/// them. The first failing reading's failure is the paragraph's.
pub(crate) fn compile_cleave_paragraph(
    readings: Result<CleaveReadings, MachineFailure>,
    compile: &mut dyn FnMut(&str) -> CanonicalParseOutcome,
) -> CanonicalParseOutcome {
    let readings = match readings {
        Ok(readings) => readings,
        Err(failure) => {
            return CanonicalParseOutcome::Failed {
                failure,
                recognizer: crate::oracle::model::RecognizerProvenance::Native,
            };
        }
    };
    let normal = compile(&readings.normal);
    let CanonicalParseOutcome::Parsed {
        draft: normal,
        recognizer,
    } = normal
    else {
        return normal;
    };
    let cleaved = compile(&readings.cleaved);
    let CanonicalParseOutcome::Parsed { draft: cleaved, .. } = cleaved else {
        return cleaved;
    };
    match compose_readings(&normal.rule, &cleaved.rule) {
        Ok(rule) => {
            let mut operations = vec![
                "Compile the spell paragraph with its square brackets removed".to_string(),
                "Compile the spell paragraph with its bracketed words removed (CR 702.148a)"
                    .to_string(),
                "Branch the effects on the cleave alternative cost".to_string(),
            ];
            operations.extend(normal.operations);
            CanonicalParseOutcome::Parsed {
                draft: CanonicalRuleDraft {
                    operations,
                    rule,
                    construction: normal.construction,
                },
                recognizer,
            }
        }
        Err(expected) => {
            let tokens = recognize_oracle_entities(&readings.normal);
            let mut cursor = OracleTokenCursor::new("cleave-paragraph", &tokens);
            cursor.enter("cleave.paragraph.composition");
            CanonicalParseOutcome::Failed {
                failure: cursor.fail(expected),
                recognizer,
            }
        }
    }
}
