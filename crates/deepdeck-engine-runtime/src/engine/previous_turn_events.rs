//! First-occurrence history of an event in the current turn: `whenever you
//! gain life for the first time each turn` triggers only for the first
//! occurrence of its event this turn, even when the observer was not on the
//! battlefield for an earlier one.
//!
//! The action log is the history. An event kind whose occurrences the log
//! records with their acting player (`lifeGained`, `lifeLost`) maps to that
//! log kind; the occurrence being published is the latest record of that
//! kind for the acting player. A life gain is published as soon as it is
//! recorded, so its occurrence is that one record. Simultaneous life losses
//! (one damage event, CR 120.3) are all recorded before any is published,
//! so their occurrence is the contiguous run of loss records ending at the
//! latest one. An earlier record this turn, outside the occurrence, means
//! the event already happened. A marker record keeps one occurrence from
//! triggering the same rule twice when one publication observes several
//! records.
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use super::*;

/// The marker a first-occurrence trigger leaves in the action log.
const FIRST_OCCURRENCE_MARKER: &str = "firstOccurrenceTriggered";

/// How the action log records one player event kind with its acting
/// player.
#[derive(Clone, Copy)]
struct LoggedPlayerEvent {
    /// The trigger event kind.
    kind: &'static str,
    /// The kind of the log records of its occurrences (one per object for
    /// a discard: `cardDiscarded`).
    log_kind: &'static str,
    /// One occurrence records a batch of simultaneous records before it is
    /// published.
    batched: bool,
    /// A detail field the record shares with the pattern (the named
    /// keyword action of `abilityPerformed`).
    key: Option<&'static str>,
    /// The publication decision listing the object ids of the occurrence
    /// being published (`discardedCardIds`): its records are exactly the
    /// log records of those objects, however other records interleave.
    occurrence_objects: Option<&'static str>,
}

/// The decision naming the cards one published discard action discarded.
pub(super) const DISCARDED_CARD_IDS: &str = "discardedCardIds";

/// The log position where a loss of life made of several simultaneous damage
/// records begins: every record from there on is the same occurrence.
pub(super) const LIFE_LOSS_FIRST_RECORD: &str = "lifeLossFirstRecord";

const LOGGED_PLAYER_EVENTS: [LoggedPlayerEvent; 4] = [
    LoggedPlayerEvent {
        kind: "lifeGained",
        log_kind: "lifeGained",
        batched: false,
        key: None,
        occurrence_objects: None,
    },
    LoggedPlayerEvent {
        kind: "lifeLost",
        log_kind: "lifeLost",
        batched: true,
        key: None,
        occurrence_objects: None,
    },
    LoggedPlayerEvent {
        kind: "abilityPerformed",
        log_kind: "abilityPerformed",
        batched: false,
        key: Some("abilityId"),
        occurrence_objects: None,
    },
    // `Whenever you discard one or more cards for the first time each
    // turn` (CR 701.9, 603.2c): one discard action is one occurrence.
    LoggedPlayerEvent {
        kind: "cardsDiscarded",
        log_kind: "cardDiscarded",
        batched: false,
        key: None,
        occurrence_objects: Some(DISCARDED_CARD_IDS),
    },
];

fn logged_player_event(kind: &str) -> Option<LoggedPlayerEvent> {
    LOGGED_PLAYER_EVENTS
        .iter()
        .find(|logged| logged.kind == kind)
        .copied()
}

/// `firstTimeEachTurn` is supported on a logged player event of the source
/// controller whose remaining attributes are themselves supported.
pub(super) fn first_occurrence_event_supported(event: &Value) -> bool {
    if event["firstTimeEachTurn"].as_bool() != Some(true) {
        return false;
    }
    let Some(kind) = value_kind(event) else {
        return false;
    };
    let controller = &event["player"];
    if logged_player_event(kind).is_none()
        || value_kind(controller) != Some("controllerOf")
        || value_kind(&controller["object"]) != Some("self")
    {
        return false;
    }
    // The log does not keep the characteristics an object filter reads.
    if event.get("where").is_some() || event.get("excludeSource").is_some() {
        return false;
    }
    let mut rest = event.clone();
    if let Some(object) = rest.as_object_mut() {
        object.remove("firstTimeEachTurn");
    }
    triggered_event_supported(&rest)
}

