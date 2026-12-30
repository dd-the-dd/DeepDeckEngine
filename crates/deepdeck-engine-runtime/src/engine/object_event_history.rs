//! Per-object zone history of a card outside the battlefield, read by the
//! shared object query (`cards in your graveyard that were put there from
//! the battlefield this turn`, CR 400.7, 603.10a).
//!
//! A card that changes zones is a new object, but the engine keeps the card
//! instance's identifier across the move and records every zone arrival as
//! an event of the current turn. The history atom is therefore a fact about
//! the card instance, not about its definition: the definition-only filter
//! matcher cannot answer it. Consumers that know the candidate's instance
//! bind the atom first (`bind_card_history_leaves`), replacing each history
//! leaf by the constant predicate it evaluates to, and then match the rest
//! of the filter as before.
//!
//! The arrival events read here are the ones the engine records when a card
//! enters a graveyard or exile: the departure of a permanent (CR 700.4),
//! milling, discarding and the batched graveyard arrival. The card was put
//! into its zone from the battlefield this turn when its latest arrival of
//! this turn is a battlefield departure.
//!
//! The same per-object history answers `for the first time each turn` on an
//! event that only the trigger source itself undergoes or performs (`this
//! creature is dealt damage`, `counters are put on this creature`, `this
//! creature becomes tapped`, `this creature deals combat damage to a
//! player`): every such occurrence happens
//! while the source object exists and is observed by its rule, so the first
//! occurrence of the turn is the first one this rule observes for that
//! object. A marker record per source object, ability and occurrence keeps
//! it: each instance of the ability triggers once for the first occurrence
//! (CR 113.2c), none for a later one; a card that changed zones is a new
//! object with a new history (CR 400.7).
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use serde_json::{Value, json};

use super::{CardInstance, GameEngine, GameEvent, value_kind};

/// The record a source-scoped first occurrence leaves in the action log.
const SOURCE_FIRST_OCCURRENCE: &str = "sourceFirstOccurrenceObserved";
/// The event that starts a new battlefield object (CR 400.7).
const SOURCE_ENTRY_EVENT: &str = "permanentEnteredBattlefield";
/// A priority pass: records on either side of it are different events.
const PRIORITY_PASSED_EVENT: &str = "priorityPassed";

/// Whether `event` observes an occurrence only its own source undergoes or
/// performs: damage dealt to the source, counters put on the source, combat
/// damage the source deals to a player.
fn source_scoped_occurrence(event: &Value) -> bool {
    match value_kind(event) {
        Some("permanentDealtDamage" | "countersPlaced" | "permanentTapped") => {
            value_kind(&event["object"]) == Some("self")
        }
        Some("combatDamageToPlayer") => {
            matches!(value_kind(&event["source"]), Some("self" | "abilitySource"))
        }
        _ => false,
    }
}

/// Support of `firstTimeEachTurn` on a source-scoped event: the rest of the
/// pattern must itself be supported. `None` for any other event, whose
/// first occurrence another history answers (or none does).
pub(super) fn source_first_occurrence_supported(event: &Value) -> Option<bool> {
    if event["firstTimeEachTurn"].as_bool() != Some(true) || !source_scoped_occurrence(event) {
        return None;
    }
    let mut rest = event.clone();
    rest.as_object_mut()?.remove("firstTimeEachTurn");
    Some(super::triggered_event_supported(&rest))
}

