//! More publication sites of created triggered abilities (CR 603.7): the
//! event families a printed trigger already observes, offered to the
//! triggers a resolving spell or ability created.
//!
//! - A permanent tapped for mana (`whenever a player taps an Island for
//!   mana`, CR 605.1b): matched by the printed matcher
//!   (`tapped_for_mana_observed`) and bound as the printed site binds it,
//!   the tapping player as the triggering player.
//! - A permanent leaving the battlefield (`when SOURCE leaves the
//!   battlefield this turn`, CR 603.10a): the departure family matcher
//!   (`rule_matches_zone_change`, group `Departure`), on the record the
//!   printed departure site builds.
//! - An observed permanent becoming tapped (CR 701.26a) is published by the
//!   observed-state site itself (`observed_state_events.rs`), which reads
//!   the same matcher for printed and created observers.
//!
//! - A followed permanent whose control its trigger's controller loses
//!   (`when you lose control of the creature`, CR 108.4): every control
//!   change goes through `change_permanent_controller`, which publishes it
//!   here with the permanent and its previous controller.
//!
//! A created trigger's source is the source of the ability that created it,
//! with that ability's controller (CR 603.7d-e); its occurrence is published
//! as a delayed trigger, exactly as the other created sites publish theirs.
use super::trigger_multiplicity::{CapturedOccurrence, TriggerOrigin};
use super::zone_change_events::ZoneChangeGroup;
use super::*;

/// `controlledPermanentManaAbilityActivated`: the printed tapped-for-mana
/// pattern, whose attributes the created rule's own support check reads.
fn tapped_for_mana_variant_published(event: &Value) -> bool {
    value_kind(event) == Some("controlledPermanentManaAbilityActivated")
}

/// An observed permanent becoming tapped or untapped (`whenever a creature
/// becomes tapped`), in the typed observed-permanent form.
fn observed_state_variant_published(event: &Value) -> bool {
    matches!(
        value_kind(event),
        Some("permanentTapped" | "permanentUntapped")
    ) && observed_state_events::observed_state_event_supported(event) == Some(true)
}

/// A look-back departure from the battlefield (CR 603.10a).
fn departure_variant_published(event: &Value) -> bool {
    zone_change_events::zone_change_pattern(event)
        .and_then(Result::ok)
        .is_some_and(|pattern| pattern.group == ZoneChangeGroup::Departure)
}

/// `controlLost`: the trigger's controller stops controlling the observed
/// permanent, written `{kind: controlLost, object: self}` with the followed
/// object in the source role (CR 108.4, 603.7c).
const CONTROL_LOST: &str = "controlLost";

/// The control-loss pattern; `None` for any other event. Only a created
/// trigger observes it: no printed trigger is published this event.
pub(super) fn control_lost_event_supported(event: &Value) -> Option<bool> {
    (value_kind(event) == Some(CONTROL_LOST)).then(|| {
        value_kind(&event["object"]) == Some("self")
            && event.as_object().is_some_and(|object| {
                object
                    .keys()
                    .all(|key| matches!(key.as_str(), "kind" | "object"))
            })
    })
}

fn control_lost_variant_published(event: &Value) -> bool {
    control_lost_event_supported(event) == Some(true)
}

/// Whether one alternative of a created trigger's event reaches a
/// publication site of this module.
pub(super) fn created_site_variant_published(event: &Value) -> bool {
    tapped_for_mana_variant_published(event)
        || observed_state_variant_published(event)
        || departure_variant_published(event)
        || control_lost_variant_published(event)
}

impl GameEngine {
    fn publish_created_site_occurrences(
        &mut self,
        triggers: Vec<(CardInstance, Value)>,
        decisions: &BTreeMap<String, Value>,
    ) {
        for (source, rule) in triggers {
            self.publish_triggered_ability(
                &source,
                rule,
                decisions.clone(),
                None,
                CapturedOccurrence::Live,
                TriggerOrigin::Delayed,
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    /// CR 605.1b, 603.7: created triggers observing `mana_source` tapped
    /// for mana, with the printed site's decisions (the tapping player is
    /// the triggering player, so `that player adds` performs for them).
    pub(super) fn publish_created_mana_ability_triggers(
        &mut self,
        mana_source: &CardInstance,
        decisions: &BTreeMap<String, Value>,
        resolved: &[(String, Value)],
    ) {
        let triggers = self.take_created_triggers(|engine, source, rule| {
            if resolved
                .iter()
                .any(|(id, done)| *id == source.instance_id && done == rule)
            {
                return false;
            }
            triggered_event_variants(&rule["event"])
                .iter()
                .any(|event| {
                    tapped_for_mana_variant_published(event)
                        && engine.tapped_for_mana_observed(event, source, mana_source)
                })
        });
        self.publish_created_site_occurrences(triggers, decisions);
    }

    /// CR 108.4, 603.7c: created triggers whose controller lost control of
    /// their observed permanent `instance_id`, which `previous_controller`
    /// controlled before the change. The observer is the followed object
    /// seen with the trigger's controller (`created_trigger_observer`): the
    /// trigger's controller is the player who lost control of it.
    pub(super) fn publish_created_control_lost_triggers(
        &mut self,
        instance_id: &str,
        previous_controller: &str,
    ) {
        let Some((player_index, card_index)) = self.permanent_position(instance_id) else {
            return;
        };
        let new_controller = self.state.players[player_index].battlefield[card_index]
            .controller
            .clone();
        if new_controller == previous_controller {
            return;
        }
        let triggers = self.take_created_triggers(|_, observer, rule| {
            observer.instance_id == instance_id
                && observer.controller == previous_controller
                && triggered_event_variants(&rule["event"])
                    .iter()
                    .any(|event| control_lost_variant_published(event))
        });
        let decisions = BTreeMap::from([
            (
                "triggeringPermanentId".to_string(),
                Value::String(instance_id.to_string()),
            ),
            (
                "triggeringPlayerId".to_string(),
                Value::String(previous_controller.to_string()),
            ),
        ]);
        self.publish_created_site_occurrences(triggers, &decisions);
    }

    /// CR 603.10a, 603.7: created triggers observing a departure from the
    /// battlefield, matched on the printed site's departure record.
    pub(super) fn publish_created_departure_triggers(
        &mut self,
        record: &zone_change_events::ZoneChangeRecord<'_>,
        decisions: &BTreeMap<String, Value>,
    ) {
        let triggers = self.take_created_triggers(|engine, source, rule| {
            engine.rule_matches_zone_change(rule, ZoneChangeGroup::Departure, record, source)
        });
        self.publish_created_site_occurrences(triggers, decisions);
    }
}

/// Whether a delayed step trigger waiting for `waiting` wakes when `step`
/// begins (CR 603.7a). `mainPhase` waits for either main phase (CR 505.1):
/// `at the beginning of your next main phase`.
pub(super) fn delayed_step_wakes(waiting: &str, step: &str) -> bool {
    waiting == step
        || (waiting == "mainPhase" && matches!(step, "precombatMain" | "postcombatMain"))
}

/// The steps and phases a delayed step trigger can wait for: each begins
/// with a step-trigger publication (`enqueue_step_triggers`).
pub(super) fn delayed_step_supported(step: &str) -> bool {
    matches!(
        step,
        "upkeep"
            | "draw"
            | "beginCombat"
            | "precombatMain"
            | "postcombatMain"
            | "mainPhase"
            | "endStep"
            | "endOfCombat"
    )
}
