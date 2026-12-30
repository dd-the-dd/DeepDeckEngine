//! Direct life-total primitives.
//!
//! Composite drains, optional payments, and multi-player aggregate operations
//! remain in the root dispatcher until they can be decomposed independently.

use crate::engine::PrintedRules;
use serde_json::{Value, json};
use std::collections::BTreeMap;

use super::{
    CardDefinition, EngineError, GameEngine, ManaRequirement, RuntimeBinding, StackObject,
    integer_value, numeric_expression_supported, player_reference_supported,
    triggered_event_variants, triggered_rule_supported, value_kind,
};

pub(super) fn node_requires_checkpoint(value: &Value) -> bool {
    matches!(value_kind(value), Some("loseLife" | "setLifeTotal"))
        || (value_kind(value) == Some("gainLife") && integer_value(&value["amount"]).is_none())
}

/// Player sets a static `prohibitPlayerAction` may name, relative to its
/// source: you, its controller, each player, the controller of the permanent
/// it is attached to, or the opponents of one of them.
pub(super) fn prohibited_player_set_supported(reference: &Value) -> bool {
    match value_kind(reference) {
        Some("abilityController" | "eachPlayer") => true,
        Some("controllerOf") => matches!(
            value_kind(&reference["object"]),
            Some("self" | "abilitySource")
        ),
        Some("controllerOfAttachedPermanent") => {
            value_kind(&reference["attachment"]) == Some("self")
        }
        Some("opponentsOf") => prohibited_player_set_supported(&reference["player"]),
        _ => false,
    }
}

/// Player actions a static prohibition can forbid: gaining life (CR 119.8),
/// playing lands (CR 305.1) and searching libraries (CR 701.23), each
/// checked where the action happens.
pub(super) fn prohibited_player_action_supported(action: &Value) -> bool {
    matches!(
        action.as_str(),
        Some("gainLife" | "playLand" | "searchLibraries" | "payLife")
    )
}

/// What a player pays life for (CR 119.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LifePaymentUse {
    CastSpell,
    ActivateAbility,
    ActivateManaAbility,
}

impl LifePaymentUse {
    const ALL: [Self; 3] = [
        Self::CastSpell,
        Self::ActivateAbility,
        Self::ActivateManaAbility,
    ];

    const fn name(self) -> &'static str {
        match self {
            Self::CastSpell => "castSpell",
            Self::ActivateAbility => "activateAbility",
            Self::ActivateManaAbility => "activateManaAbility",
        }
    }
}

/// `uses` of a `payLife` prohibition: what life can't be paid for. The other
/// actions have none.
pub(super) fn prohibited_life_payment_uses_supported(modifier: &Value) -> bool {
    if modifier["action"].as_str() != Some("payLife") {
        return modifier.get("uses").is_none();
    }
    modifier["uses"].as_array().is_some_and(|uses| {
        !uses.is_empty()
            && uses.iter().all(|named| {
                LifePaymentUse::ALL
                    .iter()
                    .any(|known| named.as_str() == Some(known.name()))
            })
    })
}

/// `sourceZones` of a `playLand` prohibition (CR 305.1, 400.1): only a land
/// played from one of these zones is prohibited. No other action reads it.
pub(super) fn prohibited_land_play_zones_supported(modifier: &Value, zones: &Value) -> bool {
    modifier["action"].as_str() == Some("playLand")
        && zones.as_array().is_some_and(|zones| {
            !zones.is_empty()
                && zones.iter().all(|zone| {
                    matches!(
                        zone.as_str(),
                        Some("graveyard" | "exile" | "library" | "hand")
                    )
                })
        })
}

