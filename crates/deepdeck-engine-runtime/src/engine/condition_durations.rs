//! Continuous effects bounded by a watched state (CR 611.2b).
//!
//! `for as long as SOURCE remains tapped`, `for as long as you control
//! SOURCE`, `for as long as SOURCE remains on the battlefield` and `for as
//! long as it has a COUNTER counter on it` are durations of the ordinary
//! effect primitives (a power/toughness change, a keyword grant, a type or
//! color change), not separate operations. When such an effect starts, the
//! primitive asks this module for the *watch* of its duration and stores it
//! on the rule modifier or characteristic marker it creates. The watch names
//! the watched object (CR 400.7: a new incarnation is a new object) and the
//! state it must keep:
//!
//! - the effect never starts when the state does not hold as it would
//!   begin (CR 611.2b);
//! - a modifier whose watch no longer holds is ignored by its readers and
//!   removed at the next state check, and a watched marker recorded on a
//!   permanent is removed at the same check, so an effect that ended stays
//!   ended even if the state holds again later.
//!
//! Two kinds of watched object exist:
//!
//! - the ability's source (`whileSource*`), one watch for the whole effect;
//! - the affected object itself (`whileAffectedObjectHasCounter`): each
//!   object the effect changes is watched on its own, so only primitives
//!   that create one record per object read it
//!   ([`GameEngine::begin_object_watched_duration`]).
//!
//! Two turn-structure windows are watched here too, because they end inside
//! a turn rather than at a turn boundary the primitives' expiry turn can
//! express:
//!
//! - `untilEndOfCombat` (CR 506.4, 511.3): ends as the combat phase of the
//!   turn it began in ends;
//! - `untilNextUpkeep` (CR 503.1): ends as that player's next upkeep begins.
//!
//! Neither watches an object, so they hold whatever happens to the source.
//! The whole-turn durations (`untilEndOfCurrentTurn`, `untilNextTurn`) stay
//! with their primitives.
use super::*;

/// The rule-modifier field holding the watch of a state-bounded duration.
pub(super) const WATCH_FIELD: &str = "watch";

/// The `expiresBeforeTurn` of a modifier that only its watch ends.
pub(super) const WATCHED_EXPIRY_TURN: u32 = u32::MAX;

/// The IR kind of the affected-object counter window.
const AFFECTED_COUNTER_KIND: &str = "whileAffectedObjectHasCounter";

/// The source states a duration can watch.
fn watched_state(duration: &Value) -> Option<&'static str> {
    match value_kind(duration) {
        Some("whileSourceTapped") => Some("tapped"),
        Some("whileSourceOnBattlefield") => Some("onBattlefield"),
        Some("whileSourceControlled") => Some("controlled"),
        Some(END_OF_COMBAT_KIND) => Some(END_OF_COMBAT_KIND),
        Some(NEXT_UPKEEP_KIND) => Some(NEXT_UPKEEP_KIND),
        _ => None,
    }
}

/// The IR kind, and watch state, of `until end of combat` / `this combat`.
const END_OF_COMBAT_KIND: &str = "untilEndOfCombat";

/// The IR kind, and watch state, of `until [the beginning of] PLAYER's next
/// upkeep`.
const NEXT_UPKEEP_KIND: &str = "untilNextUpkeep";

/// The position of a step in the turn (CR 500.1). The combat phase is the
/// steps from the beginning of combat through combat damage; the engine
/// models no separate end-of-combat step, so the combat phase has ended once
/// a later step begins.
fn step_ordinal(step: &GameStep) -> u8 {
    match step {
        GameStep::Untap => 0,
        GameStep::Upkeep => 1,
        GameStep::Draw => 2,
        GameStep::PrecombatMain => 3,
        GameStep::BeginningOfCombat => 4,
        GameStep::DeclareAttackers => 5,
        GameStep::DeclareBlockers => 6,
        GameStep::CombatDamage => 7,
        GameStep::PostcombatMain => 8,
        GameStep::EndStep => 9,
        GameStep::Cleanup => 10,
    }
}

/// The ordinal of the last step of the combat phase.
const LAST_COMBAT_STEP: u8 = 7;

/// Whether `step` is one of the combat phase's steps.
pub(super) fn in_combat_phase(step: &GameStep) -> bool {
    (step_ordinal(&GameStep::BeginningOfCombat)..=LAST_COMBAT_STEP).contains(&step_ordinal(step))
}

/// The counter kind an affected-object window watches, when `duration` is
/// one with a nonempty counter name.
fn watched_counter(duration: &Value) -> Option<&str> {
    (value_kind(duration) == Some(AFFECTED_COUNTER_KIND))
        .then(|| duration["counter"].as_str())
        .flatten()
        .filter(|counter| !counter.is_empty())
}

/// Whether `duration` is a source-state duration this module can watch with
/// one watch for the whole effect ([`GameEngine::begin_watched_duration`]).
pub(super) fn watched_duration_supported(duration: &Value) -> bool {
    watched_state(duration).is_some()
}

