//! Resolves the abilities printed below a granting ability (CR 702.165a).
//!
//! A grant of `the [non-KEYWORD] abilities of this creature printed below
//! this one` is read as one symbolic [`PRINTED_ABILITIES_BELOW_RULE`] item,
//! because those abilities are compiled after the granting one. Once every
//! ability of the card is compiled, each grant of that item becomes one
//! ordinary `grantAbility` per playable rule printed below the granting
//! ability on the same face, in printed order, with the same object and
//! duration. The rules are the card's own compiled rules: printed text, so
//! later changes to the source's abilities do not change them (CR 702.165c).
//!
//! The resolution is all-or-nothing: an ability below that is not
//! canonical, no ability to grant, a rule the grant cannot carry, or the
//! item anywhere but in a grant fails the granting ability explicitly.
use serde_json::Value;

use super::*;
use crate::oracle::model::{ParsedOracleAbility, ParserDiagnostic};

fn holds_item(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.get("kind").and_then(Value::as_str) == Some(PRINTED_ABILITIES_BELOW_RULE)
                || map.values().any(holds_item)
        }
        Value::Array(items) => items.iter().any(holds_item),
        _ => false,
    }
}

/// Replaces each `grantAbility` of the item, inside any array, by one grant
/// per rule of `granted`.
fn expand_grants(value: &mut Value, granted: &[Value]) -> Result<(), &'static str> {
    match value {
        Value::Array(items) => {
            let mut expanded = Vec::with_capacity(items.len());
            for mut item in std::mem::take(items) {
                let is_grant = item["kind"].as_str() == Some("grantAbility")
                    && item["ability"]["kind"].as_str() == Some(PRINTED_ABILITIES_BELOW_RULE);
                if !is_grant {
                    expand_grants(&mut item, granted)?;
                    expanded.push(item);
                    continue;
                }
                for rule in granted {
                    if !quoted_ability_grantable(rule, &item["object"], &item["duration"]) {
                        return Err("an ability printed below that this grant can give");
                    }
                    let mut grant = item.clone();
                    grant["ability"] = rule.clone();
                    expanded.push(grant);
                }
            }
            *items = expanded;
            Ok(())
        }
        Value::Object(map) => {
            for child in map.values_mut() {
                expand_grants(child, granted)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// The excluded keyword of the first item in `value`.
fn excluded_keyword(value: &Value) -> Option<Option<String>> {
    match value {
        Value::Object(map) => {
            if map.get("kind").and_then(Value::as_str) == Some(PRINTED_ABILITIES_BELOW_RULE) {
                return Some(
                    map.get("excludedKeyword")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                );
            }
            map.values().find_map(excluded_keyword)
        }
        Value::Array(items) => items.iter().find_map(excluded_keyword),
        _ => None,
    }
}

fn granted_rules(
    abilities: &[ParsedOracleAbility],
    index: usize,
    excluded: Option<&str>,
) -> Result<Vec<Value>, &'static str> {
    let face = abilities[index].source.face_id.as_deref();
    let mut granted = Vec::new();
    for ability in abilities[index + 1..]
        .iter()
        .filter(|ability| ability.source.face_id.as_deref() == face)
    {
        let rule = match (&ability.rule, ability.status.as_str()) {
            (Some(rule), "canonical") => rule,
            _ => return Err("every ability printed below compiled canonically"),
        };
        if excluded.is_some()
            && rule["kind"].as_str()
                == Some(abilities::keyword_template_expansion::KEYWORD_EXPANSION_KIND)
            && rule["keyword"].as_str() == excluded
        {
            continue;
        }
        granted.extend(keyword_expansion_rules(rule));
    }
    if granted.is_empty() {
        return Err("at least one ability printed below the granting ability");
    }
    Ok(granted)
}

fn fail(ability: &mut ParsedOracleAbility, expected: &str) {
    let length = ability.source.text.len();
    ability.status = "unsupported".to_string();
    ability.rule = None;
    ability.diagnostics.push(ParserDiagnostic {
        code: "oracle_card_composition_failure".to_string(),
        message: format!("The abilities printed below this one (CR 702.165a) need {expected}."),
        severity: "unsupported".to_string(),
        automaton: Some("card-printed-ability-grant".to_string()),
        state: Some("composition.printed-abilities-below".to_string()),
        token_index: None,
        span_start: Some(0),
        span_end: Some(length),
        expected: Some(expected.to_string()),
        found: None,
        trace: Vec::new(),
        owner: None,
    });
}

pub(super) fn resolve_printed_ability_grants(abilities: &mut [ParsedOracleAbility]) {
    for index in 0..abilities.len() {
        let Some(rule) = abilities[index].rule.as_ref() else {
            continue;
        };
        let Some(excluded) = excluded_keyword(rule) else {
            continue;
        };
        let resolved = granted_rules(abilities, index, excluded.as_deref()).and_then(|granted| {
            let mut rule = abilities[index].rule.clone().expect("checked rule");
            expand_grants(&mut rule, &granted)?;
            if holds_item(&rule) {
                return Err("the printed abilities named only as the abilities a grant gives");
            }
            Ok(rule)
        });
        match resolved {
            Ok(rule) => abilities[index].rule = Some(rule),
            Err(expected) => fail(&mut abilities[index], expected),
        }
    }
}