/// A stable identity of one rule of one source for the marker record.
fn rule_identity(rule: &Value) -> String {
    let mut hasher = DefaultHasher::new();
    rule.to_string().hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

impl GameEngine {
    /// Whether the first-occurrence modifier of `rule` suppresses this
    /// publication: an earlier occurrence of its event happened this turn,
    /// or this rule already triggered for the current one. When it does not
    /// suppress, the marker of this occurrence is recorded.
    pub(super) fn first_occurrence_suppresses(
        &mut self,
        rule: &Value,
        source: &CardInstance,
        decisions: &BTreeMap<String, Value>,
    ) -> bool {
        let event = &rule["event"];
        if event["firstTimeEachTurn"].as_bool() != Some(true) {
            return false;
        }
        if let Some(suppresses) = self.source_first_occurrence_suppresses(rule, source) {
            return suppresses;
        }
        let Some(logged_event) = value_kind(event).and_then(logged_player_event) else {
            return true;
        };
        let kind = logged_event.log_kind;
        // Damage that took life is a loss of life (CR 120.3a).
        let is_occurrence = |logged: &GameEvent| {
            logged.kind == kind
                || kind == "lifeLost" && event_history::life_lost_to_damage(logged).is_some()
        };
        let key = logged_event.key.map(|field| (field, event[field].clone()));
        // The supported relation names the source controller.
        let player_id = source.controller.clone();
        let turn = self.state.turn_number;
        let records = self
            .state
            .events
            .iter()
            .enumerate()
            .filter(|(_, logged)| {
                logged.turn_number == turn
                    && is_occurrence(logged)
                    && logged.player_id.as_deref() == Some(player_id.as_str())
                    && key
                        .as_ref()
                        .is_none_or(|(field, value)| logged.detail[*field] == *value)
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        // Without a record of the occurrence, it cannot be proved first.
        let Some(&latest) = records.last() else {
            return true;
        };
        if let Some(decision) = logged_event.occurrence_objects {
            // The occurrence is the records of its objects; any other
            // record this turn is an earlier occurrence.
            let Some(objects) = decisions.get(decision).and_then(Value::as_array) else {
                return true;
            };
            let in_occurrence = |index: &usize| {
                self.state.events[*index]
                    .card_instance_id
                    .as_deref()
                    .is_some_and(|id| objects.iter().any(|object| object.as_str() == Some(id)))
            };
            if objects.is_empty() || !records.iter().all(in_occurrence) {
                return true;
            }
        } else {
            let mut run_start = latest;
            while logged_event.batched && run_start > 0 {
                let previous = &self.state.events[run_start - 1];
                if previous.turn_number != turn || !is_occurrence(previous) {
                    break;
                }
                run_start -= 1;
            }
            if kind == "lifeLost"
                && let Some(first) = decisions
                    .get(LIFE_LOSS_FIRST_RECORD)
                    .and_then(Value::as_u64)
            {
                run_start = run_start.min(first as usize);
            }
            if records.iter().any(|index| *index < run_start) {
                return true;
            }
        }
        let identity = rule_identity(rule);
        let already_triggered = self.state.events.iter().any(|logged| {
            logged.turn_number == turn
                && logged.kind == FIRST_OCCURRENCE_MARKER
                && logged.card_instance_id.as_deref() == Some(source.instance_id.as_str())
                && logged.detail["rule"].as_str() == Some(identity.as_str())
        });
        if already_triggered {
            return true;
        }
        self.record_event(
            FIRST_OCCURRENCE_MARKER,
            Some(player_id),
            Some(source.instance_id.clone()),
            json!({ "rule": identity, "eventKind": kind }),
        );
        false
    }
}

#[cfg(test)]
#[path = "previous_turn_events_tests.rs"]
mod tests;
