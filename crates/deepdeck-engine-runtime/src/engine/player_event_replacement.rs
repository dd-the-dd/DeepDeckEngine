//! Player events replaced by a program (CR 614.1a): `If PLAYER would lose
//! the game, instead PROGRAM`.
//!
//! A static ability proposes the `replacePlayerEvent` modifier while its
//! source is on the battlefield; a resolving effect installs the same
//! program as a `createdPlayerEventReplacement` rule modifier through this
//! turn (CR 611.2a), possibly used up by the next such event (`the next time
//! you would lose the game this turn`). The event does not happen; the
//! replacement's controller performs the program with the affected player
//! as `that player`. Several applicable replacements are ordered by the
//! affected player (CR 616.1) through the shared program-replacement
//! chooser of `draw_replacement.rs`. No Oracle text is interpreted here.
//!
//! Replaced events:
//!
//! ```text
//! loseGame   CR 104.3: a state-based loss (CR 704.5a-c, 704.6c) or an
//!            effect stating that the player loses the game. A player who
//!            can't lose the game (CR 104.3e) has no loss to replace.
//! beginTurn  CR 500.11, 614.10: a turn the player is due to take is
//!            skipped. The program is the first thing that happens in the
//!            next turn actually taken (CR 614.10b), so `extra_turn.rs`
//!            performs it once that turn is known.
//! ```
use super::draw_replacement::{ReplacedDrawProgram, already_applying, replacement_identity};
use super::replacement_pipeline::{ReplacementProposal, RequiredReplacementChoiceProvider};
use super::*;

const STATIC_KIND: &str = "replacePlayerEvent";
const CREATED_KIND: &str = "createdPlayerEventReplacement";

/// The decision family of these replacements.
const REQUEST: &str = "playerEventReplacement";

/// The program a player performs for a turn they skipped, once the next
/// turn is known.
pub(super) struct SkippedTurnProgram {
    proposal: ReplacementProposal<ReplacedDrawProgram>,
    player_id: String,
}

/// The player events this module replaces.
const REPLACEABLE_EVENTS: &[&str] = &["loseGame", "beginTurn"];

fn replaced_event_supported(event: &Value) -> bool {
    value_kind(event).is_some_and(|kind| REPLACEABLE_EVENTS.contains(&kind))
}

fn replacement_program_supported(modifier: &Value) -> bool {
    replaced_event_supported(&modifier["event"])
        && modifier.get("optional").is_none_or(Value::is_boolean)
        && modifier["effects"]
            .as_array()
            .is_some_and(|effects| !effects.is_empty() && effects.iter().all(effect_supported))
}

/// The static `replacePlayerEvent` modifier; `None` for any other kind.
pub(super) fn player_event_replacement_modifier_supported(modifier: &Value) -> Option<bool> {
    (value_kind(modifier) == Some(STATIC_KIND)).then(|| {
        replacement_pipeline::event_player_pattern_supported(&modifier["player"])
            && replacement_program_supported(modifier)
    })
}

/// `installPlayerEventReplacement`: the created replacement, read from the
/// creating effect's controller, through this turn.
pub(super) fn created_player_event_replacement_supported(effect: &Value) -> bool {
    replacement_pipeline::event_player_pattern_supported(&effect["player"])
        && replacement_program_supported(effect)
        && effect.get("nextTimeOnly").is_none_or(Value::is_boolean)
        && value_kind(&effect["duration"]) == Some("untilEndOfCurrentTurn")
}

impl GameEngine {
    /// Installs an effect-created player-event replacement for the
    /// resolving object's controller, through this turn (CR 611.2a).
    pub(super) fn install_created_player_event_replacement(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
    ) {
        self.state.rule_modifiers.push(json!({
            "kind": CREATED_KIND,
            "event": effect["event"].clone(),
            "player": effect["player"].clone(),
            "effects": effect["effects"].clone(),
            "optional": effect["optional"].as_bool().unwrap_or(false),
            "nextTimeOnly": effect["nextTimeOnly"].as_bool().unwrap_or(false),
            "sourceCardInstanceId": stack_object.card.instance_id.clone(),
            "controllerId": stack_object.controller.clone(),
            "expiresAfterTurn": self.state.turn_number,
        }));
    }