/// A stable identity of one rule of one source for the marker record.
fn source_rule_identity(rule: &Value) -> String {
    let mut hasher = DefaultHasher::new();
    rule.to_string().hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// The history atom of a card in a zone.
pub(super) const PUT_THERE_FROM_BATTLEFIELD: &str = "putThereFromBattlefieldThisTurn";
/// `that was put there this turn`: the card arrived in its zone this turn.
pub(super) const PUT_THERE_THIS_TURN: &str = "putThereThisTurn";
/// `that was milled this turn` (CR 701.13b): its latest arrival was a mill.
pub(super) const MILLED_THIS_TURN: &str = "milledThisTurn";
/// `that you discarded this turn` (CR 701.8a): its latest arrival was a
/// discard.
pub(super) const DISCARDED_THIS_TURN: &str = "discardedThisTurn";
/// `that you cycled this turn` (CR 702.29a): its latest arrival was the
/// discard paying its cycling cost.
pub(super) const CYCLED_THIS_TURN: &str = "cycledThisTurn";

/// Event kinds recording a permanent leaving the battlefield for the zone
/// the card is now in.
const BATTLEFIELD_DEPARTURES: &[&str] = &[
    "permanentToGraveyard",
    "permanentToExile",
    "permanentExiled",
    "permanentLeftBattlefield",
];

/// Event kinds recording a card arriving in a graveyard from elsewhere.
const OTHER_ARRIVALS: &[&str] = &["cardMilled", "cardDiscarded"];

/// The per-card record of a mill (CR 701.13).
const MILL_ARRIVAL: &str = "cardMilled";

/// Whether `kind` is a card zone-history atom of this module.
pub(super) fn is_card_history_kind(kind: &str) -> bool {
    matches!(
        kind,
        PUT_THERE_FROM_BATTLEFIELD
            | PUT_THERE_THIS_TURN
            | MILLED_THIS_TURN
            | DISCARDED_THIS_TURN
            | CYCLED_THIS_TURN
    )
}

/// How a card arrived in the zone it is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ZoneArrival {
    /// A departure of the permanent from the battlefield (CR 700.4).
    FromBattlefield,
    /// A mill: put into the graveyard from its owner's library (CR 701.13).
    Milled,
    /// Any other recorded arrival (a discard).
    Other,
}

/// Whether a history atom occurs anywhere in `filter`.
fn filter_has_card_history(filter: &Value) -> bool {
    match value_kind(filter) {
        Some(kind) if is_card_history_kind(kind) => true,
        Some("and" | "or") => filter["operands"]
            .as_array()
            .is_some_and(|operands| operands.iter().any(filter_has_card_history)),
        Some("not") => filter_has_card_history(&filter["operand"]),
        _ => false,
    }
}

/// The constant predicate a bound history leaf becomes: an empty
/// conjunction holds, an empty disjunction does not.
fn constant(value: bool) -> Value {
    json!({ "kind": if value { "and" } else { "or" }, "operands": [] })
}

/// How `event` records an arrival of `instance_id` in a zone, if it does:
/// `Some(true)` for a departure from the battlefield, `Some(false)` for any
/// other arrival. The batched graveyard arrival is recorded after the
/// per-card departure, mill or discard record of the same move, so it is
/// classified by its recorded origin zone; an arrival whose origin the
/// recorder did not know is never read as a battlefield departure.
/// The batched record names the library as the origin of the cards a mill
/// puts into a graveyard (the per-card `cardMilled` record precedes it).
fn zone_arrival(event: &GameEvent, instance_id: &str) -> Option<ZoneArrival> {
    if event.kind == "cardsEnteredGraveyard" {
        let names_card = event.detail["cardIds"]
            .as_array()
            .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(instance_id)));
        return names_card.then(|| match event.detail["from"].as_str() {
            Some("battlefield") => ZoneArrival::FromBattlefield,
            Some("library") => ZoneArrival::Milled,
            _ => ZoneArrival::Other,
        });
    }
    if event.card_instance_id.as_deref() != Some(instance_id) {
        return None;
    }
    if BATTLEFIELD_DEPARTURES.contains(&event.kind.as_str()) {
        Some(ZoneArrival::FromBattlefield)
    } else if event.kind == MILL_ARRIVAL {
        Some(ZoneArrival::Milled)
    } else if OTHER_ARRIVALS.contains(&event.kind.as_str()) {
        Some(ZoneArrival::Other)
    } else {
        None
    }
}

impl GameEngine {
    /// CR 400.7, 603.10a: the card's latest zone arrival of this turn was
    /// its departure from the battlefield. A card that arrived otherwise
    /// afterwards (discarded after returning to its owner's hand, milled
    /// after being put on top of its library) is not one.
    pub(super) fn card_put_there_from_battlefield_this_turn(&self, instance_id: &str) -> bool {
        self.latest_zone_arrival_this_turn(instance_id) == Some(ZoneArrival::FromBattlefield)
    }

