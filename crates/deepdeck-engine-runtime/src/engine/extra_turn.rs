//! Turn succession with extra turns (CR 500.7). An effect that gives a player
//! an extra turn adds it directly after the current turn; when several extra
//! turns are pending after the same turn, the most recently created one is
//! taken first. The player need not be the active player: `target opponent
//! takes an extra turn after this one` hands the next turn to that opponent.
//! An extra turn is inserted into the turn order, it does not move it: once
//! the extra turns created after a turn have all been taken, play resumes with
//! the player who would have taken the turn after that original turn
//! (CR 500.7, 102.1). That player is recorded as a `turnOrderResume` modifier
//! that follows the chain of extra turns.
//!
//! An extra turn a later `that turn` reads carries a `createdTurnId`. While
//! that turn is being taken, a `createdTurnInProgress` marker names it with
//! its turn number; the rules bound to the created turn (a lifetime `during
//! that turn`, a step `of that turn`) apply only while the marker does.

use super::player_event_replacement::SkippedTurnProgram;
use super::*;

const EXTRA_TURN: &str = "extraTurnForPlayer";
const TURN_ORDER_RESUME: &str = "turnOrderResume";
const CREATED_TURN_IN_PROGRESS: &str = "createdTurnInProgress";
const CREATED_TURN_ID: &str = "createdTurnId";
const DURING_CREATED_TURN_ID: &str = "duringCreatedTurnId";

/// Whether `reference` is the symbolic created-turn reference a program
/// binds (`{"kind": "createdTurn", "binding": NAME}`).
pub(super) fn created_turn_reference_supported(reference: &Value) -> bool {
    value_kind(reference) == Some("createdTurn") && reference["binding"].is_string()
}