/// Validates direct `gainLife` and `loseLife` IR nodes.
///
/// `None` means this module does not own the effect kind.
pub(super) fn direct_life_effect_supported(effect: &Value) -> Option<bool> {
    match value_kind(effect) {
        Some(kind @ ("gainLife" | "loseLife")) => Some(
            numeric_expression_supported(&effect["amount"])
                && player_reference_supported(&effect["player"])
                // A life loss may record the life actually lost (CR 608.2c).
                && effect
                    .get("bind")
                    .is_none_or(|bind| kind == "loseLife" && bind.is_string()),
        ),
        // CR 119.5: the player gains or loses the difference.
        Some("setLifeTotal") => Some(
            numeric_expression_supported(&effect["amount"])
                && player_reference_supported(&effect["player"])
                && effect.get("bind").is_none(),
        ),
        _ => None,
    }
}

#[derive(Clone, Copy)]
pub(super) enum LifeLossEventStyle {
    Direct,
    Legacy,
}

struct PreparedLifeLoss {
    player_index: usize,
    player_id: String,
    amount: i32,
    total_after: i32,
    prevented: bool,
}

impl GameEngine {
    /// Executes direct life-total changes and reports whether the effect kind
    /// belongs to this module.
    pub(super) fn execute_direct_life_effect(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<bool, EngineError> {
        if value_kind(effect) == Some("setLifeTotal") {
            return self
                .execute_set_life_total(effect, stack_object, bindings, decisions)
                .map(|()| true);
        }
        let Some(kind @ ("gainLife" | "loseLife")) = value_kind(effect) else {
            return Ok(false);
        };
        if self.numeric_amount_requires_initially_illegal_target(
            &effect["amount"],
            stack_object,
            bindings,
            decisions,
        )? {
            return Ok(true);
        }
        let amount = self
            .checked_runtime_numeric_expression(
                &effect["amount"],
                stack_object,
                bindings,
                decisions,
                "life.amount",
            )
            .map_err(|error| {
                EngineError::new(format!(
                    "unresolved life amount for stack {}: {error}",
                    stack_object.id
                ))
            })?
            .max(0);
        if amount == 0 {
            if let Some(binding) = effect["bind"].as_str() {
                bindings.insert(binding.to_string(), RuntimeBinding::Integer(0));
            }
            return Ok(true);
        }
        if kind == "loseLife" {
            // Random player selectors need a separate choice/RNG transaction.
            // Refuse before consuming RNG rather than approximating a set.
            if matches!(
                value_kind(&effect["player"]),
                Some("randomPlayer" | "randomOpponentOf")
            ) {
                return Err(EngineError::new(
                    "life-loss batch does not support random recipient selection",
                ));
            }
            let recipients =
                self.player_iteration_ids(&effect["player"], stack_object, bindings)?;
            let lost = self.execute_life_loss_batch(
                recipients,
                amount,
                &stack_object.card.instance_id,
                Some(&stack_object.controller),
                LifeLossEventStyle::Direct,
            )?;
            // The total life actually lost (prevented loss is not lost).
            if let Some(binding) = effect["bind"].as_str() {
                bindings.insert(binding.to_string(), RuntimeBinding::Integer(lost));
            }
        } else {
            for player_id in self.resolve_players(&effect["player"], stack_object, bindings) {
                self.gain_life(&player_id, amount)?;
            }
        }
        Ok(true)
    }

    /// `PLAYER's life total becomes N` (CR 119.5): each named player gains
    /// or loses the difference between N and their life total, through the
    /// ordinary life gain and life loss events, so replacement and
    /// prevention effects and life triggers see a gain or a loss. Every
    /// player's difference is read from their own life total when it is
    /// their turn to change; a player whose total already is N is unchanged.
    fn execute_set_life_total(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        if self.numeric_amount_requires_initially_illegal_target(
            &effect["amount"],
            stack_object,
            bindings,
            decisions,
        )? {
            return Ok(());
        }
        let total = self
            .checked_runtime_numeric_expression(
                &effect["amount"],
                stack_object,
                bindings,
                decisions,
                "life.total",
            )
            .map_err(|error| {
                EngineError::new(format!(
                    "unresolved life total for stack {}: {error}",
                    stack_object.id
                ))
            })?;
        for player_id in self.resolve_players(&effect["player"], stack_object, bindings) {
            let player_index = self.player_index(&player_id)?;
            let player = &self.state.players[player_index];
            if player.has_lost {
                continue;
            }
            let current = player.life;
            if total > current {
                let gained = total
                    .checked_sub(current)
                    .ok_or_else(|| EngineError::new("life-total gain overflow"))?;
                self.gain_life(&player_id, gained)?;
            } else if total < current {
                let lost = current
                    .checked_sub(total)
                    .ok_or_else(|| EngineError::new("life-total loss overflow"))?;
                self.execute_life_loss_batch(
                    vec![player_id],
                    lost,
                    &stack_object.card.instance_id,
                    Some(&stack_object.controller),
                    LifeLossEventStyle::Direct,
                )?;
            }
        }
        Ok(())
    }
}

impl GameEngine {
    /// Whether the player can lose `amount` life now (CR 119.7-8): the same
    /// preparation an actual loss runs, so every rule that forbids or
    /// prevents a loss answers here too. A loss of zero is always possible.
    pub(super) fn life_loss_is_possible(
        &self,
        player_id: &str,
        amount: i32,
    ) -> Result<bool, EngineError> {
        if amount == 0 {
            return Ok(true);
        }
        Ok(self
            .prepare_life_loss_batch(vec![player_id.to_string()], amount)?
            .first()
            .is_some_and(|plan| !plan.prevented))
    }