/// Whether `duration` is a watched duration a per-object primitive can
/// watch ([`GameEngine::begin_object_watched_duration`]): a source state, or
/// a counter on the affected object.
pub(super) fn object_watched_duration_supported(duration: &Value) -> bool {
    watched_duration_supported(duration) || watched_counter(duration).is_some()
}

/// Whether `duration` is any watched duration (the per-object primitives
/// use it to choose the watched path instead of a turn lifetime).
pub(super) fn is_watched_duration(duration: &Value) -> bool {
    watched_state(duration).is_some() || value_kind(duration) == Some(AFFECTED_COUNTER_KIND)
}

/// How an effect with a duration starts.
pub(super) enum WatchedDurationStart {
    /// Not a watched duration: the primitive keeps its own lifetime.
    Unwatched,
    /// A watched duration whose state does not hold now (CR 611.2b): the
    /// effect does nothing.
    NeverStarts,
    /// A watched duration in force: store this watch on the modifier.
    Watch(Value),
}

impl GameEngine {
    /// The watch of `duration` for an effect created by `stack_object`. Only
    /// source states are watched here; an affected-object window needs the
    /// object and is refused by the support checks of the primitives that
    /// call this function.
    pub(super) fn begin_watched_duration(
        &self,
        duration: &Value,
        stack_object: &StackObject,
    ) -> WatchedDurationStart {
        let Some(state) = watched_state(duration) else {
            return WatchedDurationStart::Unwatched;
        };
        if let Some(watch) = self.turn_structure_watch(state, duration, stack_object) {
            return watch;
        }
        let watch = json!({
            "state": state,
            "sourceCardInstanceId": stack_object.card.instance_id,
            "sourceIdentity": Self::tracked_zone_identity(&stack_object.card),
            "controllerId": stack_object.controller,
        });
        if self.watch_holds(&watch) {
            WatchedDurationStart::Watch(watch)
        } else {
            WatchedDurationStart::NeverStarts
        }
    }

    /// The watch of `duration` for the effect on one affected permanent: a
    /// source state (the same watch as [`Self::begin_watched_duration`]), or
    /// a counter on that permanent, watched on the incarnation the effect
    /// changes (CR 400.7). An effect on an object that has no such counter
    /// as it would begin never starts (CR 611.2b).
    pub(super) fn begin_object_watched_duration(
        &self,
        duration: &Value,
        stack_object: &StackObject,
        instance_id: &str,
    ) -> WatchedDurationStart {
        let Some(counter) = watched_counter(duration) else {
            return self.begin_watched_duration(duration, stack_object);
        };
        let Some((player, index)) = self.permanent_position(instance_id) else {
            return WatchedDurationStart::NeverStarts;
        };
        let object = &self.state.players[player].battlefield[index];
        let watch = json!({
            "state": "hasCounter",
            "objectInstanceId": instance_id,
            "objectIdentity": Self::tracked_zone_identity(object),
            "counter": counter,
        });
        if self.watch_holds(&watch) {
            WatchedDurationStart::Watch(watch)
        } else {
            WatchedDurationStart::NeverStarts
        }
    }

    /// The watch of a turn-structure window, or `None` for a source state.
    ///
    /// - `untilEndOfCombat` records the turn and the ordinal, among that
    ///   turn's combat phases, of the combat phase it ends with: the current
    ///   one when the effect begins during combat, otherwise the next one to
    ///   begin. Counting started combat phases (`combatPhaseStarted`) rather
    ///   than reading the step keeps an additional combat phase (CR 500.8)
    ///   from extending an effect of the previous one. An effect with no later
    ///   combat phase that turn lasts until that turn ends.
    /// - `untilNextUpkeep` records the turn number of the named player's next
    ///   turn; a player who takes no more turns leaves nothing to start, so
    ///   the effect never starts rather than lasting forever.
    fn turn_structure_watch(
        &self,
        state: &str,
        duration: &Value,
        stack_object: &StackObject,
    ) -> Option<WatchedDurationStart> {
        match state {
            END_OF_COMBAT_KIND => {
                let started = self.combat_phases_started_this_turn();
                let ends_with = if in_combat_phase(&self.state.step) {
                    started
                } else {
                    started + 1
                };
                Some(WatchedDurationStart::Watch(json!({
                    "state": END_OF_COMBAT_KIND,
                    "turn": self.state.turn_number,
                    "endsWithCombatPhase": ends_with,
                })))
            }
            NEXT_UPKEEP_KIND => Some(
                self.resolve_player(&duration["player"], stack_object, &BTreeMap::new())
                    .and_then(|player_id| self.next_turn_number_for_player(&player_id))
                    .map_or(WatchedDurationStart::NeverStarts, |turn| {
                        WatchedDurationStart::Watch(json!({
                            "state": NEXT_UPKEEP_KIND,
                            "endsAtUpkeepOfTurn": turn,
                        }))
                    }),
            ),
            _ => None,
        }
    }

