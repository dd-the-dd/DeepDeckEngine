//! Simultaneous-event identity for `one or more` triggers (CR 603.2c).
//!
//! One instruction of a resolving effect, or one state-based-action pass
//! (CR 704.3), is one event, however many objects it moves. A trigger whose
//! event is aggregated (`"aggregation": "oneOrMore"`) triggers at most once per
//! source, rule and event; a per-object trigger is unaffected. A zone change
//! outside any scope is its own event, which never merges unrelated changes.
//! Instructions repeated for each player (`Each player sacrifices a creature`)
//! happen simultaneously (CR 101.4): the k-th child instruction of one player
//! iteration shares one event across all players.
use std::collections::BTreeSet;

use serde_json::Value;

use super::GameEngine;

#[derive(Clone, Debug, Default)]
pub(super) struct EventBatchState {
    current: Option<u64>,
    next: u64,
    depth: usize,
    shared: Option<SharedChildBatches>,
    fired: BTreeSet<(String, String, u64)>,
    /// Discards of an open event, published as one `one or more` discard
    /// per player when that event ends (CR 603.2c).
    pending_discards: Vec<(u64, String, String)>,
    /// Damage each recipient was dealt in an open event, by recipient key:
    /// the total an `is dealt N or more damage` trigger reads (CR 603.2c).
    recipient_damage: Vec<(u64, String, i64)>,
    /// The life each player lost to damage in an open event: one loss of the
    /// total, published when that event ends.
    pending_life_loss: Vec<PendingLifeLoss>,
    /// Life paid whose triggers wait to be put on the stack: the player, the
    /// amount and the log position of the payment (CR 603.3).
    pub(super) pending_life_payments: Vec<(String, i32, usize)>,
    /// The open combat damage step: one simultaneous damage event (CR
    /// 510.2), read only by dealt-damage records.
    combat_damage: Option<u64>,
    /// The additional effects of damage preventions (CR 615.5), performed
    /// when their simultaneous event is over (`prevention_rider.rs`).
    prevention_riders: Vec<super::prevention_rider::QueuedPreventionRider>,
    /// How many additional effects are being performed within one another.
    pub(super) prevention_rider_depth: usize,
}

/// The life one player lost to the damage of one simultaneous event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PendingLifeLoss {
    batch: u64,
    pub player_id: String,
    pub amount: i32,
    /// The log position of the event's first damage to the player.
    pub first_record: usize,
}

/// One event per child position of a player iteration, reused by every player.
#[derive(Clone, Debug)]
pub(super) struct SharedChildBatches {
    depth: usize,
    ids: Vec<u64>,
    position: usize,
}

/// The enclosing scope to restore when the opened one ends.
#[must_use]
pub(super) struct EventBatchScope {
    previous: Option<u64>,
    shared: bool,
}

pub(super) fn event_aggregation_supported(event: &Value) -> bool {
    event
        .get("aggregation")
        .is_none_or(|value| matches!(value.as_str(), Some("perObject" | "oneOrMore")))
}

pub(super) fn event_is_aggregated(event: &Value) -> bool {
    event["aggregation"].as_str() == Some("oneOrMore")
}

/// The controller relation of one member of a battlefield batch event
/// (`one or more creatures attack`, `two or more creatures your opponents
/// control attack`, CR 603.2c): the source controller's permanents by
/// default, any player's with `anyPlayer`, and an opponent's with
/// `opponentOfSourceController`. The relation is read against the
/// observer's controller (an observer outside the battlefield carries its
/// owner).
pub(super) fn batch_member_controller_matches(
    event: &Value,
    source_controller: &str,
    member_controller: &str,
) -> bool {
    if event["anyPlayer"].as_bool() == Some(true) {
        true
    } else if event["opponentOfSourceController"].as_bool() == Some(true) {
        member_controller != source_controller
    } else {
        member_controller == source_controller
    }
}

/// `excludeSource` of a battlefield batch event (`one or more other
/// creatures attack`): the observing source is not one of its members.
pub(super) fn excludes_source_member(
    event: &Value,
    source: &super::CardInstance,
    member_id: &str,
) -> bool {
    event["excludeSource"].as_bool() == Some(true) && member_id == source.instance_id
}

