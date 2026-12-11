//! The attack and block declarations of one object during the current
//! combat (`attacked or blocked this combat`, CR 506.1, 508.1a, 509.1a),
//! read from the event log for the same incarnation of the object.
//!
//! `this combat` is the latest combat phase of this turn: the declarations
//! recorded since its `combatPhaseStarted` event. With no combat phase this
//! turn, the object attacked or blocked in no combat.
//!
//! The same declarations and the battlefield entry are also read over a
//! window bounded by one player's turns (`attacked during your last turn`,
//! `entered since your last turn ended`, `attacked or blocked since your
//! last upkeep`, CR 500.1, 503.1). The window is located with the
//! `turnStarted` records of that player:
//!
//! ```text
//! lastTurn           the turn of the player's latest `turnStarted` before
//!                    the current turn; no such turn: an empty window
//! sinceLastTurnEnded every turn after that one; no such turn: the game
//! sinceLastUpkeep    every record after the latest `turnStarted` of the
//!                    player whose upkeep is not in progress (during the
//!                    player's own untap or upkeep step, the previous one);
//!                    no such turn: the game
//! ```
//!
//! A candidate-controller window is a status atom
//! (`attackedDuringControllerLastTurn`); an ability-controller window is the
//! `historyInPeriod` relation of `object_relation_eval.rs`, whose player the
//! source resolves. Both read through `permanent_history_in_window`.

use serde_json::Value;

use super::{CardInstance, GameEngine, GameEvent, GameStep};

/// The facts a period history reads (CR 508.1a, 509.1a, 110.2).
pub(super) const PERIOD_FACTS: [&str; 3] = ["attacked", "blocked", "entered"];

/// The windows a period history reads, with the suffix of their
/// candidate-controller status atom.
const PERIOD_WINDOWS: [(&str, &str); 3] = [
    ("lastTurn", "DuringControllerLastTurn"),
    ("sinceLastTurnEnded", "SinceControllerLastTurnEnded"),
    ("sinceLastUpkeep", "SinceControllerLastUpkeep"),
];

/// Whether `window` is a period this module locates.
pub(super) fn period_window_supported(window: Option<&str>) -> bool {
    window.is_some_and(|window| PERIOD_WINDOWS.iter().any(|(name, _)| *name == window))
}

/// The fact and window of a candidate-controller period status atom
/// (`blockedSinceControllerLastUpkeep`): `None` for any other kind.
fn controller_period_kind(kind: &str) -> Option<(&'static str, &'static str)> {
    PERIOD_FACTS.iter().find_map(|fact| {
        let suffix = kind.strip_prefix(fact)?;
        PERIOD_WINDOWS
            .iter()
            .find(|(_, candidate)| *candidate == suffix)
            .map(|(window, _)| (*fact, *window))
    })
}

/// The object facts of the combat period, and the facts over a window of
/// the object's controller's turns.
pub(super) fn is_combat_history_kind(kind: &str) -> bool {
    matches!(kind, "attackedThisCombat" | "blockedThisCombat")
        || controller_period_kind(kind).is_some()
}

impl GameEngine {
    /// Whether this incarnation of `permanent` was declared as an attacker
    /// (`attackedThisCombat`) or a blocker (`blockedThisCombat`) since the
    /// latest combat phase of this turn began, or has a period fact of its
    /// controller's turns (`attackedDuringControllerLastTurn`). `None` for
    /// any other kind.
    pub(super) fn permanent_history_this_combat(
        &self,
        permanent: &CardInstance,
        kind: &str,
    ) -> Option<bool> {
        if let Some((fact, window)) = controller_period_kind(kind) {
            return self.permanent_history_in_window(
                permanent,
                fact,
                window,
                &permanent.controller,
            );
        }
        let declarations: &[&str] = match kind {
            "attackedThisCombat" => &["attackerDeclared", "declaredAttacker"],
            "blockedThisCombat" => &["blockerDeclared"],
            _ => return None,
        };
        let turn = self.state.turn_number;
        let Some(start) = self
            .state
            .events
            .iter()
            .rposition(|event| event.turn_number == turn && event.kind == "combatPhaseStarted")
        else {
            return Some(false);
        };
        let current = self.object_identity_value(&permanent.instance_id);
        let same_object = |detail: &Value| {
            detail
                .get("objectIdentity")
                .is_none_or(|identity| identity.is_null() || *identity == current)
        };
        Some(self.state.events[start..].iter().any(|event| {
            event.turn_number == turn
                && declarations.contains(&event.kind.as_str())
                && event.card_instance_id.as_deref() == Some(permanent.instance_id.as_str())
                && same_object(&event.detail)
        }))
    }