    /// The card's latest recorded zone arrival of this turn, if any.
    fn latest_zone_arrival_this_turn(&self, instance_id: &str) -> Option<ZoneArrival> {
        self.state
            .events
            .iter()
            .rev()
            .take_while(|event| event.turn_number == self.state.turn_number)
            .find_map(|event| zone_arrival(event, instance_id))
    }

    /// `Some(cycling)` when the card's latest zone arrival of this turn was
    /// a discard (CR 701.8a), `cycling` when that discard paid a cycling
    /// cost (CR 702.29a); `None` otherwise. The batched graveyard arrival
    /// from a hand follows the per-card discard record of the same move, so
    /// the walk passes it and classifies the move by that record.
    fn latest_discard_this_turn(&self, instance_id: &str) -> Option<bool> {
        for event in self
            .state
            .events
            .iter()
            .rev()
            .take_while(|event| event.turn_number == self.state.turn_number)
        {
            if event.kind == "cardsEnteredGraveyard"
                && event.detail["from"].as_str() == Some("hand")
            {
                continue;
            }
            if event.kind == "cardDiscarded"
                && event.card_instance_id.as_deref() == Some(instance_id)
            {
                return Some(event.detail["cycling"].as_bool() == Some(true));
            }
            if zone_arrival(event, instance_id).is_some() {
                return None;
            }
        }
        None
    }

    /// The value of one card zone-history atom for this card instance:
    /// `putThereFromBattlefieldThisTurn`, `putThereThisTurn` (any recorded
    /// arrival this turn), `milledThisTurn` (CR 701.13b), `discardedThisTurn`
    /// or `cycledThisTurn` (CR 701.8a, 702.29a). `None` for any
    /// other kind.
    pub(super) fn card_history_matches(&self, instance_id: &str, kind: &str) -> Option<bool> {
        Some(match kind {
            PUT_THERE_FROM_BATTLEFIELD => {
                self.card_put_there_from_battlefield_this_turn(instance_id)
            }
            PUT_THERE_THIS_TURN => self.latest_zone_arrival_this_turn(instance_id).is_some(),
            MILLED_THIS_TURN => {
                self.latest_zone_arrival_this_turn(instance_id) == Some(ZoneArrival::Milled)
            }
            DISCARDED_THIS_TURN => self.latest_discard_this_turn(instance_id).is_some(),
            CYCLED_THIS_TURN => self.latest_discard_this_turn(instance_id) == Some(true),
            _ => return None,
        })
    }

