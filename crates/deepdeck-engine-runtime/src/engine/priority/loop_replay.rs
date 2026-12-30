//! The priority decisions of an accepted loop shortcut, answered without
//! enumerating every legal action (CR 732.2–732.3).
//!
//! A replayed decision is answered from the loop body. The looping player's
//! recorded action is validated alone: the legal actions of its one source
//! object must still contain it, exactly (route, targets and payment), as
//! for a submitted action. The other questions the window asks of a player
//! (would it be asked at all? what can a `newLegalAction` defender do?) only
//! need a summary of its options, which is recomputed only when a digest of
//! the parts of the game its options depend on has changed; otherwise the
//! summary computed at an identical point of an earlier iteration is reused.

use super::super::*;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// How the replay answers a priority decision.
pub(in crate::engine) enum ReplayedPriority {
    /// The body's answer, validated against the current game.
    Answered(LegalAction),
    /// The replay stopped at this decision: the player is asked.
    Stopped,
    /// The window builds and asks the decision as usual; the replay, if
    /// still active, makes its usual checks there.
    AskAsUsual,
}

/// Above this many cached option summaries, the cache restarts.
const MAX_CACHED_OPTION_SUMMARIES: usize = 4096;

/// What a priority decision's options say about the player.
pub(in crate::engine) struct ReplayOptionSummary {
    has_non_mana_action: bool,
    has_mana_action: bool,
    /// The `loop_option_identity` of every non-mana option.
    identities: BTreeSet<String>,
}

/// Option summaries of the replay's priority decisions, by player and
/// option digest. It lives as long as one priority window.
#[derive(Default)]
pub(in crate::engine) struct ReplayOptionCache {
    summaries: HashMap<(usize, u64), Rc<ReplayOptionSummary>>,
    /// Decisions (by player and option digest) where the player is known to
    /// have a non-mana action, so it is asked.
    asked: HashSet<(usize, u64)>,
    /// Whether a player that submits could act, by player and option digest.
    acts: HashMap<(usize, u64), bool>,
    /// How long checking one source object's actions took last time.
    source_costs: HashMap<String, Duration>,
}

impl ReplayOptionCache {
    pub(in crate::engine) fn clear(&mut self) {
        self.summaries.clear();
        self.asked.clear();
        self.acts.clear();
        self.source_costs.clear();
    }
}

