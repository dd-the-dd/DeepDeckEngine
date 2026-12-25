//! State events of an observed permanent (docs/oracle-event-model.md).
//!
//! A permanent's own `becomes tapped` / `becomes untapped` abilities keep
//! their established publication. This module publishes the same transitions
//! to every battlefield observer whose pattern names another permanent by
//! the shared object query:
//!
//! ```json
//! {"kind": "permanentTapped" | "permanentUntapped",
//!  "object": {"kind": "permanents", "controller": PLAYER, "where": FILTER,
//!             "excludeSource": true}}
//! ```
//!
//! and the completion signal of a keyword action performed by such a
//! permanent (`explores`, `connives`, CR 701.44, 701.50):
//!
//! ```json
//! {"kind": "abilityPerformed", "abilityId": ID, "player": PLAYER,
//!  "object": {"kind": "permanents", ...}}
//! ```
//!
//! A tapped transition happens only when an untapped permanent becomes
//! tapped (CR 701.26a): a permanent that enters the battlefield tapped never
//! became tapped, so the entry paths publish nothing here. Each observer
//! binds the observed permanent as the triggering permanent.
//!
//! The source's own attachment and crew states are published here too:
//!
//! ```json
//! {"kind": "permanentAttached" | "permanentUnattached",
//!  "object": {"kind": "self"}, "host": {"where": FILTER}}
//! {"kind": "permanentCrewed", "object": {"kind": "self"}}
//! ```
//!
//! An attachment becomes attached to a permanent when an effect attaches it
//! or an Aura spell resolves attached to it (CR 701.3a, 303.4f), and becomes
//! unattached from it when an effect attaches it elsewhere or unattaches it,
//! when that permanent leaves the battlefield, or when the attachment itself
//! leaves while attached (CR 701.3c-d, 301.5c). The permanent is bound as the
//! triggering permanent (`that permanent`). A Vehicle becomes crewed when
//! one of its crew abilities resolves (CR 702.122c).
use super::*;

const OBJECT_FIELDS: [&str; 4] = ["kind", "controller", "where", "excludeSource"];

fn only_fields(value: &Value, fields: &[&str]) -> bool {
    value
        .as_object()
        .is_some_and(|object| object.keys().all(|key| fields.contains(&key.as_str())))
}

/// The `permanents` object of an observed-permanent pattern.
fn observed_object_supported(object: &Value) -> bool {
    value_kind(object) == Some("permanents")
        && only_fields(object, &OBJECT_FIELDS)
        // The observed permanent is read on the battlefield
        // (`permanent_matches_effective_filter`): its counters and
        // designations are state atoms of that reader.
        && object.get("where").is_none_or(permanent_filter_supported)
        && object
            .get("controller")
            .is_none_or(player_action_events::event_player_reference_supported)
        && object.get("excludeSource").is_none_or(Value::is_boolean)
}

/// Support of an observed-permanent state pattern: `Some` for a tap
/// transition or a keyword-action signal that names an observed permanent,
/// `None` for every other event (including the source's own forms).
pub(super) fn observed_state_event_supported(event: &Value) -> Option<bool> {
    match value_kind(event) {
        Some("permanentTapped" | "permanentUntapped")
            if value_kind(&event["object"]) == Some("permanents") =>
        {
            Some(
                only_fields(event, &["kind", "object"])
                    && observed_object_supported(&event["object"]),
            )
        }
        Some("permanentAttached" | "permanentUnattached" | "permanentCrewed") => {
            source_state_change_event_supported(event)
        }
        Some("abilityPerformed") if event.get("object").is_some() => Some(
            only_fields(event, &["kind", "abilityId", "player", "object"])
                && event["abilityId"]
                    .as_str()
                    .is_some_and(|ability_id| !ability_id.trim().is_empty())
                && player_action_events::event_player_reference_supported(&event["player"])
                && observed_object_supported(&event["object"]),
        ),
        _ => None,
    }
}

/// Support of the source's own attachment or crew state event: `Some` for
/// those kinds, `None` for any other event.
pub(super) fn source_state_change_event_supported(event: &Value) -> Option<bool> {
    let self_object = || value_kind(&event["object"]) == Some("self");
    match value_kind(event)? {
        "permanentAttached" | "permanentUnattached" => Some(
            only_fields(event, &["kind", "object", "host"])
                && self_object()
                && event.get("host").is_none_or(|host| {
                    only_fields(host, &["where"])
                        && host.get("where").is_some_and(permanent_filter_supported)
                }),
        ),
        "permanentCrewed" => Some(only_fields(event, &["kind", "object"]) && self_object()),
        _ => None,
    }
}