    /// `firstTimeEachTurn` on a source-scoped event: `Some(true)` when the
    /// occurrence observed now is not the first of the turn for this source
    /// object (the publication is suppressed), `Some(false)` for the first
    /// one, whose marker is recorded. `None` when the rule's event is not
    /// source-scoped (another history decides).
    ///
    /// The marker names the occurrence (the latest log record of its event
    /// family for this source) and the ability instance that observed it.
    /// Every instance of the ability on the object triggers once for the
    /// first occurrence (CR 113.2c: two identical abilities each trigger),
    /// and none triggers for a later occurrence of the turn.
    pub(super) fn source_first_occurrence_suppresses(
        &mut self,
        rule: &Value,
        source: &CardInstance,
    ) -> Option<bool> {
        let event = &rule["event"];
        if event["firstTimeEachTurn"].as_bool() != Some(true) || !source_scoped_occurrence(event) {
            return None;
        }
        let identity = source_rule_identity(rule);
        // CR 400.7: an untracked card is one object; a tracked one is the
        // incarnation the source currently is.
        let incarnation = Self::tracked_zone_identity(source)
            .filter(|incarnation| !incarnation.is_empty())
            .map(str::to_owned);
        let turn = self.state.turn_number;
        let occurrence = self.source_occurrence_record(event, source);
        let markers = self
            .state
            .events
            .iter()
            .filter(|logged| {
                logged.turn_number == turn
                    && logged.kind == SOURCE_FIRST_OCCURRENCE
                    && logged.card_instance_id.as_deref() == Some(source.instance_id.as_str())
                    && logged.detail["rule"].as_str() == Some(identity.as_str())
                    && logged.detail["sourceIncarnation"].as_str() == incarnation.as_deref()
            })
            .map(|logged| {
                logged.detail["occurrence"]
                    .as_u64()
                    .map(|index| index as usize)
            })
            .collect::<Vec<_>>();
        // An earlier occurrence of the turn was the first one: one this
        // ability observed (its marker), or one the event log records for
        // this object before the ability existed (an ability gained mid-turn
        // never observed it).
        if markers.iter().any(|marked| *marked != occurrence)
            || self.earlier_source_occurrence_logged(event, source, occurrence)
        {
            return Some(true);
        }
        // The same occurrence observed by another instance of this ability:
        // each instance the object has triggers once for it.
        let instances = self
            .effective_rules(source)
            .iter()
            .filter(|candidate| *candidate == rule)
            .count()
            .max(1);
        if markers.len() >= instances {
            return Some(true);
        }
        self.record_event(
            SOURCE_FIRST_OCCURRENCE,
            Some(source.controller.clone()),
            Some(source.instance_id.clone()),
            json!({
                "rule": identity,
                "sourceIncarnation": incarnation,
                "occurrence": occurrence,
            }),
        );
        Some(false)
    }

    /// The log index of the latest record of the occurrence a source-scoped
    /// event observes: counters put on the source, damage dealt to it, or
    /// combat damage it dealt to a player. Simultaneous records of one
    /// occurrence (several sources' combat damage) share the latest index.
    fn source_occurrence_record(&self, event: &Value, source: &CardInstance) -> Option<usize> {
        let turn = self.state.turn_number;
        self.state
            .events
            .iter()
            .enumerate()
            .rev()
            .take_while(|(_, logged)| logged.turn_number == turn)
            .find(|(_, logged)| source_occurrence_matches(event, source, logged))
            .map(|(index, _)| index)
    }

    /// Whether the event log records an earlier occurrence of this event
    /// family for this object this turn, independently of any marker: the
    /// first occurrence is an attribute of the object's history, not of the
    /// ability observing it. Only the object's current battlefield
    /// incarnation counts (CR 400.7), and a record counts as earlier only
    /// when a priority pass separates it from the current occurrence, so the
    /// records of one simultaneous event (several damage assignments) stay
    /// one occurrence.
    fn earlier_source_occurrence_logged(
        &self,
        event: &Value,
        source: &CardInstance,
        occurrence: Option<usize>,
    ) -> bool {
        let Some(current) = occurrence else {
            return false;
        };
        let turn = self.state.turn_number;
        let instance = source.instance_id.as_str();
        let since = self.state.events[..current]
            .iter()
            .rposition(|logged| {
                logged.kind == SOURCE_ENTRY_EVENT
                    && logged.card_instance_id.as_deref() == Some(instance)
            })
            .map_or(0, |index| index + 1);
        let Some(boundary) = self.state.events[since..current]
            .iter()
            .rposition(|logged| logged.kind == PRIORITY_PASSED_EVENT)
            .map(|offset| since + offset)
        else {
            return false;
        };
        self.state.events[since..boundary].iter().any(|logged| {
            logged.turn_number == turn && source_occurrence_matches(event, source, logged)
        })
    }