/// `ownership` of an attack-declaration batch (`your commander`, CR 903.3):
/// whether the attacker's owner is, or is not, the ability's controller.
fn attacker_ownership_matches(
    event: &Value,
    source: &super::CardInstance,
    attacker: &super::CardInstance,
) -> bool {
    match event["ownership"].as_str() {
        Some("owned") => attacker.owner == source.controller,
        Some("notOwned") => attacker.owner != source.controller,
        _ => event.get("ownership").is_none(),
    }
}

/// The owner relation a batch event may state (see
/// [`attacker_ownership_matches`]).
pub(super) fn attacker_ownership_supported(event: &Value) -> bool {
    event
        .get("ownership")
        .is_none_or(|ownership| matches!(ownership.as_str(), Some("owned" | "notOwned")))
}

impl GameEngine {
    /// Whether a declared attacker is one of the attackers the batch event
    /// names: its controller relation, then its filter and its owner.
    pub(super) fn attack_batch_member(
        &self,
        event: &Value,
        source: &super::CardInstance,
        attacker: &super::CardInstance,
    ) -> bool {
        if !batch_member_controller_matches(event, &source.controller, &attacker.controller) {
            return false;
        }
        // `SOURCE and/or ATTACKERS`: the source is a member whatever the
        // filter and the owner say (CR 508.1).
        if event["includesSource"].as_bool() == Some(true)
            && attacker.instance_id == source.instance_id
        {
            return true;
        }
        attacker_ownership_matches(event, source, attacker)
            && event
                .get("where")
                .is_none_or(|filter| self.permanent_matches_effective_filter(attacker, filter))
    }

    /// The attack-declaration batch matcher (`controlledCreaturesAttacked`,
    /// CR 508.1, 603.2c): one declaration is one event for all attackers.
    /// It counts the declared attackers in the pattern's controller relation
    /// that satisfy `where` (effective characteristics), then reads the
    /// threshold (`minimum`, `maximum`), the source's own attack, the total
    /// power and a member event condition. Every observer zone shares it.
    pub(super) fn attack_batch_observed(
        &self,
        event: &Value,
        source: &super::CardInstance,
        attacker_ids: &[String],
    ) -> bool {
        let controlled_attackers = attacker_ids
            .iter()
            // `one or more other creatures`: the observing source is never
            // a counted member (CR 109.1).
            .filter(|attacker_id| !excludes_source_member(event, source, attacker_id))
            .filter(|attacker_id| {
                self.permanent_position(attacker_id)
                    .is_some_and(|(player_index, card_index)| {
                        self.attack_batch_member(
                            event,
                            source,
                            &self.state.players[player_index].battlefield[card_index],
                        )
                    })
            })
            .collect::<Vec<_>>();
        let count = controlled_attackers.len();
        let total_power = controlled_attackers
            .iter()
            .filter_map(|attacker_id| {
                self.permanent_position(attacker_id)
                    .map(|(player_index, card_index)| {
                        self.current_power(
                            &self.state.players[player_index].battlefield[card_index],
                        )
                    })
            })
            .sum::<i32>();
        count >= super::integer_value(&event["minimum"]).unwrap_or(1).max(1) as usize
            && super::integer_value(&event["maximum"])
                .is_none_or(|maximum| count <= maximum.max(0) as usize)
            && (event["sourceMustAttack"].as_bool() != Some(true)
                || attacker_ids.contains(&source.instance_id))
            && super::integer_value(&event["totalPowerAtLeast"])
                .is_none_or(|minimum| total_power >= minimum)
            && event.get("companions").is_none_or(|companions| {
                self.attack_companions_observed(companions, source, attacker_ids)
            })
            && self.member_event_condition_holds(event, source)
    }

