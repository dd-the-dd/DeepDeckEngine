//! A player gets a rule object: an emblem (CR 114) or an Alchemy boon.
//!
//! ```text
//! Grant      := get(s) Object "with" QuoteList
//! Object     := "an" "emblem"                    -- CR 114.1
//!             | "a" ["N-time"] "boon"            -- removed after N triggers
//! QuoteList  := Quote (("," Quote)* [","] "and" Quote)?
//! Quote      := <the complete abilities of the object>   (shared pipeline)
//! ```
//!
//! The acting player is the clause's player subject (imperative, `you`,
//! `target opponent`, `that player`); this child reads only the predicate.
//! Each quote is compiled by the ordinary ability pipeline, exactly as a
//! quoted grant is (`keyword_grant/quoted_ability.rs`), and its rules are
//! then re-homed in the command zone, the emblem's zone of function (CR
//! 114.4): a static rule is active while the emblem is in the command zone,
//! a triggered rule observes from there and an activated rule is activated
//! from there. The child is all-or-nothing: a quote with an ability that is
//! not canonical, or one that names its own object (`this NOUN`, a tap
//! cost), fails here with the inner diagnostic instead of being dropped.
use serde_json::{Value, json};

use super::super::super::{MachineResult, OracleTokenCursor};
use super::super::{
    VerbAgreement, VerbForm, VerbLemma, lookup_verb, quoted_ability_starts,
    recognize_quoted_ability_list,
};

/// The type line the quoted abilities are compiled with before they are
/// re-homed: a permanent stand-in, so that the shared triggered and static
/// frames read them as abilities of an object; any reference to that object
/// itself is refused afterwards (an emblem has no characteristics, CR 114.3).
const EMBLEM_ABILITY_HOLDER_TYPE_LINE: &str = "Enchantment";

/// The written kind of the rule object a player gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum RuleObjectKind {
    /// CR 114: an emblem; it stays in the command zone for the rest of the
    /// game.
    Emblem,
    /// An Alchemy boon: an emblem-like object; an `N-time` boon leaves the
    /// command zone once its abilities have triggered N times. `None` is a
    /// boon without a written count.
    Boon { uses: Option<u32> },
}

/// `get(s) an emblem|a [N-time] boon with "..." [and "..."]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct RuleObjectGrantNode {
    pub object: RuleObjectKind,
    /// The compiled abilities, each re-homed in the command zone.
    pub abilities: Vec<Value>,
}

/// The use count of `N-time` (`one-time`, `two-time`, `twelve-time`).
fn written_use_count(raw: &str) -> Option<u32> {
    let lower = raw.to_ascii_lowercase();
    let number = lower.strip_suffix("-time")?;
    let value = crate::oracle::canonical::numeric::parse_number_word(number)?;
    u32::try_from(value).ok().filter(|count| *count > 0)
}