impl GameEngine {
    /// Chooses the active player of the next turn once the current turn has
    /// ended: the player of the most recent extra turn created for the turn
    /// just completed, else the player whose normal turn was interrupted by a
    /// chain of extra turns, else the next live player in turn order. A
    /// player who must skip their next turn (CR 500.11) does not take it: the
    /// turn after it is chosen the same way, from that player, and what was
    /// pending after the skipped turn (older extra turns of the chain, the
    /// resume marker) is pending now.
    ///
    /// A replacement by which that player skips the turn (`If you would
    /// begin your turn while ..., you may skip that turn instead`) is offered
    /// before a scheduled skip is used: the player chooses between them
    /// (CR 616.1), and the scheduled one then waits for their next turn.
    /// Returns the programs those replacements still owe (CR 614.10b).
    fn advance_to_next_turn_player(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<Vec<SkippedTurnProgram>, EngineError> {
        let mut owed = Vec::new();
        let mut used = BTreeSet::new();
        loop {
            self.select_next_turn_player();
            let player_id = self.state.players[self.state.active_player].id.clone();
            if let Some(skipped) =
                self.select_skipped_turn_replacement(&player_id, &mut used, provider)?
            {
                self.record_event(
                    "turnPartSkipped",
                    Some(player_id),
                    None,
                    json!({ "part": "turn" }),
                );
                owed.push(skipped);
            } else if !self.consume_skipped_turn_part(&player_id, "turn") {
                // CR 724.1b: a control of the player's next turn waited for
                // the turn they actually take.
                self.begin_controlled_turn(&player_id);
                return Ok(owed);
            }
            self.rekey_turn_succession_after_skipped_turn();
        }
    }

    /// Passes from the turn that just ended to the next one: its player and
    /// its number, then what a skipped turn's replacement performs as the
    /// first thing of it (CR 614.10b).
    pub(super) fn pass_to_next_turn(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        self.with_quantity_transaction(|engine| {
            let owed = engine.advance_to_next_turn_player(provider)?;
            engine.state.turn_number += 1;
            for skipped in &owed {
                engine.perform_skipped_turn_program(skipped, provider)?;
            }
            Ok(())
        })
    }

    /// The skipped turn never happens, so the extra turns and the resume
    /// marker keyed after it are due after the turn that just ended.
    fn rekey_turn_succession_after_skipped_turn(&mut self) {
        let turn_number = u64::from(self.state.turn_number);
        for modifier in &mut self.state.rule_modifiers {
            if matches!(value_kind(modifier), Some(EXTRA_TURN | TURN_ORDER_RESUME))
                && modifier["afterTurn"].as_u64() == Some(turn_number + 1)
            {
                modifier["afterTurn"] = json!(turn_number);
            }
        }
    }

    fn select_next_turn_player(&mut self) {
        let turn_number = u64::from(self.state.turn_number);
        // The created turn that just ended (or was skipped) is over.
        self.state
            .rule_modifiers
            .retain(|modifier| value_kind(modifier) != Some(CREATED_TURN_IN_PROGRESS));
        // Removed first: the extra-turn search below keeps modifier indices.
        let resume = self.take_turn_order_resume(turn_number);
        let extra_turn = self.state.rule_modifiers.iter().enumerate().rev().find_map(
            |(modifier_index, modifier)| {
                if value_kind(modifier) != Some(EXTRA_TURN)
                    || modifier["afterTurn"].as_u64() != Some(turn_number)
                {
                    return None;
                }
                let player_id = modifier["playerId"].as_str()?;
                let player_index = self
                    .state
                    .players
                    .iter()
                    .position(|player| player.id == player_id && !player.has_lost)?;
                Some((
                    modifier_index,
                    player_index,
                    player_id.to_string(),
                    modifier[CREATED_TURN_ID].as_i64(),
                ))
            },
        );
        match extra_turn {
            Some((modifier_index, player_index, player_id, created_turn_id)) => {
                self.state.rule_modifiers.remove(modifier_index);
                // The caller numbers the turn that begins now.
                if let Some(turn_id) = created_turn_id {
                    self.state.rule_modifiers.push(json!({
                        "kind": CREATED_TURN_IN_PROGRESS,
                        "createdTurnId": turn_id,
                        "turnNumber": turn_number + 1,
                    }));
                }
                // The older extra turns of the same turn follow this one.
                for modifier in &mut self.state.rule_modifiers {
                    if value_kind(modifier) == Some(EXTRA_TURN)
                        && modifier["afterTurn"].as_u64() == Some(turn_number)
                    {
                        modifier["afterTurn"] = json!(turn_number + 1);
                    }
                }
                // The player due after the interrupted normal turn: inherited
                // when this turn was itself an extra turn of the chain.
                let resume_index =
                    resume.unwrap_or_else(|| self.next_live_player_index(self.state.active_player));
                let resume_player_id = self.state.players[resume_index].id.clone();
                self.state.rule_modifiers.push(json!({
                    "kind": TURN_ORDER_RESUME,
                    "playerId": resume_player_id,
                    "afterTurn": turn_number + 1,
                }));
                self.state.active_player = player_index;
                self.record_event("extraTurnStartedNext", Some(player_id), None, json!({}));
            }
            None => {
                self.state.active_player = match resume {
                    Some(resume_index) => resume_index,
                    None => self.next_live_player_index(self.state.active_player),
                };
            }
        }
    }

    /// A fresh identity for a created turn: above every identity a pending
    /// extra turn, a turn in progress or a rule bound to one still names.
    pub(super) fn next_created_turn_id(&self) -> i32 {
        self.state
            .rule_modifiers
            .iter()
            .flat_map(|modifier| {
                [
                    modifier[CREATED_TURN_ID].as_i64(),
                    modifier[DURING_CREATED_TURN_ID].as_i64(),
                ]
            })
            .flatten()
            .max()
            .and_then(|id| i32::try_from(id + 1).ok())
            .unwrap_or(1)
    }

    /// The identity a created-turn reference names in this resolution:
    /// the turn the program's extra-turn action recorded under its
    /// binding. `None` when that action created no turn.
    pub(super) fn resolve_created_turn(
        &self,
        reference: &Value,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Option<i64> {
        if !created_turn_reference_supported(reference) {
            return None;
        }
        match bindings.get(reference["binding"].as_str()?) {
            Some(RuntimeBinding::Integer(turn_id)) => Some(i64::from(*turn_id)),
            _ => None,
        }
    }

    /// Whether a rule bound to the created turn `turn_id` applies now: that
    /// turn is the current turn (CR 500.7).
    pub(super) fn created_turn_is_current(&self, turn_id: &Value) -> bool {
        let Some(turn_id) = turn_id.as_i64() else {
            return false;
        };
        let turn_number = u64::from(self.state.turn_number);
        self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some(CREATED_TURN_IN_PROGRESS)
                && modifier[CREATED_TURN_ID].as_i64() == Some(turn_id)
                && modifier["turnNumber"].as_u64() == Some(turn_number)
        })
    }

    /// Whether the created turn `turn_id` is still to come or in progress;
    /// a rule bound to a turn that ended, was skipped or will never be
    /// taken is over.
    pub(super) fn created_turn_remains(&self, turn_id: &Value) -> bool {
        let Some(turn_id) = turn_id.as_i64() else {
            return false;
        };
        self.state.rule_modifiers.iter().any(|modifier| {
            matches!(
                value_kind(modifier),
                Some(EXTRA_TURN | CREATED_TURN_IN_PROGRESS)
            ) && modifier[CREATED_TURN_ID].as_i64() == Some(turn_id)
        })
    }

    /// Removes the resume marker recorded for the turn just completed and
    /// returns the first live player from the recorded one.
    fn take_turn_order_resume(&mut self, turn_number: u64) -> Option<usize> {
        let position = self.state.rule_modifiers.iter().position(|modifier| {
            value_kind(modifier) == Some(TURN_ORDER_RESUME)
                && modifier["afterTurn"].as_u64() == Some(turn_number)
        })?;
        let marker = self.state.rule_modifiers.remove(position);
        let player_id = marker["playerId"].as_str()?;
        let player_index = self
            .state
            .players
            .iter()
            .position(|player| player.id == player_id)?;
        let live_index = self.first_live_player_from(player_index);
        (!self.state.players[live_index].has_lost).then_some(live_index)
    }
}