    fn prepare_life_loss_batch(
        &self,
        recipients: Vec<String>,
        amount: i32,
    ) -> Result<Vec<PreparedLifeLoss>, EngineError> {
        if amount < 0 {
            return Err(EngineError::new("life-loss amount cannot be negative"));
        }
        if amount == 0 {
            return Ok(Vec::new());
        }
        // lifeLost currently has a per-recipient event contract. Do not
        // silently turn an unproved one-or-more observer into several triggers.
        if self
            .state
            .players
            .iter()
            .flat_map(|p| p.battlefield.iter())
            .flat_map(|c| c.definition.printed_rules().iter())
            .any(|rule| {
                triggered_event_variants(&rule["event"])
                    .iter()
                    .any(|event| {
                        value_kind(event) == Some("lifeLost") && event.get("aggregation").is_some()
                    })
            })
        {
            return Err(EngineError::new(
                "life-loss observer aggregation requires a shared batch event contract",
            ));
        }
        let modifiers = self.battlefield_static_modifiers();
        let mut prepared = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for player_id in recipients {
            if !seen.insert(player_id.clone()) {
                continue;
            }
            let player_index = self.player_index(&player_id)?;
            let player = &self.state.players[player_index];
            if player.has_lost {
                continue;
            }
            let prevented = self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("lifeTotalCannotChange")
                    && modifier["playerId"].as_str() == Some(player_id.as_str())
            });
            if prevented {
                prepared.push(PreparedLifeLoss {
                    player_index,
                    player_id,
                    amount,
                    total_after: player.life,
                    prevented: true,
                });
                continue;
            }
            let mut modified_amount = amount;
            for (source, modifier) in &modifiers {
                if source.attached_to.as_deref() == Some(player_id.as_str())
                    && value_kind(modifier) == Some("multiplyAttachedPlayerLifeLoss")
                {
                    let factor = integer_value(&modifier["factor"])
                        .filter(|v| *v >= 1)
                        .ok_or_else(|| {
                            EngineError::new(
                                "life-loss batch requires a positive integer replacement factor",
                            )
                        })?;
                    modified_amount = modified_amount
                        .checked_mul(factor)
                        .ok_or_else(|| EngineError::new("life-loss replacement amount overflow"))?;
                }
            }
            let total_after = player
                .life
                .checked_sub(modified_amount)
                .ok_or_else(|| EngineError::new("life-loss total overflow"))?;
            prepared.push(PreparedLifeLoss {
                player_index,
                player_id,
                amount: modified_amount,
                total_after,
                prevented: false,
            });
        }
        Ok(prepared)
    }

    pub(super) fn execute_life_loss_batch(
        &mut self,
        recipients: Vec<String>,
        amount: i32,
        source: &str,
        ability_controller: Option<&str>,
        event_style: LifeLossEventStyle,
    ) -> Result<i32, EngineError> {
        let prepared = self.prepare_life_loss_batch(recipients, amount)?;
        let lost = prepared
            .iter()
            .filter(|loss| !loss.prevented)
            .map(|loss| loss.amount)
            .sum::<i32>();
        let source_controller = ability_controller.map(str::to_owned).or_else(|| {
            self.state
                .players
                .iter()
                .flat_map(|p| p.battlefield.iter().chain(p.command_zone.iter()))
                .find(|card| card.instance_id == source)
                .map(|card| card.controller.clone())
                .or_else(|| {
                    self.state
                        .stack
                        .iter()
                        .find(|object| object.card.instance_id == source)
                        .map(|object| object.controller.clone())
                })
        });
        // All totals are committed before any event or observer callback.
        for loss in &prepared {
            if !loss.prevented {
                self.state.players[loss.player_index].life = loss.total_after;
            }
        }
        // Publish every loss/prevention record before any triggered condition.
        for loss in &prepared {
            if loss.prevented {
                self.record_event(
                    "lifeChangePrevented",
                    Some(loss.player_id.clone()),
                    Some(source.to_string()),
                    json!({"amount":-loss.amount}),
                );
            } else {
                let (source_id, detail) = match event_style {
                    LifeLossEventStyle::Direct => {
                        (Some(source.to_string()), json!({"amount":loss.amount}))
                    }
                    LifeLossEventStyle::Legacy => {
                        (None, json!({"amount":loss.amount,"source":source}))
                    }
                };
                self.record_event("lifeLost", Some(loss.player_id.clone()), source_id, detail);
            }
        }
        for loss in &prepared {
            if !loss.prevented {
                self.publish_life_loss_consequences(
                    &loss.player_id,
                    loss.amount,
                    source_controller.as_deref(),
                );
            }
        }
        // State-based actions belong to the enclosing resolution boundary.
        self.check_quantity_failure()?;
        Ok(lost)
    }

    fn publish_life_loss_consequences(
        &mut self,
        player_id: &str,
        amount: i32,
        source_controller: Option<&str>,
    ) {
        if amount == 1 {
            if source_controller == Some(player_id) {
                let triggers = self
                    .state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|trigger_source| trigger_source.controller == player_id)
                    .flat_map(|trigger_source| {
                        self.effective_rules(&trigger_source)
                            .iter()
                            .filter(|rule| {
                                triggered_rule_supported(rule)
                                    && triggered_event_variants(&rule["event"])
                                        .iter()
                                        .any(|event| {
                                            value_kind(event)
                                                == Some("controlledEffectCausedExactLifeLossToController")
                                                && event["amount"].as_i64() == Some(1)
                                        })
                            })
                            .cloned()
                            .map(|rule| (trigger_source.clone(), rule))
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>();
                for (trigger_source, rule) in triggers {
                    self.put_triggered_ability_on_stack_with_decisions(
                        &trigger_source,
                        rule,
                        BTreeMap::from([("lifeLostAmount".to_string(), Value::from(amount))]),
                    );
                    if self.check_quantity_failure().is_err() {
                        return;
                    }
                }
            }
        }
        self.enqueue_life_loss_observers(player_id, amount, None, false);
    }

    /// The life a player can pay for a spell or an ability: their life total
    /// (CR 119.4), or none when an effect forbids the payment (CR 118.3,
    /// 101.2) or their life total can't change.
    pub(super) fn life_available_to_pay(&self, player_id: &str, payment: LifePaymentUse) -> i32 {
        let Ok(player_index) = self.player_index(player_id) else {
            return 0;
        };
        let life = self.state.players[player_index].life.max(0);
        let forbidden = self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("lifeTotalCannotChange")
                && modifier["playerId"].as_str() == Some(player_id)
        }) || self.shared_battlefield_static_modifiers().iter().any(
            |(source, modifier)| {
                value_kind(modifier) == Some("prohibitPlayerAction")
                    && modifier["action"].as_str() == Some("payLife")
                    && modifier["uses"].as_array().is_some_and(|uses| {
                        uses.iter()
                            .any(|named| named.as_str() == Some(payment.name()))
                    })
                    && self.event_player_reference_matches(&modifier["players"], source, player_id)
            },
        );
        if forbidden { 0 } else { life }
    }

    pub(super) fn can_pay_life_for(
        &self,
        player_id: &str,
        amount: i32,
        payment: LifePaymentUse,
    ) -> bool {
        amount == 0 || amount > 0 && self.life_available_to_pay(player_id, payment) >= amount
    }

    /// CR 107.4f: a Phyrexian mana symbol whose life can't be paid is paid
    /// with mana of its color.
    pub(super) fn requirement_without_forbidden_life(
        &self,
        player_index: usize,
        mut requirement: ManaRequirement,
        spending_card: Option<&CardDefinition>,
        ability_source: Option<&CardDefinition>,
    ) -> ManaRequirement {
        if requirement.phyrexian.values().all(|amount| *amount <= 0) {
            return requirement;
        }
        let payment = match (spending_card, ability_source) {
            (Some(_), _) => LifePaymentUse::CastSpell,
            (None, Some(_)) => LifePaymentUse::ActivateAbility,
            // A cost a resolving spell or ability asks for.
            (None, None) => return requirement,
        };
        let player_id = &self.state.players[player_index].id;
        if self.life_available_to_pay(player_id, payment) == 0 {
            for (symbol, amount) in std::mem::take(&mut requirement.phyrexian) {
                *requirement.colored.entry(symbol).or_default() += amount;
            }
        }
        requirement
    }

    /// Life paid is life lost (CR 119.4). The triggers wait until the spell or
    /// ability the life pays for is on the stack (CR 603.3).
    pub(super) fn pay_life(
        &mut self,
        player_index: usize,
        amount: i32,
        source_id: Option<&str>,
        reason: &str,
    ) {
        if amount <= 0 {
            return;
        }
        let player = &mut self.state.players[player_index];
        player.life -= amount;
        let player_id = player.id.clone();
        let record = self.state.events.len();
        self.record_event(
            "lifeLost",
            Some(player_id.clone()),
            source_id.map(ToOwned::to_owned),
            json!({ "amount": amount, "source": source_id, "cause": "cost", "reason": reason }),
        );
        self.event_batches
            .pending_life_payments
            .push((player_id, amount, record));
    }

    /// Puts the triggers of the life paid since the last call on the stack.
    pub(super) fn publish_life_payments(&mut self) {
        for (player_id, amount, record) in
            std::mem::take(&mut self.event_batches.pending_life_payments)
        {
            self.enqueue_life_loss_observers(&player_id, amount, Some(record), true);
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    /// Life a player lost to one damage (CR 120.3a). Damage dealt at the same
    /// time (one instruction, one combat damage step, CR 510.2) makes the
    /// player lose its total once: the ruling on Ob Nixilis, Captive Kingpin
    /// counts three 1/1 creatures' combat damage as a loss of 3 life.
    /// `first_record` is the log position of the damage.
    pub(super) fn observe_life_lost_to_damage(
        &mut self,
        player_id: &str,
        amount: i32,
        first_record: usize,
    ) {
        if amount <= 0 {
            return;
        }
        match self.event_batches.current_damage_batch() {
            Some(batch) => {
                self.event_batches
                    .defer_life_loss(batch, player_id, amount, first_record);
            }
            None => self.enqueue_life_loss_observers(player_id, amount, Some(first_record), false),
        }
    }

    /// Publishes the losses of an ended simultaneous damage event.
    pub(super) fn flush_life_loss_batch(&mut self, batch: u64) {
        for loss in self.event_batches.take_life_losses(batch) {
            self.enqueue_life_loss_observers(
                &loss.player_id,
                loss.amount,
                Some(loss.first_record),
                false,
            );
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    /// `Whenever ... loses life`, for life lost to an effect or to damage
    /// (CR 119.3, 120.3a). `first_record` is where the log of a loss made of
    /// several damage records begins. `paid` is a payment of life (CR
    /// 119.4).
    pub(super) fn enqueue_life_loss_observers(
        &mut self,
        player_id: &str,
        amount: i32,
        first_record: Option<usize>,
        paid: bool,
    ) {
        if amount > 0 {
            // CR 702.179d: the active player's inherent speed ability
            // (`speed.rs`).
            self.enqueue_speed_trigger(player_id);
            self.enqueue_life_lost_triggers(player_id, amount, first_record, paid);
        }
    }
}

impl GameEngine {
    /// A static `prohibitPlayerAction` from a permanent forbids `action` for
    /// every player in its source-relative player set; a resolved
    /// `playerActionRestriction` forbids it for its one player while it lasts
    /// (CR 611.2a).
    pub(super) fn player_action_prohibited(&self, player_id: &str, action: &str) -> bool {
        self.shared_battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some("prohibitPlayerAction")
                    && modifier["action"].as_str() == Some(action)
                    // A zone-scoped prohibition forbids only the action from
                    // those zones (`land_play_from_zone_prohibited`).
                    && modifier.get("sourceZones").is_none()
                    && self.event_player_reference_matches(&modifier["players"], source, player_id)
            })
            || self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("playerActionRestriction")
                    && modifier["playerId"].as_str() == Some(player_id)
                    && modifier["actions"].as_array().is_some_and(|actions| {
                        actions.iter().any(|named| named.as_str() == Some(action))
                    })
                    && modifier["expiresAfterTurn"]
                        .as_u64()
                        .is_none_or(|turn| turn >= u64::from(self.state.turn_number))
            })
    }
}

