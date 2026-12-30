//! Player resource and exchange primitives (CR 106.4, 122.1, 701.12):
//! `loseUnspentMana`, `removeAllPlayerCounters`, `exchangeLifeTotals` and
//! `exchangeLifeTotalWithStat`. Each primitive acts on one resolved player;
//! a performer has already replaced the ability's controller.
//!
//! An exchange is all-or-nothing (CR 701.12a): when any part of it can't
//! happen (a player who can't gain or lose the needed life, a departed
//! object), nothing changes. Life totals change by gains and losses (CR
//! 701.12c, 701.12g), so replacement effects and triggers see them; a
//! power or toughness takes the other value through a layer-7b setting
//! effect recorded on the object (CR 613.4b), which lasts while the object
//! stays on the battlefield and is not a copiable value (CR 707.2).
use super::super::*;

/// The characteristic marker of one exchanged power or toughness (CR
/// 701.12g, 613.4b). It is recorded on the object, so leaving the
/// battlefield ends it with the other resolved markers (CR 400.7).
pub(in crate::engine) const EXCHANGED_STAT_MARKER: &str = "exchangedStatModification";

pub(super) fn supports_effect(effect: &Value) -> Option<bool> {
    Some(match value_kind(effect) {
        Some("exchangeLifeTotalWithStat") => {
            singular_player_reference_supported(&effect["player"])
                && super::characteristic_object_supported(&effect["object"])
                && matches!(effect["stat"].as_str(), Some("power" | "toughness"))
        }
        Some("exchangeLifeTotals") => {
            singular_player_reference_supported(&effect["player"])
                && singular_player_reference_supported(&effect["partner"])
        }
        Some("loseUnspentMana") => singular_player_reference_supported(&effect["player"]),
        Some("removeAllPlayerCounters") => {
            singular_player_reference_supported(&effect["player"])
                && effect["counter"]
                    .as_str()
                    .is_some_and(|name| !name.is_empty())
        }
        _ => false,
    })
}

/// The layer-7b value an exchange set for `stat` (`power` or `toughness`)
/// on this object, when it is the latest base power/toughness change
/// recorded on it: a later `basePowerToughnessModification` overrides it
/// (CR 613.7 timestamp order inside layer 7b).
pub(in crate::engine) fn marker_exchanged_stat(
    definition: &CardDefinition,
    stat: &str,
) -> Option<i32> {
    let rules = definition.printed_rules();
    let exchanged = rules.iter().rposition(|rule| {
        value_kind(rule) == Some(EXCHANGED_STAT_MARKER) && rule["stat"].as_str() == Some(stat)
    })?;
    let base = rules.iter().rposition(|rule| {
        value_kind(rule) == Some(super::characteristic_layers::BASE_POWER_TOUGHNESS_MARKER)
    });
    if base.is_some_and(|base| base > exchanged) {
        return None;
    }
    i32::try_from(rules[exchanged]["value"].as_i64()?).ok()
}

impl GameEngine {
    /// The power or toughness of `permanent` before layers 7c-7d when an
    /// exchange set it in layer 7b (CR 701.12g): the exchanged value, then
    /// the perpetual adjustment, counters and resolved modifications.
    /// `None` leaves the ordinary layer-7b reading in charge.
    pub(in crate::engine) fn exchanged_intrinsic_stat(
        &self,
        permanent: &CardInstance,
        stat: &str,
    ) -> Option<i32> {
        let base = marker_exchanged_stat(&permanent.definition, stat)?;
        let delta = super::super::perpetual_modifications::stat_delta(&permanent.definition);
        let counters = permanent.counters.get("+1/+1").copied().unwrap_or(0)
            - permanent.counters.get("-1/-1").copied().unwrap_or(0);
        Some(match stat {
            "power" => base + delta.0 + counters + permanent.power_modifier,
            _ => base + delta.1 + counters + permanent.toughness_modifier,
        })
    }