/// Whether an observer pattern carries an observed permanent: the historical
/// publication of its kind (which ignores this field) must skip it.
pub(super) fn names_observed_permanent(event: &Value) -> bool {
    value_kind(&event["object"]) == Some("permanents")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ObservedState<'a> {
    Tapped,
    Untapped,
    Performed {
        ability_id: &'a str,
        player_id: &'a str,
    },
}

impl GameEngine {
    /// The `permanents` object of `event` observed by `source` holds for
    /// `observed`: its controller relation, its effective characteristics
    /// and the source exclusion.
    fn observed_permanent_matches(
        &self,
        object: &Value,
        source: &CardInstance,
        observed: &CardInstance,
    ) -> bool {
        value_kind(object) == Some("permanents")
            && !(object["excludeSource"].as_bool() == Some(true)
                && source.instance_id == observed.instance_id)
            && object.get("controller").is_none_or(|controller| {
                self.event_player_reference_matches(controller, source, &observed.controller)
            })
            && object
                .get("where")
                .is_none_or(|filter| self.permanent_matches_effective_filter(observed, filter))
    }

    fn observed_state_matches(
        &self,
        event: &Value,
        state: ObservedState<'_>,
        source: &CardInstance,
        observed: &CardInstance,
    ) -> bool {
        let kind_matches = match state {
            ObservedState::Tapped => value_kind(event) == Some("permanentTapped"),
            ObservedState::Untapped => value_kind(event) == Some("permanentUntapped"),
            ObservedState::Performed {
                ability_id,
                player_id,
            } => {
                value_kind(event) == Some("abilityPerformed")
                    && event["abilityId"].as_str() == Some(ability_id)
                    && self.event_player_reference_matches(&event["player"], source, player_id)
            }
        };
        kind_matches && self.observed_permanent_matches(&event["object"], source, observed)
    }