    /// Every program replacement of `event` that applies to `player_id`, in
    /// proposal order: static modifiers, then created ones.
    fn player_event_replacement_proposals(
        &self,
        event: &str,
        player_id: &str,
    ) -> Vec<ReplacementProposal<ReplacedDrawProgram>> {
        let mut proposals = Vec::new();
        for (ordinal, (source, modifier)) in
            self.battlefield_static_modifiers().into_iter().enumerate()
        {
            if value_kind(&modifier) != Some(STATIC_KIND)
                || value_kind(&modifier["event"]) != Some(event)
                || !self.event_player_reference_matches(&modifier["player"], &source, player_id)
            {
                continue;
            }
            let identity = replacement_identity(&source.instance_id, &modifier);
            if already_applying(&identity) {
                continue;
            }
            proposals.push(ReplacementProposal {
                id: format!("{}:{STATIC_KIND}:{ordinal}", source.instance_id),
                source_id: source.instance_id.clone(),
                source_name: source.definition.name.clone(),
                program: ReplacedDrawProgram {
                    source,
                    effects: modifier["effects"].clone(),
                    optional: modifier["optional"].as_bool() == Some(true),
                    one_shot_modifier: None,
                    identity,
                },
            });
        }
        for (ordinal, modifier) in self.state.rule_modifiers.iter().enumerate() {
            if value_kind(modifier) != Some(CREATED_KIND)
                || value_kind(&modifier["event"]) != Some(event)
                || modifier["expiresAfterTurn"].as_u64() != Some(u64::from(self.state.turn_number))
            {
                continue;
            }
            let (Some(source_id), Some(controller_id)) = (
                modifier["sourceCardInstanceId"].as_str(),
                modifier["controllerId"].as_str(),
            ) else {
                continue;
            };
            // CR 611.2c: the creating effect's controller, whatever became of
            // its source since; the source's last known card carries it.
            let Some(source) = self
                .permanent_position(source_id)
                .map(|(player, index)| &self.state.players[player].battlefield[index])
                .or_else(|| self.card_outside_battlefield(source_id))
            else {
                continue;
            };
            let mut source = source.clone();
            source.controller = controller_id.to_string();
            if !self.event_player_reference_matches(&modifier["player"], &source, player_id) {
                continue;
            }
            let identity = replacement_identity(source_id, modifier);
            if already_applying(&identity) {
                continue;
            }
            proposals.push(ReplacementProposal {
                id: format!("{source_id}:{CREATED_KIND}:{ordinal}"),
                source_id: source_id.to_string(),
                source_name: source.definition.name.clone(),
                program: ReplacedDrawProgram {
                    source,
                    effects: modifier["effects"].clone(),
                    optional: modifier["optional"].as_bool() == Some(true),
                    one_shot_modifier: (modifier["nextTimeOnly"].as_bool() == Some(true))
                        .then_some(ordinal),
                    identity,
                },
            });
        }
        proposals
    }

    /// Replaces `player_id`'s `event` with a program when one applies.
    /// Returns whether the event was replaced.
    pub(super) fn replace_player_event(
        &mut self,
        event: &str,
        player_id: &str,
        provider: &mut dyn DecisionProvider,
    ) -> Result<bool, EngineError> {
        let proposals = self.player_event_replacement_proposals(event, player_id);
        let Some(proposal) =
            self.select_player_event_replacement(event, player_id, proposals, provider)?
        else {
            return Ok(false);
        };
        self.perform_replacement_program(&proposal, player_id, REQUEST, provider)?;
        Ok(true)
    }