    /// Whether this incarnation of `permanent` has the period fact `fact`
    /// (`attacked`, `blocked`, `entered`) within `window` of `player_id`'s
    /// turns. `None` for an unknown fact or window: the caller refuses it,
    /// never reads it as false.
    pub(super) fn permanent_history_in_window(
        &self,
        permanent: &CardInstance,
        fact: &str,
        window: &str,
        player_id: &str,
    ) -> Option<bool> {
        if !PERIOD_FACTS.contains(&fact) {
            return None;
        }
        let window = self.period_window(window, player_id)?;
        let id = permanent.instance_id.as_str();
        if fact == "entered" {
            // The latest entry of the card is the entry of the permanent it
            // is now (CR 400.7); an earlier incarnation's entry is not its.
            return Some(
                self.state
                    .events
                    .iter()
                    .rev()
                    .find(|event| {
                        event.kind == "permanentEnteredBattlefield"
                            && event.card_instance_id.as_deref() == Some(id)
                    })
                    .is_some_and(|entry| window.contains(entry)),
            );
        }
        let declarations: &[&str] = if fact == "attacked" {
            &["attackerDeclared", "declaredAttacker"]
        } else {
            &["blockerDeclared"]
        };
        let current = self.object_identity_value(id);
        Some(self.state.events.iter().any(|event| {
            declarations.contains(&event.kind.as_str())
                && event.card_instance_id.as_deref() == Some(id)
                && event
                    .detail
                    .get("objectIdentity")
                    .is_none_or(|identity| identity.is_null() || *identity == current)
                && window.contains(event)
        }))
    }

    /// The records of `window` of `player_id`'s turns. `None` for an
    /// unknown window.
    fn period_window(&self, window: &str, player_id: &str) -> Option<PeriodWindow> {
        let current = self.state.turn_number;
        let starts = self
            .state
            .events
            .iter()
            .filter(|event| {
                event.kind == "turnStarted" && event.player_id.as_deref() == Some(player_id)
            })
            .collect::<Vec<_>>();
        let previous_turn = starts
            .iter()
            .rev()
            .find(|start| start.turn_number < current)
            .map(|start| start.turn_number);
        Some(match window {
            "lastTurn" => previous_turn.map_or(PeriodWindow::Never, PeriodWindow::Turn),
            "sinceLastTurnEnded" => {
                previous_turn.map_or(PeriodWindow::Always, PeriodWindow::AfterTurn)
            }
            "sinceLastUpkeep" => {
                // The player's own upkeep in progress is not their last
                // upkeep: the window starts at the previous one.
                let active = self
                    .state
                    .players
                    .get(self.state.active_player)
                    .is_some_and(|player| player.id == player_id);
                let upkeep_in_progress =
                    active && matches!(self.state.step, GameStep::Untap | GameStep::Upkeep);
                starts
                    .iter()
                    .rev()
                    .find(|start| !upkeep_in_progress || start.turn_number < current)
                    .map_or(PeriodWindow::Always, |start| {
                        PeriodWindow::AfterSequence(start.sequence)
                    })
            }
            _ => return None,
        })
    }
}

/// The records a period window holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PeriodWindow {
    /// The records of one turn.
    Turn(u32),
    /// The records of every turn after one.
    AfterTurn(u32),
    /// The records after one record.
    AfterSequence(usize),
    /// No record: the player took no such turn.
    Never,
    /// Every record: the window starts with the game.
    Always,
}

impl PeriodWindow {
    fn contains(self, event: &GameEvent) -> bool {
        match self {
            Self::Turn(turn) => event.turn_number == turn,
            Self::AfterTurn(turn) => event.turn_number > turn,
            Self::AfterSequence(sequence) => event.sequence > sequence,
            Self::Never => false,
            Self::Always => true,
        }
    }
}