    /// Every battlefield observer of `state` for `observed`, in battlefield
    /// order, each bound to the observed permanent.
    fn publish_observed_state(&mut self, state: ObservedState<'_>, observed: &CardInstance) {
        let triggers = self.sharing_static_modifiers(|engine| {
            engine
                .state
                .players
                .iter()
                .filter(|player| !player.has_lost)
                .flat_map(|player| player.battlefield.iter())
                .flat_map(|source| {
                    engine
                        .effective_rules(source)
                        .iter()
                        .filter(|rule| {
                            triggered_rule_supported(rule)
                                && engine.rule_active_for_source(source, rule)
                                && triggered_event_variants(&rule["event"])
                                    .iter()
                                    .any(|event| {
                                        engine
                                            .observed_state_matches(event, state, source, observed)
                                    })
                        })
                        .map(|rule| (source.clone(), rule.clone()))
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        });
        let mut decisions = BTreeMap::from([
            (
                "triggeringPermanentId".to_string(),
                Value::String(observed.instance_id.clone()),
            ),
            (
                "triggeringPermanentController".to_string(),
                Value::String(observed.controller.clone()),
            ),
        ]);
        if let ObservedState::Performed { player_id, .. } = state {
            decisions.insert(
                "triggeringPlayerId".to_string(),
                Value::String(player_id.to_string()),
            );
        }
        for (source, rule) in triggers {
            self.put_triggered_ability_on_stack_with_decisions(&source, rule, decisions.clone());
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
        // Created triggers (CR 603.7) observing the same transition, read
        // by the same matcher and bound to the same observed permanent.
        let created = self.take_created_triggers(|engine, source, rule| {
            triggered_event_variants(&rule["event"])
                .iter()
                .any(|event| engine.observed_state_matches(event, state, source, observed))
        });
        for (source, rule) in created {
            self.publish_triggered_ability(
                &source,
                rule,
                decisions.clone(),
                None,
                trigger_multiplicity::CapturedOccurrence::Live,
                trigger_multiplicity::TriggerOrigin::Delayed,
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    fn battlefield_permanent(&self, instance_id: &str) -> Option<CardInstance> {
        self.permanent_position(instance_id)
            .map(|(player_index, card_index)| {
                self.state.players[player_index].battlefield[card_index].clone()
            })
    }

    /// The source's own rules observing `kind` (an attachment or crew
    /// state) whose `host` filter, when written, holds for `host`. A host
    /// that is no longer on the battlefield answers no filter.
    fn source_state_rules(
        &self,
        source: &CardInstance,
        kind: &str,
        host: Option<&CardInstance>,
    ) -> Vec<Value> {
        self.effective_rules(source)
            .iter()
            .filter(|rule| {
                triggered_rule_supported(rule)
                    && triggered_event_variants(&rule["event"])
                        .iter()
                        .any(|event| {
                            value_kind(event) == Some(kind)
                                && value_kind(&event["object"]) == Some("self")
                                && event["host"].get("where").is_none_or(|filter| {
                                    host.is_some_and(|host| {
                                        self.permanent_matches_effective_filter(host, filter)
                                    })
                                })
                        })
            })
            .cloned()
            .collect()
    }

    /// `attachment` became attached to (`attached`) or unattached from the
    /// permanent `host_id` (CR 701.3). The attachment's own rules trigger
    /// with that permanent bound; `attachment` may be the last known
    /// information of an attachment that left the battlefield.
    fn publish_source_attachment_state(
        &mut self,
        attachment: &CardInstance,
        attached: bool,
        host_id: &str,
    ) {
        let host = self.battlefield_permanent(host_id);
        let kind = if attached {
            "permanentAttached"
        } else {
            "permanentUnattached"
        };
        let rules = self.source_state_rules(attachment, kind, host.as_ref());
        let mut decisions = BTreeMap::from([(
            "triggeringPermanentId".to_string(),
            Value::String(host_id.to_string()),
        )]);
        if let Some(host) = &host {
            decisions.insert(
                "triggeringPermanentController".to_string(),
                Value::String(host.controller.clone()),
            );
        }
        // A departed attachment's look-back rules are those it had as it
        // left; a live one's are filtered by their activity conditions.
        let live = self
            .battlefield_permanent(&attachment.instance_id)
            .is_some();
        for rule in rules {
            if live && !self.rule_active_for_source(attachment, &rule) {
                continue;
            }
            self.put_triggered_ability_on_stack_with_decisions(attachment, rule, decisions.clone());
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    /// The battlefield attachment `attachment_id` moved from the permanent
    /// `from` to the permanent `to` (either may be absent). Attaching an
    /// object to the permanent it is already attached to does nothing (CR
    /// 701.3b): no state changes, so nothing is published.
    pub(super) fn publish_attachment_changed(
        &mut self,
        attachment_id: &str,
        from: Option<&str>,
        to: Option<&str>,
    ) {
        if from == to {
            return;
        }
        let Some(attachment) = self.battlefield_permanent(attachment_id) else {
            return;
        };
        if let Some(from) = from {
            self.publish_source_attachment_state(&attachment, false, from);
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
        if let Some(to) = to {
            self.publish_source_attachment_state(&attachment, true, to);
        }
    }

    /// An attachment left the battlefield while attached (`left` is its last
    /// known information): it became unattached from that permanent (CR
    /// 301.5c, 603.10a look-back).
    pub(super) fn publish_departed_attachment_unattached(&mut self, left: &CardInstance) {
        if let Some(host_id) = left.attached_to.clone() {
            self.publish_source_attachment_state(left, false, &host_id);
        }
    }

    /// A crew ability of the Vehicle `vehicle_id` resolved (CR 702.122c).
    pub(super) fn publish_source_crewed(&mut self, vehicle_id: &str) {
        let Some(vehicle) = self.battlefield_permanent(vehicle_id) else {
            return;
        };
        for rule in self.source_state_rules(&vehicle, "permanentCrewed", None) {
            if !self.rule_active_for_source(&vehicle, &rule) {
                continue;
            }
            self.put_triggered_ability_on_stack_with_decisions(&vehicle, rule, BTreeMap::new());
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    /// An untapped permanent became tapped (CR 701.26a).
    pub(super) fn publish_observed_permanent_tapped(&mut self, tapped: &CardInstance) {
        self.publish_observed_state(ObservedState::Tapped, tapped);
    }

    /// A tapped permanent became untapped (CR 701.26b).
    pub(super) fn publish_observed_permanent_untapped(&mut self, instance_id: &str) {
        let Some(untapped) = self.battlefield_permanent(instance_id) else {
            return;
        };
        self.publish_observed_state(ObservedState::Untapped, &untapped);
    }

    /// A keyword action of `object_id` completed and signalled `ability_id`
    /// for `player_id` (`ability_signals.rs`). The acting permanent is read
    /// on the battlefield; an action whose permanent already left it has no
    /// observed permanent to match.
    pub(super) fn publish_observed_ability_signal(
        &mut self,
        player_id: &str,
        ability_id: &str,
        object_id: Option<&str>,
    ) {
        let Some(observed) =
            object_id.and_then(|instance_id| self.battlefield_permanent(instance_id))
        else {
            return;
        };
        self.publish_observed_state(
            ObservedState::Performed {
                ability_id,
                player_id,
            },
            &observed,
        );
    }
}

#[cfg(test)]
#[path = "event_language_verbs_tests.rs"]
mod event_language_verbs_tests;