impl GameEngine {
    /// A static `prohibitPlayerAction` of `playLand` scoped by `sourceZones`
    /// (`can't play land cards from graveyards`, CR 305.1, 400.1) forbids
    /// `player_id` to play a land from `source_zone`.
    pub(super) fn land_play_from_zone_prohibited(
        &self,
        player_id: &str,
        source_zone: &str,
    ) -> bool {
        self.shared_battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some("prohibitPlayerAction")
                    && modifier["action"].as_str() == Some("playLand")
                    && modifier["sourceZones"].as_array().is_some_and(|zones| {
                        zones.iter().any(|zone| zone.as_str() == Some(source_zone))
                    })
                    && self.event_player_reference_matches(&modifier["players"], source, player_id)
            })
    }
}

#[cfg(test)]
#[path = "life_tests.rs"]
mod tests;

#[derive(Clone)]
pub(super) struct PreparedLifeGain {
    pub player_id: String,
    pub requested: i32,
    pub amount: i32,
    pub prevented: bool,
    pub life_before: i32,
    pub life_after: i32,
}
impl GameEngine {
    pub(super) fn prepare_life_gain(
        &self,
        player_id: &str,
        amount: i32,
    ) -> Result<Option<PreparedLifeGain>, EngineError> {
        let index = self.player_index(player_id)?;
        self.prepare_life_gain_at_life(player_id, amount, self.state.players[index].life)
    }
    pub(super) fn prepare_life_gain_at_life(
        &self,
        player_id: &str,
        amount: i32,
        before: i32,
    ) -> Result<Option<PreparedLifeGain>, EngineError> {
        self.player_index(player_id)?;
        let prevented = self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("lifeTotalCannotChange")
                && modifier["playerId"].as_str() == Some(player_id)
        }) || self.player_action_prohibited(player_id, "gainLife");
        let multiplier = if prevented {
            1
        } else {
            self.shared_battlefield_static_modifiers()
                .iter()
                .filter(|(source, modifier)| {
                    source.controller == player_id
                        && value_kind(modifier) == Some("multiplyLifeGain")
                })
                .try_fold(1_i32, |factor, (_, modifier)| {
                    let next =
                        super::integer_value(&modifier["factor"]).filter(|next| *next >= 1)?;
                    factor.checked_mul(next)
                })
                .ok_or_else(|| {
                    EngineError::new("life-gain multiplier product overflow or invalid factor")
                })?
        };
        let actual = if prevented {
            0
        } else {
            // CR 614.1a: static life-gain replacements. The fixed-order legacy
            // multiplier cannot be interleaved with them (CR 616.1).
            let (replaced, applied) = self.apply_life_gain_replacements(player_id, amount)?;
            if applied && multiplier != 1 {
                return Err(EngineError::new(
                    "life gain has competing replacements requiring the affected player's choice",
                ));
            }
            replaced
                .checked_mul(multiplier)
                .ok_or_else(|| EngineError::new("modified life gain overflow"))?
        };
        let after = before
            .checked_add(actual)
            .ok_or_else(|| EngineError::new("life gain exceeds its integer bound"))?;
        Ok(Some(PreparedLifeGain {
            player_id: player_id.into(),
            requested: amount,
            amount: actual,
            prevented,
            life_before: before,
            life_after: after,
        }))
    }
    pub(super) fn commit_prepared_life_gain(
        &mut self,
        plan: &PreparedLifeGain,
    ) -> Result<(), EngineError> {
        let index = self.player_index(&plan.player_id)?;
        if self.state.players[index].life != plan.life_before {
            return Err(EngineError::new("prepared life-gain context changed"));
        }
        self.state.players[index].life = plan.life_after;
        Ok(())
    }
    pub(super) fn publish_prepared_life_gain(&mut self, plan: &PreparedLifeGain) {
        self.record_prepared_life_gain(plan);
        self.notify_prepared_life_gain(plan);
    }
    pub(super) fn record_prepared_life_gain(&mut self, plan: &PreparedLifeGain) {
        if plan.prevented {
            self.record_event(
                "lifeChangePrevented",
                Some(plan.player_id.clone()),
                None,
                json!({"amount":plan.requested}),
            );
        } else {
            self.record_event(
                "lifeGained",
                Some(plan.player_id.clone()),
                None,
                json!({"amount":plan.amount}),
            );
        }
    }
    pub(super) fn notify_prepared_life_gain(&mut self, plan: &PreparedLifeGain) {
        if !plan.prevented {
            self.enqueue_life_gained_triggers(&plan.player_id, plan.amount);
        }
    }
}