/// The rule object and the number of tokens it spans at `offset` (after the
/// verb): `an emblem`, `a boon`, `a N-time boon`.
fn rule_object_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<(RuleObjectKind, usize)> {
    let word = |at: usize, expected: &str| {
        cursor
            .peek_ahead(offset + at)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    if word(0, "an") && word(1, "emblem") {
        return Some((RuleObjectKind::Emblem, 2));
    }
    if !word(0, "a") {
        return None;
    }
    if word(1, "boon") {
        return Some((RuleObjectKind::Boon { uses: None }, 2));
    }
    let uses = cursor.peek_ahead(offset + 1).and_then(written_use_count)?;
    word(2, "boon").then_some((RuleObjectKind::Boon { uses: Some(uses) }, 3))
}

/// Whether `get(s) an emblem|a [N-time] boon with` starts at the cursor, in
/// either agreement. Lexical lookahead only; `None` claims nothing.
pub(in crate::oracle::canonical) fn rule_object_grant_follows(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor
        .peek()
        .and_then(|raw| lookup_verb(raw, &[VerbLemma::Get]))
        .is_some_and(|(_, forms)| {
            forms.contains(&VerbForm::Base) || forms.contains(&VerbForm::ThirdPersonSingular)
        })
        && rule_object_at(cursor, 1).is_some_and(|(_, length)| {
            cursor
                .peek_ahead(1 + length)
                .is_some_and(|raw| raw.eq_ignore_ascii_case("with"))
        })
}

/// Subject-free `get(s) OBJECT with QUOTES`; the caller resolves the acting
/// player and its verb agreement.
pub(in crate::oracle::canonical) fn recognize_rule_object_grant_fragment(
    cursor: &mut OracleTokenCursor<'_>,
    form: VerbAgreement,
) -> MachineResult<RuleObjectGrantNode> {
    cursor.enter("rule-object.verb");
    let verb = super::super::verb_entry(VerbLemma::Get).surface(form.form());
    cursor.consume(verb)?;
    cursor.enter("rule-object.object");
    let (object, length) =
        rule_object_at(cursor, 0).ok_or_else(|| cursor.fail("`an emblem` or `a [N-time] boon`"))?;
    cursor.advance_to(cursor.position() + length)?;
    cursor.enter("rule-object.with");
    cursor.consume("with")?;
    let abilities = recognize_rule_object_quotes(cursor)?;
    if let RuleObjectKind::Boon { uses: Some(_) } = object {
        // A counted boon is used up by its triggers: it needs one.
        cursor.enter("rule-object.boon.uses");
        cursor.require(
            abilities
                .iter()
                .any(|rule| rule["kind"] == "triggeredAbility"),
            "a triggered ability on an `N-time` boon, whose triggers use it up",
        )?;
    }
    Ok(RuleObjectGrantNode { object, abilities })
}

/// `Quote (("," Quote)* [","] "and" Quote)?`: the abilities in printed
/// order. A connector that is not followed by another quote is left to the
/// enclosing sentence (`... with "..." and you draw a card`).
fn recognize_rule_object_quotes(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<Vec<Value>> {
    let mut abilities = Vec::new();
    loop {
        cursor.enter("rule-object.quote");
        if !quoted_ability_starts(cursor) {
            return Err(cursor.fail("the quoted abilities of the emblem or boon"));
        }
        for rule in recognize_quoted_ability_list(cursor, EMBLEM_ABILITY_HOLDER_TYPE_LINE)? {
            cursor.enter("rule-object.zone-of-function");
            abilities.push(rehome_in_command_zone(rule).map_err(|expected| cursor.fail(expected))?);
        }
        let mut next = cursor.clone();
        if next.peek() == Some(",") {
            next.advance_to(next.position() + 1)?;
        }
        let joined = next
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("and"));
        if joined {
            next.advance_to(next.position() + 1)?;
        }
        if next.position() > cursor.position() && quoted_ability_starts(&next) {
            *cursor = next;
            if joined {
                cursor.enter("rule-object.quote");
                for rule in recognize_quoted_ability_list(cursor, EMBLEM_ABILITY_HOLDER_TYPE_LINE)?
                {
                    cursor.enter("rule-object.zone-of-function");
                    abilities.push(
                        rehome_in_command_zone(rule).map_err(|expected| cursor.fail(expected))?,
                    );
                }
                return Ok(abilities);
            }
            continue;
        }
        return Ok(abilities);
    }
}

fn is_self(value: &Value) -> bool {
    value.get("kind").and_then(Value::as_str) == Some("self")
        && value.as_object().is_some_and(|object| object.len() == 1)
}

/// Whether `value` names the ability's own object anywhere other than as
/// the object of a player relation (`controllerOf(self)` is `you`). The one
/// test of a command-zone object's self reference: an emblem's ability
/// (CR 114.3) and a static ability of a plane, scheme or vanguard face
/// (`card_composition.rs`, CR 113.6) both have no object of their own.
pub(in crate::oracle::canonical) fn names_own_object(value: &Value) -> bool {
    names_own_object_within(value, 0)
}

fn names_own_object_within(value: &Value, depth: usize) -> bool {
    if depth > 64 {
        return true;
    }
    match value {
        Value::Object(object) => {
            if is_self(value) {
                return true;
            }
            // A granted or quoted ability (`creatures you control have "{T}:
            // Add {G}."`) names its own holder, not this object.
            if depth > 0 && is_nested_rule(object) {
                return false;
            }
            let relation = matches!(
                object.get("kind").and_then(Value::as_str),
                Some("controllerOf" | "ownerOf")
            );
            object.iter().any(|(key, child)| {
                !(relation && key == "object" && is_self(child))
                    && names_own_object_within(child, depth + 1)
            })
        }
        Value::Array(values) => values
            .iter()
            .any(|child| names_own_object_within(child, depth + 1)),
        _ => false,
    }
}

/// A complete ability rule nested in another rule: its own `source` names
/// the object that holds it.
fn is_nested_rule(object: &serde_json::Map<String, Value>) -> bool {
    object.contains_key("source")
        && object
            .get("kind")
            .and_then(Value::as_str)
            .is_some_and(|kind| {
                kind.ends_with("Ability")
                    || matches!(kind, "keywordAbilityGroup" | "keywordExpansion")
            })
}

/// Moves a compiled ability of the stand-in permanent to the command zone
/// (CR 114.4): the only zone of function an emblem's ability has. A rule
/// that already declares another zone of function, or that names its own
/// object, has no emblem meaning.
fn rehome_in_command_zone(mut rule: Value) -> Result<Value, &'static str> {
    let battlefield = json!({
        "kind": "inZone",
        "object": { "kind": "self" },
        "zone": { "kind": "battlefield" },
    });
    match rule["kind"].as_str() {
        Some("staticAbility") if rule["activeWhile"] == battlefield => {
            rule["activeWhile"]["zone"] = json!({ "kind": "command" });
        }
        Some("triggeredAbility") if rule.get("triggerZone").is_none() => {
            rule["triggerZone"] = json!("command");
        }
        Some("activatedAbility") if rule.get("activationZone").is_none() => {
            rule["activationZone"] = json!("command");
        }
        _ => {
            return Err(
                "a static, triggered or activated ability whose zone of function is the command zone (CR 114.4)",
            );
        }
    }
    let mut body = rule.clone();
    if let Some(object) = body.as_object_mut() {
        object.remove("source");
        if let Some(active) = object.get_mut("activeWhile").and_then(Value::as_object_mut) {
            active.remove("object");
        }
    }
    if names_own_object(&body) {
        return Err(
            "an emblem ability that does not name its own object (an emblem has no characteristics, CR 114.3)",
        );
    }
    Ok(rule)
}

#[cfg(test)]
#[path = "rule_object_tests.rs"]
mod tests;
