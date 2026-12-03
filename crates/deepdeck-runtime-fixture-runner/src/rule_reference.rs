//! `ruleFrom`: a runtime fixture executes the exact rule pinned by a parser
//! fixture instead of a hand-copied one, so the runtime proof and the parser
//! proof cannot drift apart.
//!
//! ```json
//! "ruleFrom": {
//!   "parserFixture": "../../deepdeck-parser-fixture-runner/fixtures/x.json",
//!   "case": "exact-card",
//!   "ability": 0
//! }
//! ```
//!
//! `parserFixture` is relative to the runtime fixture file. The named case
//! must pin that ability's exact `rule` (or a `ruleFrom` ground-truth
//! reference, resolved relative to the parser fixture). The runner reads the
//! JSON only; it never links the parser.

use serde_json::Value;
use std::fs;
use std::path::Path;

/// Replaces a top-level `ruleFrom` with the referenced `rule`.
pub(crate) fn resolve(fixture: &mut Value, base: &Path) -> Result<(), String> {
    let Some(object) = fixture.as_object_mut() else {
        return Ok(());
    };
    let Some(reference) = object.remove("ruleFrom") else {
        return Ok(());
    };
    if object.contains_key("rule") {
        return Err("fixture must use either rule or ruleFrom, not both".to_string());
    }
    let rule = referenced_rule(&reference, base)?;
    object.insert("rule".to_string(), rule);
    Ok(())
}

fn referenced_rule(reference: &Value, base: &Path) -> Result<Value, String> {
    let fields = reference
        .as_object()
        .ok_or_else(|| "ruleFrom must be an object".to_string())?;
    if let Some(unknown) = fields
        .keys()
        .find(|key| !matches!(key.as_str(), "parserFixture" | "case" | "ability"))
    {
        return Err(format!("ruleFrom has unknown field {unknown:?}"));
    }
    let fixture_path = fields
        .get("parserFixture")
        .and_then(Value::as_str)
        .ok_or_else(|| "ruleFrom.parserFixture must be a string".to_string())?;
    let case_id = fields
        .get("case")
        .and_then(Value::as_str)
        .ok_or_else(|| "ruleFrom.case must be a string".to_string())?;
    let ability = fields
        .get("ability")
        .and_then(Value::as_u64)
        .ok_or_else(|| "ruleFrom.ability must be a non-negative integer".to_string())?;

    let path = base.join(fixture_path);
    let parser_fixture = read_json(&path)?;
    let case = parser_fixture["cases"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|case| case["id"].as_str() == Some(case_id))
        .ok_or_else(|| format!("ruleFrom: {} has no case {case_id:?}", path.display()))?;
    let expected = case["expect"]["abilities"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|expected| expected["index"].as_u64() == Some(ability))
        .ok_or_else(|| {
            format!(
                "ruleFrom: case {case_id:?} of {} has no expectation for ability {ability}",
                path.display()
            )
        })?;
    if let Some(rule) = expected.get("rule") {
        return Ok(rule.clone());
    }
    if let Some(truth) = expected.get("ruleFrom") {
        let truth_path = truth["path"]
            .as_str()
            .ok_or_else(|| "ruleFrom: parser ruleFrom.path must be a string".to_string())?;
        let pointer = truth["pointer"]
            .as_str()
            .ok_or_else(|| "ruleFrom: parser ruleFrom.pointer must be a string".to_string())?;
        let truth_path = path.parent().unwrap_or(Path::new("")).join(truth_path);
        return read_json(&truth_path)?
            .pointer(pointer)
            .cloned()
            .ok_or_else(|| {
                format!(
                    "ruleFrom: {} has no JSON pointer {pointer:?}",
                    truth_path.display()
                )
            });
    }
    Err(format!(
        "ruleFrom: case {case_id:?} ability {ability} of {} pins no exact rule",
        path.display()
    ))
}

fn read_json(path: &Path) -> Result<Value, String> {
    let source = fs::read_to_string(path)
        .map_err(|error| format!("ruleFrom: cannot read {}: {error}", path.display()))?;
    serde_json::from_str(&source)
        .map_err(|error| format!("ruleFrom: {} is not JSON: {error}", path.display()))
}

#[cfg(test)]
#[path = "rule_reference_tests.rs"]
mod tests;