    /// `countPermanents` with `excludeEventObject` (`Whenever a Mountain you
    /// control enters, if you control at least five other Mountains`, CR
    /// 603.4): `other` excludes the triggering event's object. The count
    /// drops it only while it is the incarnation the event saw (CR 400.7)
    /// and a member of the counted set; otherwise nothing is excluded.
    /// `None` for any other expression.
    pub(super) fn count_excluding_event_object(
        &self,
        expression: &Value,
        stack_object: &super::StackObject,
        bindings: &BTreeMap<String, super::RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Option<Option<i32>> {
        if value_kind(expression) != Some("countPermanents")
            || expression["excludeEventObject"].as_bool() != Some(true)
        {
            return None;
        }
        let mut counted = expression.clone();
        if let Some(fields) = counted.as_object_mut() {
            fields.remove("excludeEventObject");
        }
        let Some(count) =
            self.runtime_numeric_expression(&counted, stack_object, bindings, decisions)
        else {
            return Some(None);
        };
        let Some(super::TargetRef::Permanent { instance_id }) =
            self.event_object_target(stack_object)
        else {
            return Some(Some(count));
        };
        let Some((player_index, card_index)) = self.permanent_position(&instance_id) else {
            return Some(Some(count));
        };
        let player = &self.state.players[player_index];
        let current = &player.battlefield[card_index];
        let counter_id = expression
            .get("player")
            .and_then(|reference| self.resolve_player(reference, stack_object, bindings))
            .unwrap_or_else(|| stack_object.controller.clone());
        let player_in_scope = if expression["allPlayers"].as_bool() == Some(true) {
            !player.has_lost
        } else {
            player.id == counter_id
        };
        let ownership_matches = match expression["ownership"].as_str() {
            Some("owned") => current.owner == counter_id,
            Some("notOwned") => current.owner != counter_id,
            _ => true,
        };
        if player_in_scope
            && ownership_matches
            && self.permanent_state_matches(current, &expression["where"])
        {
            // A member of the counted set contributes exactly one.
            Some(count.checked_sub(1).filter(|value| *value >= 0))
        } else {
            Some(Some(count))
        }
    }

    /// `filter` with every card history leaf replaced by its value for
    /// `instance_id`. A filter without one is returned unchanged.
    pub(super) fn bind_card_history_leaves<'a>(
        &self,
        instance_id: &str,
        filter: &'a Value,
    ) -> Cow<'a, Value> {
        if !filter_has_card_history(filter) {
            return Cow::Borrowed(filter);
        }
        Cow::Owned(self.bind_card_history_value(instance_id, filter))
    }

    fn bind_card_history_value(&self, instance_id: &str, filter: &Value) -> Value {
        match value_kind(filter) {
            Some(kind) if is_card_history_kind(kind) => constant(
                self.card_history_matches(instance_id, kind)
                    .unwrap_or(false),
            ),
            Some("and" | "or") => {
                let mut bound = filter.clone();
                if let Some(operands) = filter["operands"].as_array() {
                    bound["operands"] = Value::Array(
                        operands
                            .iter()
                            .map(|operand| self.bind_card_history_value(instance_id, operand))
                            .collect(),
                    );
                }
                bound
            }
            Some("not") => {
                let mut bound = filter.clone();
                bound["operand"] = self.bind_card_history_value(instance_id, &filter["operand"]);
                bound
            }
            _ => filter.clone(),
        }
    }
}

#[cfg(test)]
#[path = "object_event_history_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "object_controller_relations_tests.rs"]
mod object_controller_relations_tests;

/// Whether `logged` records an occurrence of the source-scoped `event` for
/// `source`: counters put on it, damage dealt to it, or combat damage it
/// dealt to a player.
fn source_occurrence_matches(event: &Value, source: &CardInstance, logged: &GameEvent) -> bool {
    let instance = source.instance_id.as_str();
    match value_kind(event) {
        Some("countersPlaced") => {
            logged.kind == "countersPlaced" && logged.card_instance_id.as_deref() == Some(instance)
        }
        Some("permanentDealtDamage") => {
            logged.kind == "damageDealt" && logged.card_instance_id.as_deref() == Some(instance)
        }
        Some("permanentTapped") => {
            logged.kind == "permanentTapped" && logged.card_instance_id.as_deref() == Some(instance)
        }
        Some("combatDamageToPlayer") => {
            logged.kind == "damageDealt"
                && logged.card_instance_id.is_none()
                && logged.detail["combat"].as_bool() == Some(true)
                && logged.detail["source"].as_str() == Some(instance)
        }
        _ => false,
    }
}