    /// `SOURCE and at least N other PREDICATE attack` (CR 702.149a): at
    /// least `minimum` attackers other than the source, controlled by the
    /// source's controller, satisfy `where`. A comparison with the source's
    /// own characteristic (`with power greater than this creature's power`)
    /// is bound to the source's current value when the attack is declared;
    /// an unreadable source value matches no companion.
    fn attack_companions_observed(
        &self,
        companions: &Value,
        source: &super::CardInstance,
        attacker_ids: &[String],
    ) -> bool {
        let mut domain = serde_json::json!({ "where": companions["where"].clone() });
        if super::source_bound_operands::bind_candidates(&mut domain, &mut |expression| {
            self.source_operand_value(expression, source)
        })
        .is_none()
        {
            return false;
        }
        let count = attacker_ids
            .iter()
            .filter(|attacker_id| **attacker_id != source.instance_id)
            .filter(|attacker_id| {
                self.permanent_position(attacker_id)
                    .is_some_and(|(player_index, card_index)| {
                        let permanent = &self.state.players[player_index].battlefield[card_index];
                        permanent.controller == source.controller
                            && (domain["where"].is_null()
                                || self.permanent_matches_effective_filter(
                                    permanent,
                                    &domain["where"],
                                ))
                    })
            })
            .count();
        count
            >= super::integer_value(&companions["minimum"])
                .unwrap_or(1)
                .max(1) as usize
    }
}

impl EventBatchState {
    /// The simultaneous event currently open, if any.
    pub(super) fn current_batch(&self) -> Option<u64> {
        self.current
    }

    /// The simultaneous event a dealt-damage record belongs to: the open
    /// instruction, otherwise the open combat damage step.
    pub(super) fn current_damage_batch(&self) -> Option<u64> {
        self.current.or(self.combat_damage)
    }

    pub(super) fn prevention_riders_mut(
        &mut self,
    ) -> &mut Vec<super::prevention_rider::QueuedPreventionRider> {
        &mut self.prevention_riders
    }

    /// Adds `amount` to the damage `recipient` was dealt in `batch` and
    /// returns the new total of that simultaneous event.
    pub(super) fn add_recipient_damage(&mut self, batch: u64, recipient: &str, amount: i64) -> i64 {
        if let Some(entry) = self
            .recipient_damage
            .iter_mut()
            .find(|(pending, key, _)| *pending == batch && key == recipient)
        {
            entry.2 += amount;
            return entry.2;
        }
        self.recipient_damage
            .push((batch, recipient.to_string(), amount));
        amount
    }

    /// The damage `recipient` was dealt so far in `batch`.
    pub(super) fn recipient_damage_total(&self, batch: u64, recipient: &str) -> Option<i64> {
        self.recipient_damage
            .iter()
            .find(|(pending, key, _)| *pending == batch && key == recipient)
            .map(|(_, _, total)| *total)
    }

    /// Defers one discarded card of `player_id` to the end of `batch`.
    pub(super) fn defer_discard(&mut self, batch: u64, player_id: &str, card_id: &str) {
        self.pending_discards
            .push((batch, player_id.to_string(), card_id.to_string()));
    }

    /// The deferred discards of `batch`, in discard order.
    pub(super) fn take_discards(&mut self, batch: u64) -> Vec<(String, String)> {
        let (taken, kept) = std::mem::take(&mut self.pending_discards)
            .into_iter()
            .partition::<Vec<_>, _>(|(pending, _, _)| *pending == batch);
        self.pending_discards = kept;
        taken
            .into_iter()
            .map(|(_, player_id, card_id)| (player_id, card_id))
            .collect()
    }

    /// Adds life `player_id` lost to one damage of `batch` to its total.
    pub(super) fn defer_life_loss(
        &mut self,
        batch: u64,
        player_id: &str,
        amount: i32,
        first_record: usize,
    ) {
        if let Some(pending) = self
            .pending_life_loss
            .iter_mut()
            .find(|pending| pending.batch == batch && pending.player_id == player_id)
        {
            pending.amount = pending.amount.saturating_add(amount);
            return;
        }
        self.pending_life_loss.push(PendingLifeLoss {
            batch,
            player_id: player_id.to_string(),
            amount,
            first_record,
        });
    }

    /// The deferred losses of `batch`, in first-damage order.
    pub(super) fn take_life_losses(&mut self, batch: u64) -> Vec<PendingLifeLoss> {
        let (taken, kept) = std::mem::take(&mut self.pending_life_loss)
            .into_iter()
            .partition(|pending| pending.batch == batch);
        self.pending_life_loss = kept;
        taken
    }