/// The keyword kind of start your engines! (CR 702.179a).
const START_YOUR_ENGINES: &str = "startYourEngines";

impl GameEngine {
    /// CR 702.179a, 704.5: a player who controls a permanent with start your
    /// engines! and has no speed gets speed 1. Players have no speed until a
    /// rule or effect sets it (CR 702.179b); a player whose speed is already
    /// set keeps it. The permanent must have the ability now: an ability it
    /// lost (CR 613.1f) or a phased-out permanent (CR 702.26b) starts nothing.
    pub(super) fn start_engines_state_based_action(&mut self) {
        let starting = self
            .state
            .players
            .iter()
            .filter(|player| {
                !player.has_lost
                    && !player
                        .counters
                        .contains_key(super::state_condition_atoms::SPEED_COUNTER)
            })
            .filter(|player| {
                player
                    .battlefield
                    .iter()
                    .filter(|permanent| !permanent.flags.get("phasedOut").copied().unwrap_or(false))
                    .any(|permanent| {
                        self.effective_rules(permanent).iter().any(|rule| {
                            value_kind(rule) == Some("keywordAbility")
                                && value_kind(&rule["ability"]) == Some(START_YOUR_ENGINES)
                        })
                    })
            })
            .map(|player| player.id.clone())
            .collect::<Vec<_>>();
        for player_id in starting {
            let Ok(index) = self.player_index(&player_id) else {
                continue;
            };
            self.state.players[index]
                .counters
                .insert(super::state_condition_atoms::SPEED_COUNTER.to_string(), 1);
            self.record_event("speedSet", Some(player_id), None, json!({ "speed": 1 }));
        }
    }
}

#[cfg(test)]
#[path = "life_batch_tests.rs"]
mod batch_tests;
