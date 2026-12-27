//! The one object a resolution cost paid with (CR 118.3, 603.12, 608.2h).
//!
//! ```json
//! {"kind": "optionalPayCostPerformEffects", "cost": {...},
//!  "bindPaidObject": "resolutionCostPaidObject", "effects": [...]}
//! ```
//!
//! `you may sacrifice another creature. When you do, ... that creature's
//! power`: the outcome reads the object the payment moved out of its zone (a
//! sacrificed or returned permanent, a discarded or exiled card). Before the
//! payment the payer's candidate objects are snapshotted with the
//! characteristics they have there; after it, the one object that left its
//! zone is bound under `bindPaidObject` and its last known information is
//! recorded under the bound-object LKI key, the record every reader of an
//! action's bound object already consults (`bound_object_numeric_read`). A
//! reflexive ability created by the outcome materializes the read from the
//! same record when it is created (CR 603.12). No object, or several, is no
//! single paid object: nothing is bound and the reader stays unresolved.
//!
//! A blight cost (CR 701.65a) moves nothing: the creature the payer put the
//! -1/-1 counters on stays the same permanent. When no object left its
//! zone, the one snapshotted permanent whose -1/-1 counters increased is the
//! paid object (`the blighted creature`).
use super::*;

/// The zone an object occupied before the payment, and its characteristics
/// there.
pub(in crate::engine) struct PaidObjectSnapshot {
    objects: BTreeMap<String, (PaidObjectZone, Value)>,
    /// The -1/-1 counters on each snapshotted permanent (a blight cost).
    minus_counters: BTreeMap<String, i32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PaidObjectZone {
    Battlefield,
    Hand,
    Graveyard,
}

impl GameEngine {
    /// The objects a resolution cost of `payer_id` may move: the permanents
    /// they control, as they are on the battlefield, and the cards of their
    /// hand and graveyard, with their printed characteristics.
    pub(in crate::engine) fn resolution_cost_paid_snapshot(
        &self,
        payer_id: &str,
    ) -> PaidObjectSnapshot {
        let mut objects = BTreeMap::new();
        let mut minus_counters = BTreeMap::new();
        for permanent in self
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|permanent| permanent.controller == payer_id)
        {
            minus_counters.insert(
                permanent.instance_id.clone(),
                permanent.counters.get("-1/-1").copied().unwrap_or(0),
            );
            objects.insert(
                permanent.instance_id.clone(),
                (
                    PaidObjectZone::Battlefield,
                    json!({
                        "power": self.current_power(permanent),
                        "toughness": self.current_toughness(permanent),
                        "manaValue": mana_value(&permanent.definition),
                        "controller": permanent.controller,
                        "owner": permanent.owner,
                    }),
                ),
            );
        }
        if let Some(player) = self
            .state
            .players
            .iter()
            .find(|player| player.id == payer_id)
        {
            for (zone, cards) in [
                (PaidObjectZone::Hand, &player.hand),
                (PaidObjectZone::Graveyard, &player.graveyard),
            ] {
                for card in cards {
                    objects.insert(
                        card.instance_id.clone(),
                        (
                            zone,
                            json!({
                                "power": parse_stat(&card.definition.power),
                                "toughness": parse_stat(&card.definition.toughness),
                                "manaValue": mana_value(&card.definition),
                                "controller": card.controller,
                                "owner": card.owner,
                            }),
                        ),
                    );
                }
            }
        }
        PaidObjectSnapshot {
            objects,
            minus_counters,
        }
    }

    fn still_in_zone(&self, instance_id: &str, zone: PaidObjectZone, payer_id: &str) -> bool {
        match zone {
            PaidObjectZone::Battlefield => self.permanent_position(instance_id).is_some(),
            PaidObjectZone::Hand | PaidObjectZone::Graveyard => self
                .state
                .players
                .iter()
                .find(|player| player.id == payer_id)
                .is_some_and(|player| {
                    let cards = if zone == PaidObjectZone::Hand {
                        &player.hand
                    } else {
                        &player.graveyard
                    };
                    cards.iter().any(|card| card.instance_id == instance_id)
                }),
        }
    }

    /// After a paid resolution cost: binds `binding` to the one object the
    /// payment moved out of its zone and records its last known
    /// information (CR 608.2h). Anything but exactly one moved object binds
    /// nothing.
    pub(in crate::engine) fn record_resolution_cost_paid_object(
        &self,
        binding: &str,
        snapshot: PaidObjectSnapshot,
        payer_id: &str,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
    ) {
        let PaidObjectSnapshot {
            objects,
            minus_counters,
        } = snapshot;
        let departed = objects
            .iter()
            .filter(|(instance_id, (zone, _))| !self.still_in_zone(instance_id, *zone, payer_id))
            .collect::<Vec<_>>();
        let paid = if departed.is_empty() {
            // CR 701.65a: the blighted creature, still on the battlefield.
            let blighted = minus_counters
                .iter()
                .filter(|(instance_id, before)| {
                    self.permanent_position(instance_id)
                        .map(|(player, index)| &self.state.players[player].battlefield[index])
                        .is_some_and(|permanent| {
                            permanent.counters.get("-1/-1").copied().unwrap_or(0) > **before
                        })
                })
                .map(|(instance_id, _)| instance_id)
                .collect::<Vec<_>>();
            match blighted.as_slice() {
                [instance_id] => objects.get_key_value(*instance_id),
                _ => None,
            }
        } else {
            match departed.as_slice() {
                [paid] => Some(*paid),
                _ => None,
            }
        };
        let Some((instance_id, (_, values))) = paid else {
            return;
        };
        let (instance_id, values) = (instance_id.clone(), values.clone());
        bindings.insert(
            binding.to_owned(),
            RuntimeBinding::Objects(vec![instance_id.clone()]),
        );
        let mut record = serde_json::Map::new();
        record.insert(instance_id, values);
        decisions.insert(
            effect_domains::bound_object_lki_key(binding),
            Value::Object(record),
        );
    }
}

#[cfg(test)]
#[path = "resolution_cost_paid_object_tests.rs"]
mod tests;