    /// Chooses which of `proposals` replaces `player_id`'s `event` and
    /// records it; `None` when none applies or every one was declined, so
    /// that the event happens. The caller performs the program.
    fn select_player_event_replacement(
        &mut self,
        event: &str,
        player_id: &str,
        proposals: Vec<ReplacementProposal<ReplacedDrawProgram>>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<Option<ReplacementProposal<ReplacedDrawProgram>>, EngineError> {
        if proposals.is_empty() {
            return Ok(None);
        }
        let Some(proposal) =
            self.select_program_replacement(proposals, player_id, REQUEST, provider)?
        else {
            return Ok(None);
        };
        self.record_event(
            "playerEventReplaced",
            Some(player_id.to_string()),
            None,
            json!({ "event": event, "replacementSourceId": proposal.source_id }),
        );
        Ok(Some(proposal))
    }

    /// CR 614.10: the replacement by which `player_id` skips the turn they
    /// are due to take, if one applies and is accepted. `used` holds the
    /// situations in which one was already used since the last turn ended:
    /// skipping again from the same situation would only repeat it, and a
    /// player can't choose to continue such a loop forever (CR 732.5), so
    /// that replacement is not offered again there.
    pub(super) fn select_skipped_turn_replacement(
        &mut self,
        player_id: &str,
        used: &mut BTreeSet<String>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<Option<SkippedTurnProgram>, EngineError> {
        let mut proposals = self.player_event_replacement_proposals("beginTurn", player_id);
        if proposals.is_empty() {
            return Ok(None);
        }
        // The turns still to come are all written in the rule modifiers.
        let to_come = Value::Array(self.state.rule_modifiers.clone()).to_string();
        let situation = |id: &str| format!("{player_id}|{id}|{to_come}");
        proposals.retain(|proposal| !used.contains(&situation(&proposal.id)));
        let selected =
            self.select_player_event_replacement("beginTurn", player_id, proposals, provider)?;
        Ok(selected.map(|proposal| {
            used.insert(situation(&proposal.id));
            SkippedTurnProgram {
                proposal,
                player_id: player_id.to_string(),
            }
        }))
    }

    /// CR 614.10b: the program that follows a skipped turn, performed as
    /// the first thing of the next turn actually taken.
    pub(super) fn perform_skipped_turn_program(
        &mut self,
        skipped: &SkippedTurnProgram,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        self.perform_replacement_program(&skipped.proposal, &skipped.player_id, REQUEST, provider)
    }

    /// Whether some replacement could apply to the game loss of a player.
    pub(super) fn game_loss_may_be_replaced(&self, losers: &[String]) -> bool {
        losers.iter().any(|player_id| {
            !self
                .player_event_replacement_proposals("loseGame", player_id)
                .is_empty()
        })
    }

    /// CR 104.3, 614.1a: the players among `losers` whose game loss no
    /// replacement replaced, in turn order (CR 101.4: each loss is replaced
    /// one player at a time). A player who can't lose the game (CR 104.3e,
    /// `cantLoseGame`) is kept as is: no loss happens for a replacement to
    /// replace, and the elimination itself ignores that player.
    pub(super) fn replace_game_losses(
        &mut self,
        losers: Vec<String>,
        provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<Vec<String>, EngineError> {
        let mut provider = RequiredReplacementChoiceProvider(provider);
        let mut remaining = Vec::new();
        for player_id in losers {
            if self.player_has_battlefield_static_modifier(&player_id, "cantLoseGame")
                || !self
                    .state
                    .players
                    .iter()
                    .any(|player| player.id == player_id && !player.has_lost)
            {
                remaining.push(player_id);
                continue;
            }
            if !self.replace_player_event("loseGame", &player_id, &mut provider)? {
                remaining.push(player_id);
            }
        }
        Ok(remaining)
    }
}

#[cfg(test)]
#[path = "player_event_replacement_tests.rs"]
mod tests;
