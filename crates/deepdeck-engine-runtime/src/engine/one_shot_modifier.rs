//! One-shot event modifiers: `{capture, match, apply, consume, expires}`.
//!
//! The effect captures players when it resolves, installs a pending modifier
//! that matches the first later event of its kind, and applies its typed
//! operations to that event's object. "The next spell you cast this turn
//! can't be countered" is `match: spellCast(player: captured)`,
//! `apply: modifyStackObject(eventSpell, cantBeCountered)` and
//! `consume: firstMatchingEvent`; no operation is named after the phrase.

use super::*;

/// Pending one-shot modifier kind stored in `rule_modifiers`.
const PENDING_KIND: &str = "oneShotEventModifier";

/// Stack-object modifiers an `apply` operation may set.
fn stack_object_modifier_supported(modifier: &Value) -> bool {
    match value_kind(modifier) {
        Some("cantBeCountered") => true,
        // CR 614.1c, 400.7: the permanent the matched spell becomes enters
        // with more counters, recorded on the spell while it is on the
        // stack (`spell_entry_counter_grants`).
        Some(ENTERS_WITH_COUNTERS) => {
            modifier["counter"]
                .as_str()
                .is_some_and(|counter| !counter.is_empty())
                && integer_value(&modifier["count"]).is_some_and(|count| count > 0)
        }
        _ => false,
    }
}

/// The stack-object modifier recording counters the matched spell's
/// permanent enters with.
const ENTERS_WITH_COUNTERS: &str = "entersWithCounters";

/// Records on the matched spell's stack decisions the entry-counter grants
/// (`{counter, count}`) consumed operations give it: the record the entry
/// replacement reads (`replacements/entering`, `SPELL_ENTRY_COUNTERS`), so
/// the counters reach exactly the permanent that spell becomes, and a
/// countered spell takes them away.
pub(super) fn record_spell_entry_counter_grants(
    operations: &[Value],
    decisions: &mut BTreeMap<String, Value>,
) {
    let grants = spell_entry_counter_grants(operations);
    if grants.is_empty() {
        return;
    }
    if let Some(recorded) = decisions
        .entry("spellEntryCounters".to_string())
        .or_insert_with(|| json!([]))
        .as_array_mut()
    {
        recorded.extend(grants);
    }
}

fn spell_entry_counter_grants(operations: &[Value]) -> Vec<Value> {
    operations
        .iter()
        .filter(|operation| {
            value_kind(operation) == Some("modifyStackObject")
                && value_kind(&operation["object"]) == Some("eventSpell")
                && value_kind(&operation["modifier"]) == Some(ENTERS_WITH_COUNTERS)
        })
        .filter_map(|operation| {
            let counter = operation["modifier"]["counter"].as_str()?;
            let count =
                integer_value(&operation["modifier"]["count"]).filter(|count| *count > 0)?;
            Some(json!({ "counter": counter, "count": count }))
        })
        .collect()
}

fn apply_operation_supported(operation: &Value) -> bool {
    (value_kind(operation) == Some("modifyStackObject")
        && value_kind(&operation["object"]) == Some("eventSpell")
        && stack_object_modifier_supported(&operation["modifier"]))
        // CR 601.3e: the matched spell may be cast as though it had flash;
        // the permission is read before the cast that consumes it.
        || value_kind(operation) == Some(CAST_AS_THOUGH_FLASH)
        // CR 601.2f: a generic reduction of the matched spell's total cost,
        // fixed when the modifier is installed and read while that cost is
        // determined, before the cast consumes it.
        || (value_kind(operation) == Some(REDUCE_CASTING_COST)
            && numeric_expression_supported(&operation["amount"]))
}

/// The pending operation that reduces the matched spell's generic cost.
const REDUCE_CASTING_COST: &str = "reduceCastingCost";

/// The pending operation that lets the matched spell be cast at instant
/// speed (CR 702.8a).
const CAST_AS_THOUGH_FLASH: &str = "castAsThoughItHadFlash";

fn match_player_supported(reference: &Value, captures: &serde_json::Map<String, Value>) -> bool {
    match value_kind(reference) {
        Some("capturedValue") => reference["name"]
            .as_str()
            .is_some_and(|name| captures.contains_key(name)),
        _ => player_reference_supported(reference),
    }
}

/// Typed shape check for `installOneShotModifier`.
pub(super) fn install_one_shot_modifier_supported(effect: &Value) -> bool {
    let empty = serde_json::Map::new();
    let captures = match effect.get("capture") {
        None => &empty,
        Some(capture) => match capture.as_object() {
            Some(captures) => captures,
            None => return false,
        },
    };
    captures.values().all(player_reference_supported)
        // `this turn`, or no period: the modifier waits for its spell.
        && matches!(
            value_kind(&effect["expires"]),
            Some("endOfCurrentTurn" | "whenConsumed")
        )
        && effect
            .get("consume")
            .is_none_or(|consume| value_kind(consume) == Some("firstMatchingEvent"))
        && value_kind(&effect["match"]) == Some("spellCast")
        && match_player_supported(&effect["match"]["player"], captures)
        && effect["match"]
            .get("where")
            .is_none_or(card_filter_supported)
        && match &effect["apply"] {
            Value::Array(operations) => {
                !operations.is_empty() && operations.iter().all(apply_operation_supported)
            }
            operation => apply_operation_supported(operation),
        }
}