fn is_mana_action(action: &LegalAction) -> bool {
    action
        .decisions
        .get("manaAbility")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn hash_card(card: &CardInstance, hasher: &mut DefaultHasher) {
    card.instance_id.hash(hasher);
    card.definition.id.hash(hasher);
    card.definition.name.hash(hasher);
    card.owner.hash(hasher);
    card.controller.hash(hasher);
    card.tapped.hash(hasher);
    card.summoning_sick.hash(hasher);
    card.damage_marked.hash(hasher);
    card.power_modifier.hash(hasher);
    card.toughness_modifier.hash(hasher);
    card.counters.hash(hasher);
    // Incarnation markers name an object; they grant no action.
    card.flags
        .iter()
        .filter(|(flag, _)| !flag.starts_with(zone_change_triggers::TRACKED_ZONE_PREFIX))
        .for_each(|entry| entry.hash(hasher));
    card.battle_protector.hash(hasher);
    card.attached_to.hash(hasher);
}

impl GameEngine {
    /// A digest of what a player's priority options depend on: the step,
    /// the stack, permissions and rule modifiers, every permanent (they
    /// grant, restrict or are targets of actions) and every graveyard and
    /// exile card, and the player's own life, counters, mana pool, land plays,
    /// hand, command zone and library. Other players' life totals, hands and
    /// libraries are left out, so a loop that drains or mills the opponent
    /// leaves the looping player's digest unchanged. Two decisions with equal
    /// digests have the same options; per-turn limits read from the event
    /// history are the known exception, and they only remove options.
    fn replay_option_digest(&self, player_index: usize) -> u64 {
        let mut hasher = DefaultHasher::new();
        player_index.hash(&mut hasher);
        self.state.turn_number.hash(&mut hasher);
        self.state.active_player.hash(&mut hasher);
        format!("{:?}|{:?}", self.state.status, self.state.step).hash(&mut hasher);
        for object in &self.state.stack {
            object.controller.hash(&mut hasher);
            hash_card(&object.card, &mut hasher);
            object.ability_kind.hash(&mut hasher);
            object
                .ability_rule
                .as_ref()
                .map(Value::to_string)
                .hash(&mut hasher);
            format!("{:?}", object.targets).hash(&mut hasher);
        }
        format!("{:?}", self.state.combat).hash(&mut hasher);
        serde_json::to_string(&self.state.permissions)
            .unwrap_or_default()
            .hash(&mut hasher);
        serde_json::to_string(&self.state.rule_modifiers)
            .unwrap_or_default()
            .hash(&mut hasher);
        for commander in &self.state.commanders {
            commander.card_instance_id.hash(&mut hasher);
            commander.casts_from_command_zone.hash(&mut hasher);
        }
        for (index, player) in self.state.players.iter().enumerate() {
            player.id.hash(&mut hasher);
            player.has_lost.hash(&mut hasher);
            // Every permanent may grant, restrict or be the target of an
            // action, and public graveyards and exile may hold its targets.
            for zone in [&player.battlefield, &player.graveyard, &player.exile] {
                zone.len().hash(&mut hasher);
                zone.iter().for_each(|card| hash_card(card, &mut hasher));
            }
            if index != player_index {
                continue;
            }
            // The player's own resources and the cards it may cast or use.
            player.life.hash(&mut hasher);
            player.land_plays_remaining.hash(&mut hasher);
            player.counters.hash(&mut hasher);
            for mana in &player.mana_pool {
                mana.symbol.hash(&mut hasher);
                mana.spend_restriction
                    .as_ref()
                    .map(Value::to_string)
                    .hash(&mut hasher);
            }
            for zone in [&player.hand, &player.command_zone] {
                zone.len().hash(&mut hasher);
                zone.iter().for_each(|card| hash_card(card, &mut hasher));
            }
            player.library.len().hash(&mut hasher);
            if let Some(top) = player.library.last() {
                hash_card(top, &mut hasher);
            }
        }
        hasher.finish()
    }

    /// The option summary of `player_index`'s priority decision now,
    /// computed only when no identical decision was summarised before.
    fn replay_option_summary(
        &self,
        cache: &mut ReplayOptionCache,
        player_index: usize,
        stop_at: Option<&dyn Fn(&LegalAction) -> bool>,
    ) -> Result<Rc<ReplayOptionSummary>, EngineError> {
        let key = (player_index, self.replay_option_digest(player_index));
        if let Some(summary) = cache.summaries.get(&key) {
            return Ok(Rc::clone(summary));
        }
        let (options, stopped) = match stop_at {
            Some(stop_at) => {
                let (options, stopped) =
                    self.legal_priority_actions_until(player_index, stop_at)?;
                if stopped && !options.iter().any(stop_at) {
                    // Split second or phasing removed the option it stopped at.
                    (self.try_legal_priority_actions(player_index)?, false)
                } else {
                    (options, stopped)
                }
            }
            None => (self.try_legal_priority_actions(player_index)?, false),
        };
        let summary = Rc::new(ReplayOptionSummary {
            has_non_mana_action: options
                .iter()
                .any(|action| action.kind != ActionKind::PassPriority && !is_mana_action(action)),
            has_mana_action: options.iter().any(is_mana_action),
            identities: options.iter().filter_map(loop_option_identity).collect(),
        });
        if stopped {
            // Cut short at the action that answers the caller's question: it
            // answers only that question, so it is not kept.
            return Ok(summary);
        }
        if cache.summaries.len() >= MAX_CACHED_OPTION_SUMMARIES {
            cache.summaries.clear();
        }
        cache.summaries.insert(key, Rc::clone(&summary));
        Ok(summary)
    }

    /// Whether one of `sources` still gives `player_index` a non-mana
    /// priority action, trying the sources quickest to check first.
    fn replay_some_source_acts(
        &self,
        cache: &mut ReplayOptionCache,
        player_index: usize,
        sources: &[String],
    ) -> Result<bool, EngineError> {
        let mut ordered = sources.iter().collect::<Vec<_>>();
        ordered.sort_by_key(|source| cache.source_costs.get(*source).copied().unwrap_or_default());
        for source in ordered {
            let started = Instant::now();
            let acts = self
                .legal_priority_actions_of_source(player_index, source)?
                .iter()
                .any(|action| loop_option_identity(action).is_some());
            cache.source_costs.insert(source.clone(), started.elapsed());
            if acts {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether a player that submits is asked now (`has_priority_action`).
    fn replay_player_acts(
        &self,
        cache: &mut ReplayOptionCache,
        player_index: usize,
    ) -> Result<bool, EngineError> {
        let key = (player_index, self.replay_option_digest(player_index));
        if let Some(acts) = cache.acts.get(&key) {
            return Ok(*acts);
        }
        let acts = self.has_priority_action(&self.discovery(), player_index)?;
        if cache.acts.len() >= MAX_CACHED_OPTION_SUMMARIES {
            cache.acts.clear();
        }
        cache.acts.insert(key, acts);
        Ok(acts)
    }

    /// Answers `player_index`'s priority decision from the replayed loop
    /// body, or tells the window to build the decision as usual: the replay
    /// stopped (or stops) here, or the decision differs from the body and
    /// the usual path reaches the same divergence.
    pub(in crate::engine) fn replayed_priority_action(
        &mut self,
        protocol: &mut LoopProtocol<'_>,
        cache: &mut ReplayOptionCache,
        player_index: usize,
        nonpass_action_taken: bool,
    ) -> Result<ReplayedPriority, EngineError> {
        let player_id = self.state.players[player_index].id.clone();
        let requires_explicit_pass =
            protocol.requests_explicit_priority_pass(self.state.deciding_player_id(&player_id));
        let submits = protocol.submits_priority_actions(self.state.deciding_player_id(&player_id));
        // Whether the window would ask the player (see `should_prompt`), and
        // whether its decision has more than one option.
        let asked = |summary: &ReplayOptionSummary| {
            summary.has_non_mana_action
                || (requires_explicit_pass && (summary.has_mana_action || nonpass_action_taken))
        };
        let (action, branching) = match protocol.priority_expectation(&self.state, &player_id) {
            ReplayPriorityExpectation::Ends => return Ok(ReplayedPriority::AskAsUsual),
            ReplayPriorityExpectation::Unrecorded if submits => {
                return Ok(if self.replay_player_acts(cache, player_index)? {
                    ReplayedPriority::AskAsUsual
                } else {
                    ReplayedPriority::Answered(self.pass_priority_action(player_index))
                });
            }
            ReplayPriorityExpectation::Unrecorded => {
                // Stops at the first option that would make the player asked.
                let asking = |action: &LegalAction| {
                    (action.kind != ActionKind::PassPriority && !is_mana_action(action))
                        || (requires_explicit_pass && is_mana_action(action))
                };
                let summary = self.replay_option_summary(cache, player_index, Some(&asking))?;
                if asked(&summary) {
                    // Asked where the body was not: the usual path stops the
                    // replay (a breakpoint or a divergence) and asks.
                    return Ok(ReplayedPriority::AskAsUsual);
                }
                // Not asked, as when the loop was recorded: the window
                // passes for the player without consulting the body.
                return Ok(ReplayedPriority::Answered(
                    self.pass_priority_action(player_index),
                ));
            }
            ReplayPriorityExpectation::Recorded { pass: true, .. } if submits => {
                if !self.replay_player_acts(cache, player_index)? {
                    return Ok(ReplayedPriority::AskAsUsual);
                }
                (self.pass_priority_action(player_index), true)
            }
            ReplayPriorityExpectation::Recorded {
                pass: true,
                option_sources,
                ..
            } => {
                // The player is still asked if it was at an identical
                // decision before, or if one of the sources it could use when
                // the loop was recorded still has a non-mana action.
                let key = (player_index, self.replay_option_digest(player_index));
                let branching = if let Some(summary) = cache.summaries.get(&key) {
                    if !asked(summary) {
                        return Ok(ReplayedPriority::AskAsUsual);
                    }
                    summary.has_non_mana_action || summary.has_mana_action
                } else if cache.asked.contains(&key)
                    || self.replay_some_source_acts(cache, player_index, &option_sources)?
                {
                    cache.asked.insert(key);
                    true
                } else {
                    let summary = self.replay_option_summary(cache, player_index, None)?;
                    if !asked(&summary) {
                        return Ok(ReplayedPriority::AskAsUsual);
                    }
                    summary.has_non_mana_action || summary.has_mana_action
                };
                (self.pass_priority_action(player_index), branching)
            }
            ReplayPriorityExpectation::Recorded {
                pass: false,
                key,
                source,
                statement,
                action_id,
                ..
            } => {
                let Some(source) = source else {
                    return Ok(ReplayedPriority::AskAsUsual);
                };
                let mut matches = self
                    .legal_priority_actions_agreeing(player_index, &source, &statement, false)?
                    .into_iter()
                    .filter(|action| loop_action_key(action) == key);
                let (Some(mut action), None) = (matches.next(), matches.next()) else {
                    // No longer legal (or ambiguous): the usual path finds the
                    // same and stops with a divergence.
                    return Ok(ReplayedPriority::AskAsUsual);
                };
                action.id = action_id;
                (action, true)
            }
        };
        if self.rng_peek() != protocol.replay_rng_peek().unwrap_or_default() {
            // CR 732.3: a shortcut cannot depend on a random result.
            protocol.stop_replay(&self.state, "randomness", None);
            // As in the usual path, which checks randomness before asking.
            return Ok(ReplayedPriority::AskAsUsual);
        }
        let identities = match protocol.new_legal_action_baseline(&player_id) {
            Some(baseline) => {
                // Stops at the first option of a kind, source or route the
                // defender did not have in the recorded iteration.
                let new_identity = |action: &LegalAction| {
                    loop_option_identity(action)
                        .is_some_and(|identity| !baseline.contains(&identity))
                };
                Some(self.replay_option_summary(cache, player_index, Some(&new_identity))?)
            }
            None => None,
        };
        let Some(key) = protocol.replay_priority_answer(
            &self.state,
            &player_id,
            identities.as_deref().map(|summary| &summary.identities),
        ) else {
            return Ok(ReplayedPriority::Stopped);
        };
        if key != loop_action_key(&action) {
            protocol.stop_replay(&self.state, "divergence", None);
            return Ok(ReplayedPriority::Stopped);
        }
        if branching {
            self.branching_decision_sequence
                .set(self.branching_decision_sequence.get().saturating_add(1));
        }
        Ok(ReplayedPriority::Answered(action))
    }
}