    fn allocate(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
}

impl GameEngine {
    /// Opens a new event for one instruction or one state-based-action pass,
    /// or joins the shared event of a player iteration's child position.
    pub(super) fn begin_event_batch(&mut self) -> EventBatchScope {
        let previous = self.event_batches.current;
        self.event_batches.depth += 1;
        let depth = self.event_batches.depth;
        let shared = self
            .event_batches
            .shared
            .as_mut()
            .filter(|plan| plan.depth == depth && plan.position < plan.ids.len())
            .map(|plan| {
                plan.position += 1;
                plan.ids[plan.position - 1]
            });
        let id = match shared {
            Some(id) => id,
            None => self.event_batches.allocate(),
        };
        self.event_batches.current = Some(id);
        EventBatchScope {
            previous,
            shared: shared.is_some(),
        }
    }

    pub(super) fn end_event_batch(&mut self, scope: EventBatchScope) {
        let ended = self.event_batches.current;
        self.event_batches.current = scope.previous;
        self.event_batches.depth -= 1;
        if let Some(ended) = ended {
            self.flush_discard_batch(ended);
        }
        // A shared event stays open for the next player; its claims are
        // released when the whole iteration ends.
        if !scope.shared
            && let Some(ended) = ended
        {
            self.event_batches
                .fired
                .retain(|(_, _, batch)| *batch != ended);
            self.event_batches
                .recipient_damage
                .retain(|(batch, _, _)| *batch != ended);
            self.flush_life_loss_batch(ended);
        }
    }

    /// Opens the combat damage step's one damage event (CR 510.2).
    pub(super) fn begin_combat_damage_event(&mut self) -> Option<u64> {
        let id = self.event_batches.allocate();
        self.event_batches.combat_damage.replace(id)
    }

    pub(super) fn end_combat_damage_event(&mut self, previous: Option<u64>) {
        if let Some(ended) = std::mem::replace(&mut self.event_batches.combat_damage, previous) {
            self.event_batches
                .recipient_damage
                .retain(|(batch, _, _)| *batch != ended);
            self.flush_life_loss_batch(ended);
        }
    }

    /// Plans one shared event per child instruction of a player iteration.
    /// Child instructions run one level below the iteration instruction.
    pub(super) fn begin_shared_child_batches(
        &mut self,
        children: usize,
    ) -> Option<SharedChildBatches> {
        let ids = (0..children)
            .map(|_| self.event_batches.allocate())
            .collect();
        self.event_batches.shared.replace(SharedChildBatches {
            depth: self.event_batches.depth + 1,
            ids,
            position: 0,
        })
    }

    /// Each player's children start again at the first shared event.
    pub(super) fn restart_shared_child_batches(&mut self) {
        if let Some(plan) = self.event_batches.shared.as_mut() {
            plan.position = 0;
        }
    }

    pub(super) fn end_shared_child_batches(&mut self, previous: Option<SharedChildBatches>) {
        if let Some(plan) = std::mem::replace(&mut self.event_batches.shared, previous) {
            self.event_batches
                .fired
                .retain(|(_, _, batch)| !plan.ids.contains(batch));
            self.event_batches
                .recipient_damage
                .retain(|(batch, _, _)| !plan.ids.contains(batch));
            for ended in plan.ids {
                self.flush_life_loss_batch(ended);
            }
        }
    }

    /// For a rule observing an aggregated event, true when it already
    /// triggered for this source in the current event (and records it otherwise).
    pub(super) fn aggregated_trigger_already_claimed(
        &mut self,
        source_id: &str,
        rule: &Value,
    ) -> bool {
        super::triggered_event_variants(&rule["event"])
            .into_iter()
            .any(event_is_aggregated)
            && !self.claim_aggregated_trigger(source_id, rule)
    }

    /// True when this aggregated trigger has not yet triggered for the
    /// current event; records it. Outside a scope every change is its own event.
    pub(super) fn claim_aggregated_trigger(&mut self, source_id: &str, rule: &Value) -> bool {
        let Some(batch) = self.event_batches.current else {
            return true;
        };
        self.event_batches
            .fired
            .insert((source_id.to_string(), rule.to_string(), batch))
    }
}

#[cfg(test)]
#[path = "event_batch_tests.rs"]
mod tests;