impl GameEngine {
    /// Resolve captures, then install the pending modifier. A reduction
    /// amount that does not evaluate is an explicit engine error, never 0.
    pub(super) fn install_one_shot_modifier(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Result<(), EngineError> {
        let mut captured = BTreeMap::new();
        for (name, reference) in effect["capture"].as_object().into_iter().flatten() {
            let Some(player_id) = self.resolve_player(reference, stack_object, bindings) else {
                return Ok(());
            };
            captured.insert(name.clone(), player_id);
        }
        let match_player = &effect["match"]["player"];
        let player_id = match value_kind(match_player) {
            Some("capturedValue") => match_player["name"]
                .as_str()
                .and_then(|name| captured.get(name))
                .cloned(),
            _ => self.resolve_player(match_player, stack_object, bindings),
        };
        let Some(player_id) = player_id else {
            return Ok(());
        };
        let mut operations = match &effect["apply"] {
            Value::Array(operations) => operations.clone(),
            operation => vec![operation.clone()],
        };
        // The reduction amount is a snapshot of the resolving effect (CR
        // 608.2h): a later change of its count does not change the rule.
        for operation in &mut operations {
            if value_kind(operation) == Some(REDUCE_CASTING_COST) {
                let amount = self
                    .checked_runtime_numeric_expression(
                        &operation["amount"],
                        stack_object,
                        bindings,
                        &stack_object.decisions,
                        "reduceCastingCost.amount",
                    )?
                    .max(0);
                operation["amount"] = json!({ "kind": "integer", "value": amount });
            }
        }
        let modifier = json!({
            "kind": PENDING_KIND,
            "event": value_kind(&effect["match"]).unwrap_or_default(),
            "playerId": player_id,
            "where": effect["match"].get("where").cloned().unwrap_or(Value::Null),
            "apply": operations,
            "expiresAfterTurn": if value_kind(&effect["expires"]) == Some("whenConsumed") {
                Value::Null
            } else {
                json!(self.state.turn_number)
            },
            "sourceCardInstanceId": stack_object.card.instance_id,
        });
        self.state.rule_modifiers.push(modifier.clone());
        self.record_event(
            "oneShotModifierInstalled",
            Some(stack_object.controller.clone()),
            Some(stack_object.card.instance_id.clone()),
            modifier,
        );
        Ok(())
    }

    /// Consume every pending modifier matching this spell cast (CR 601.2i
    /// "becomes cast"): each one names "the next spell", which is this one,
    /// even if its operations change nothing. Returns their operations for
    /// the stack object being created.
    pub(super) fn consume_one_shot_spell_cast_modifier(
        &mut self,
        player_id: &str,
        spell: &CardDefinition,
    ) -> Vec<Value> {
        let turn = u64::from(self.state.turn_number);
        let mut operations = Vec::new();
        self.state.rule_modifiers.retain(|modifier| {
            let matched = pending_spell_cast_modifier_matches(modifier, player_id, spell, turn);
            if matched {
                operations.extend(modifier["apply"].as_array().cloned().unwrap_or_default());
            }
            !matched
        });
        operations
    }

    /// CR 601.2f: the generic reduction the pending next-spell modifiers of
    /// `player_id` give `spell` while its total cost is determined.
    pub(super) fn one_shot_casting_cost_reduction(
        &self,
        player_id: &str,
        spell: &CardDefinition,
    ) -> i32 {
        let turn = u64::from(self.state.turn_number);
        self.state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                pending_spell_cast_modifier_matches(modifier, player_id, spell, turn)
            })
            .flat_map(|modifier| modifier["apply"].as_array().into_iter().flatten())
            .filter(|operation| value_kind(operation) == Some(REDUCE_CASTING_COST))
            .filter_map(|operation| integer_value(&operation["amount"]))
            .fold(0_i32, |total, amount| total.saturating_add(amount.max(0)))
    }
}

/// Whether a pending modifier is matched by `player_id` casting `spell`.
fn pending_spell_cast_modifier_matches(
    modifier: &Value,
    player_id: &str,
    spell: &CardDefinition,
    turn: u64,
) -> bool {
    value_kind(modifier) == Some(PENDING_KIND)
        && modifier["event"].as_str() == Some("spellCast")
        && modifier["playerId"].as_str() == Some(player_id)
        && modifier["expiresAfterTurn"]
            .as_u64()
            .is_none_or(|expires| expires >= turn)
        && (modifier["where"].is_null() || matches_card_filter(spell, &modifier["where"]))
}

impl GameEngine {
    /// CR 601.3e: a pending one-shot modifier of `player_id` whose spell
    /// matches `spell` lets it be cast as though it had flash.
    pub(super) fn one_shot_flash_permission(
        &self,
        player_id: &str,
        spell: &CardDefinition,
    ) -> bool {
        let turn = u64::from(self.state.turn_number);
        self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some(PENDING_KIND)
                && modifier["event"].as_str() == Some("spellCast")
                && modifier["playerId"].as_str() == Some(player_id)
                && modifier["expiresAfterTurn"]
                    .as_u64()
                    .is_none_or(|expires| expires >= turn)
                && (modifier["where"].is_null() || matches_card_filter(spell, &modifier["where"]))
                && modifier["apply"].as_array().is_some_and(|operations| {
                    operations
                        .iter()
                        .any(|operation| value_kind(operation) == Some(CAST_AS_THOUGH_FLASH))
                })
        })
    }
}

/// Whether consumed operations set the named stack-object modifier.
pub(super) fn operations_set_stack_modifier(operations: &[Value], modifier_kind: &str) -> bool {
    operations.iter().any(|operation| {
        value_kind(operation) == Some("modifyStackObject")
            && value_kind(&operation["modifier"]) == Some(modifier_kind)
    })
}

#[cfg(test)]
#[path = "one_shot_modifier_tests.rs"]
mod tests;