    /// The number of combat phases begun this turn (CR 506.1, 500.8).
    fn combat_phases_started_this_turn(&self) -> u64 {
        let turn = self.state.turn_number;
        self.state
            .events
            .iter()
            .filter(|event| event.turn_number == turn && event.kind == "combatPhaseStarted")
            .count() as u64
    }

    /// Whether a turn-structure watch still holds, or `None` for another
    /// watch.
    fn turn_structure_watch_holds(&self, watch: &Value) -> Option<bool> {
        let turn = u64::from(self.state.turn_number);
        let step = step_ordinal(&self.state.step);
        match watch["state"].as_str() {
            Some(END_OF_COMBAT_KIND) => Some(
                watch["turn"].as_u64() == Some(turn)
                    && watch["endsWithCombatPhase"]
                        .as_u64()
                        .is_some_and(|ends_with| {
                            let started = self.combat_phases_started_this_turn();
                            started < ends_with
                                || (started == ends_with && in_combat_phase(&self.state.step))
                        }),
            ),
            Some(NEXT_UPKEEP_KIND) => Some(
                watch["endsAtUpkeepOfTurn"]
                    .as_u64()
                    .is_some_and(|end| turn < end || (turn == end && step == 0)),
            ),
            _ => None,
        }
    }

    /// Whether the watch of `watch` still holds: the same watched object is
    /// on the battlefield and keeps the watched state, or the turn-structure
    /// window has not ended.
    fn watch_holds(&self, watch: &Value) -> bool {
        if watch["state"].as_str() == Some("hasCounter") {
            return self.counter_watch_holds(watch);
        }
        if let Some(holds) = self.turn_structure_watch_holds(watch) {
            return holds;
        }
        let Some(source_id) = watch["sourceCardInstanceId"].as_str() else {
            return false;
        };
        let Some((player, index)) = self.permanent_position(source_id) else {
            return false;
        };
        let source = &self.state.players[player].battlefield[index];
        if Self::tracked_zone_identity(source) != watch["sourceIdentity"].as_str() {
            return false;
        }
        match watch["state"].as_str() {
            Some("tapped") => source.tapped,
            Some("onBattlefield") => true,
            Some("controlled") => {
                watch["controllerId"].as_str() == Some(source.controller.as_str())
            }
            _ => false,
        }
    }

    /// `for as long as it has a COUNTER counter on it` (CR 122.1, 611.2b):
    /// the same incarnation of the affected permanent is on the battlefield
    /// with at least one counter of that kind.
    fn counter_watch_holds(&self, watch: &Value) -> bool {
        let (Some(object_id), Some(counter)) = (
            watch["objectInstanceId"].as_str(),
            watch["counter"].as_str(),
        ) else {
            return false;
        };
        let Some((player, index)) = self.permanent_position(object_id) else {
            return false;
        };
        let object = &self.state.players[player].battlefield[index];
        Self::tracked_zone_identity(object) == watch["objectIdentity"].as_str()
            && object.counters.get(counter).is_some_and(|count| *count > 0)
    }

    /// Whether a rule modifier is still in force as far as its watched
    /// duration is concerned. A modifier without a watch is unaffected.
    pub(super) fn watched_duration_holds(&self, modifier: &Value) -> bool {
        modifier
            .get(WATCH_FIELD)
            .is_none_or(|watch| self.watch_holds(watch))
    }

    /// Ends every watched effect whose state no longer holds (CR 611.2b):
    /// the watched rule modifiers, and the watched characteristic markers
    /// recorded on battlefield permanents. Called with the state checks, so
    /// an effect that ended is gone before its state could hold again.
    pub(super) fn expire_watched_durations(&mut self) {
        let expired = self
            .state
            .rule_modifiers
            .iter()
            .map(|modifier| !self.watched_duration_holds(modifier))
            .collect::<Vec<_>>();
        if expired.contains(&true) {
            let mut index = 0;
            self.state.rule_modifiers.retain(|_| {
                let keep = !expired[index];
                index += 1;
                keep
            });
        }
        self.expire_watched_markers();
    }

    /// Removes the watched markers whose watch no longer holds from the
    /// printed layer of each battlefield permanent that records one.
    fn expire_watched_markers(&mut self) {
        let mut ended = Vec::new();
        for (player_index, player) in self.state.players.iter().enumerate() {
            for (card_index, permanent) in player.battlefield.iter().enumerate() {
                let rules = permanent
                    .definition
                    .printed_rules()
                    .iter()
                    .map(|rule| !self.watched_duration_holds(rule))
                    .collect::<Vec<_>>();
                if rules.contains(&true) {
                    ended.push((player_index, card_index, rules));
                }
            }
        }
        for (player_index, card_index, rules) in ended {
            let mut index = 0;
            self.state.players[player_index].battlefield[card_index]
                .definition
                .printed_rules_mut()
                .retain(|_| {
                    let keep = !rules[index];
                    index += 1;
                    keep
                });
        }
    }
}

#[cfg(test)]
#[path = "condition_durations_tests.rs"]
mod tests;