    pub(super) fn execute_player_choices_domain(
        &mut self,
        effect: &Value,
        _next_effect: Option<&Value>,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<bool, EngineError> {
        match value_kind(effect) {
            Some("loseUnspentMana") => self.lose_unspent_mana(effect, stack_object, bindings)?,
            Some("removeAllPlayerCounters") => {
                self.remove_all_player_counters(effect, stack_object, bindings)?;
            }
            Some("exchangeLifeTotals") => {
                self.exchange_life_totals(effect, stack_object, bindings, provider)?;
            }
            Some("exchangeLifeTotalWithStat") => {
                self.exchange_life_total_with_stat(
                    effect,
                    stack_object,
                    bindings,
                    decisions,
                    provider,
                )?;
            }
            _ => {
                return Err(EngineError::new(format!(
                    "unsupported effect reached execution: {}",
                    value_kind(effect).unwrap_or("missingKind")
                )));
            }
        }
        Ok(true)
    }

    /// CR 106.4: the player's mana pool empties now. Mana that a rule lets a
    /// player keep as steps end is lost too: this is not a step ending.
    fn lose_unspent_mana(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Result<(), EngineError> {
        let Some(player_id) = self.resolve_player(&effect["player"], stack_object, bindings) else {
            return Ok(());
        };
        let player_index = self.player_index(&player_id)?;
        let lost = std::mem::take(&mut self.state.players[player_index].mana_pool);
        if !lost.is_empty() {
            let symbols = lost
                .iter()
                .map(|mana| mana.symbol.clone())
                .collect::<Vec<_>>();
            self.record_event(
                "unspentManaLost",
                Some(player_id),
                Some(stack_object.card.instance_id.clone()),
                json!({ "count": symbols.len(), "symbols": symbols }),
            );
        }
        Ok(())
    }

    /// CR 122.1: every counter of the kind leaves the player; the event
    /// records how many were removed.
    fn remove_all_player_counters(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Result<(), EngineError> {
        let Some(player_id) = self.resolve_player(&effect["player"], stack_object, bindings) else {
            return Ok(());
        };
        let player_index = self.player_index(&player_id)?;
        let counter = effect["counter"].as_str().unwrap_or_default().to_string();
        let removed = self.state.players[player_index]
            .counters
            .remove(&counter)
            .unwrap_or(0);
        if removed > 0 {
            self.record_event(
                "playerCountersRemoved",
                Some(player_id),
                Some(stack_object.card.instance_id.clone()),
                json!({ "count": removed, "counter": counter }),
            );
        }
        Ok(())
    }

    /// Whether the player's life total can move from its current value to
    /// `total` (CR 119.7-8, 701.12c): no change is always possible; a gain
    /// must not be prevented and a loss must not be forbidden.
    fn life_total_can_become(&self, player_id: &str, total: i32) -> Result<bool, EngineError> {
        let player_index = self.player_index(player_id)?;
        let player = &self.state.players[player_index];
        if player.has_lost {
            return Ok(false);
        }
        let current = player.life;
        if total == current {
            return Ok(true);
        }
        if total > current {
            return Ok(!self.life_gain_is_prevented(player_id));
        }
        // The loss is checked by the same preparation the loss itself runs
        // (`life_loss_is_possible`), so a rule that forbids losing life
        // forbids the exchange too.
        let loss = current
            .checked_sub(total)
            .ok_or_else(|| EngineError::new("life-total exchange loss overflow"))?;
        self.life_loss_is_possible(player_id, loss)
    }

    /// Moves the player's life total to `total` by a gain or a loss (CR
    /// 119.5), so replacements and triggers see the change.
    fn change_life_total_to(
        &mut self,
        player_id: &str,
        total: i32,
        stack_object: &StackObject,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let current = self.state.players[self.player_index(player_id)?].life;
        if total > current {
            let gained = total
                .checked_sub(current)
                .ok_or_else(|| EngineError::new("life-total exchange gain overflow"))?;
            self.gain_life(player_id, gained, Some(provider))?;
        } else if total < current {
            let lost = current
                .checked_sub(total)
                .ok_or_else(|| EngineError::new("life-total exchange loss overflow"))?;
            self.execute_life_loss_batch(
                vec![player_id.to_string()],
                lost,
                &stack_object.card.instance_id,
                Some(&stack_object.controller),
                super::super::life::LifeLossEventStyle::Direct,
            )?;
        }
        Ok(())
    }

    /// CR 701.12c: each player gains or loses the life needed to equal the
    /// other player's previous total. The same player twice exchanges
    /// nothing.
    fn exchange_life_totals(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let (Some(first), Some(second)) = (
            self.resolve_player(&effect["player"], stack_object, bindings),
            self.resolve_player(&effect["partner"], stack_object, bindings),
        ) else {
            return Ok(());
        };
        if first == second {
            return Ok(());
        }
        let first_life = self.state.players[self.player_index(&first)?].life;
        let second_life = self.state.players[self.player_index(&second)?].life;
        if !(self.life_total_can_become(&first, second_life)?
            && self.life_total_can_become(&second, first_life)?)
        {
            return Ok(());
        }
        self.change_life_total_to(&first, second_life, stack_object, provider)?;
        self.change_life_total_to(&second, first_life, stack_object, provider)?;
        self.record_event(
            "lifeTotalsExchanged",
            Some(stack_object.controller.clone()),
            Some(stack_object.card.instance_id.clone()),
            json!({ "players": [first, second], "lifeTotals": [first_life, second_life] }),
        );
        Ok(())
    }

    /// CR 701.12g: the player's life total becomes the object's previous
    /// power or toughness through a gain or loss, and that characteristic
    /// becomes the player's previous life total in layer 7b.
    fn exchange_life_total_with_stat(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
        decisions: &BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let Some(player_id) = self.resolve_player(&effect["player"], stack_object, bindings) else {
            return Ok(());
        };
        let stat = effect["stat"].as_str().unwrap_or_default().to_string();
        let objects =
            self.characteristic_object_ids(&effect["object"], stack_object, bindings, decisions);
        let [instance_id] = objects.as_slice() else {
            return Ok(());
        };
        let Some((owner_index, card_index)) = self.permanent_position(instance_id) else {
            return Ok(());
        };
        let value = {
            let permanent = &self.state.players[owner_index].battlefield[card_index];
            if stat == "power" {
                self.current_power(permanent)
            } else {
                self.current_toughness(permanent)
            }
        };
        let life = self.state.players[self.player_index(&player_id)?].life;
        if !self.life_total_can_become(&player_id, value)? {
            return Ok(());
        }
        self.change_life_total_to(&player_id, value, stack_object, provider)?;
        // The life change can't move the object, but a replacement or a
        // state-based action is not run here; re-read its position anyway.
        let Some((owner_index, card_index)) = self.permanent_position(instance_id) else {
            return Ok(());
        };
        self.state.players[owner_index].battlefield[card_index]
            .definition
            .printed_rules_mut()
            .push(json!({ "kind": EXCHANGED_STAT_MARKER, "stat": stat, "value": life }));
        self.record_event(
            "lifeTotalExchangedWithStat",
            Some(player_id),
            Some(instance_id.clone()),
            json!({ "stat": stat, "lifeTotal": life, "value": value }),
        );
        Ok(())
    }
}
