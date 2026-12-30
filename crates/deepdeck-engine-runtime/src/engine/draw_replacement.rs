//! Draw replacements that perform a program instead (CR 614.1a, 614.10).
//!
//! `If PLAYER would draw a card [except the first one they draw in each of
//! their draw steps], [instead] that player skips that draw [and PROGRAM]`:
//! the draw does not happen and the instruction program is performed by the
//! replacement's controller, with the drawing player as `that player`. A
//! static ability proposes the `replaceDraw` modifier while its source is on
//! the battlefield; a resolving effect installs the same program as a
//! `createdDrawReplacement` rule modifier through this turn (CR 611.2a).
//!
//! Several applicable replacements are ordered by the drawing player
//! (CR 616.1) through the shared replacement chooser. Once one applies the
//! draw no longer exists, so no other one applies to it. No Oracle text is
//! interpreted here.
use std::cell::{Cell, RefCell};

use super::replacement_pipeline::{ReplacementChoiceOption, ReplacementProposal};
use super::*;

/// A replaced draw performs a new program, which may itself draw. Each
/// replacement applies once to that chain of modified draws (CR 614.5); a
/// nesting deeper than this bound is still stopped as an explicit engine
/// error instead of exhausting the stack.
const MAX_NESTED_DRAW_REPLACEMENTS: usize = 16;

thread_local! {
    static DRAW_REPLACEMENT_DEPTH: Cell<usize> = const { Cell::new(0) };
    /// The replacements whose program is being performed, outermost first.
    static APPLYING_DRAW_REPLACEMENTS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// CR 614.5: a replacement effect gets only one opportunity to affect an
/// event or any modified event that replaces it. While its program runs
/// (`If you would draw a card, draw a card instead`), the draws it performs
/// are that modified event, so the same replacement does not apply to them;
/// another replacement still may (CR 616.1f).
struct ApplyingGuard;

impl ApplyingGuard {
    fn enter(key: String) -> Self {
        APPLYING_DRAW_REPLACEMENTS.with(|applying| applying.borrow_mut().push(key));
        ApplyingGuard
    }
}

impl Drop for ApplyingGuard {
    fn drop(&mut self) {
        APPLYING_DRAW_REPLACEMENTS.with(|applying| {
            applying.borrow_mut().pop();
        });
    }
}

pub(super) fn already_applying(key: &str) -> bool {
    APPLYING_DRAW_REPLACEMENTS.with(|applying| applying.borrow().iter().any(|held| held == key))
}

/// The identity of one replacement across the draws of its own program: its
/// source and its written modifier (ordinals shift when a modifier ends).
pub(super) fn replacement_identity(source_id: &str, modifier: &Value) -> String {
    format!("{source_id}|{modifier}")
}

struct DepthGuard;

impl DepthGuard {
    fn enter() -> Result<Self, EngineError> {
        DRAW_REPLACEMENT_DEPTH.with(|depth| {
            if depth.get() >= MAX_NESTED_DRAW_REPLACEMENTS {
                return Err(EngineError::new(
                    "draw replacements keep replacing the draws they perform",
                ));
            }
            depth.set(depth.get() + 1);
            Ok(DepthGuard)
        })
    }
}

impl Drop for DepthGuard {
    fn drop(&mut self) {
        DRAW_REPLACEMENT_DEPTH.with(|depth| depth.set(depth.get().saturating_sub(1)));
    }
}

fn replacement_program_supported(modifier: &Value) -> bool {
    // `you may ... instead`: an offered replacement (CR 614.1a).
    modifier.get("optional").is_none_or(Value::is_boolean)
        && modifier["exceptFirstInDrawStep"].is_boolean()
        && modifier["effects"]
            .as_array()
            .is_some_and(|effects| effects.iter().all(effect_supported))
}

/// The static `replaceDraw` modifier; `None` for any other modifier kind.
pub(super) fn draw_replacement_modifier_supported(modifier: &Value) -> Option<bool> {
    (value_kind(modifier) == Some("replaceDraw")).then(|| {
        replacement_pipeline::event_player_pattern_supported(&modifier["player"])
            && replacement_program_supported(modifier)
    })
}

/// `installDrawReplacement`: a player pattern read from the creating
/// effect's controller, or one declared target player fixed at creation.
pub(super) fn created_draw_replacement_supported(effect: &Value) -> bool {
    let player_supported = replacement_pipeline::event_player_pattern_supported(&effect["player"])
        || (value_kind(&effect["player"]) == Some("chosenTarget")
            && player_reference_supported(&effect["player"]));
    player_supported
        && replacement_program_supported(effect)
        // `The next time ...`: used up by the one draw it replaces.
        && effect.get("nextTimeOnly").is_none_or(Value::is_boolean)
        && value_kind(&effect["duration"]) == Some("untilEndOfCurrentTurn")
}

/// A replacement that performs an instruction program instead of a player
/// event (a draw, a game loss): shared by every such event family.
#[derive(Clone, Debug)]
pub(super) struct ReplacedDrawProgram {
    /// The replacement's source, with the replacement's controller.
    pub source: CardInstance,
    pub effects: Value,
    /// `you may ... instead`: the controller chooses whether it applies.
    pub optional: bool,
    /// The index of a created `next time` replacement among the rule
    /// modifiers; it ends once it applied (CR 614.1a).
    pub one_shot_modifier: Option<usize>,
    /// [`replacement_identity`] of this replacement (CR 614.5).
    pub identity: String,
}

impl GameEngine {
    /// Installs an effect-created draw replacement for the resolving
    /// object's controller, through this turn. A chosen target player is
    /// fixed now; a pattern keeps the creating controller's perspective.
    pub(super) fn install_created_draw_replacement(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Result<(), EngineError> {
        let mut modifier = json!({
            "kind": "createdDrawReplacement",
            "exceptFirstInDrawStep": effect["exceptFirstInDrawStep"].clone(),
            "effects": effect["effects"].clone(),
            "optional": effect["optional"].as_bool().unwrap_or(false),
            "nextTimeOnly": effect["nextTimeOnly"].as_bool().unwrap_or(false),
            "sourceCardInstanceId": stack_object.card.instance_id.clone(),
            "controllerId": stack_object.controller.clone(),
            "expiresAfterTurn": self.state.turn_number,
        });
        if value_kind(&effect["player"]) == Some("chosenTarget") {
            // CR 608.2b: an illegal target player installs nothing.
            let Some(player_id) = self.resolve_player(&effect["player"], stack_object, bindings)
            else {
                return Ok(());
            };
            modifier["playerId"] = json!(player_id);
        } else {
            modifier["player"] = effect["player"].clone();
        }
        self.state.rule_modifiers.push(modifier);
        Ok(())
    }

    /// CR 614.1a: the draw is the first one `player_id` draws in their own
    /// draw step this turn.
    fn first_draw_of_own_draw_step(&self, player_id: &str) -> bool {
        self.state.step == GameStep::Draw
            && self
                .state
                .players
                .get(self.state.active_player)
                .is_some_and(|active| active.id == player_id)
            && !self.state.events.iter().any(|event| {
                event.turn_number == self.state.turn_number
                    && event.step == GameStep::Draw
                    && event.kind == "cardDrawn"
                    && event.player_id.as_deref() == Some(player_id)
            })
    }

    fn draw_replacement_applies(&self, modifier: &Value, player_id: &str) -> bool {
        !(modifier["exceptFirstInDrawStep"].as_bool() == Some(true)
            && self.first_draw_of_own_draw_step(player_id))
    }

    /// Every program replacement that applies to `player_id`'s next draw, in
    /// proposal order: static modifiers, then created ones.
    fn draw_replacement_proposals(
        &self,
        player_id: &str,
    ) -> Vec<ReplacementProposal<ReplacedDrawProgram>> {
        let mut proposals = Vec::new();
        for (ordinal, (source, modifier)) in
            self.battlefield_static_modifiers().into_iter().enumerate()
        {
            if value_kind(&modifier) != Some("replaceDraw")
                || !self.event_player_reference_matches(&modifier["player"], &source, player_id)
                || !self.draw_replacement_applies(&modifier, player_id)
            {
                continue;
            }
            let identity = replacement_identity(&source.instance_id, &modifier);
            if already_applying(&identity) {
                continue;
            }
            proposals.push(ReplacementProposal {
                id: format!("{}:replaceDraw:{ordinal}", source.instance_id),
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
            if value_kind(modifier) != Some("createdDrawReplacement")
                || modifier["expiresAfterTurn"].as_u64() != Some(u64::from(self.state.turn_number))
                || !self.draw_replacement_applies(modifier, player_id)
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
            let matches = match modifier["playerId"].as_str() {
                Some(fixed) => fixed == player_id,
                None => {
                    self.event_player_reference_matches(&modifier["player"], &source, player_id)
                }
            };
            if !matches {
                continue;
            }
            let identity = replacement_identity(source_id, modifier);
            if already_applying(&identity) {
                continue;
            }
            proposals.push(ReplacementProposal {
                id: format!("{source_id}:createdDrawReplacement:{ordinal}"),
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

    /// The no-chooser draw paths cannot perform a replacement program; a
    /// draw it applies to fails explicitly instead of happening.
    pub(super) fn reject_unchosen_draw_replacement(
        &self,
        player_id: &str,
    ) -> Result<(), EngineError> {
        if self.draw_replacement_proposals(player_id).is_empty() {
            Ok(())
        } else {
            Err(EngineError::new(format!(
                "a draw of {player_id} is replaced by a program on a draw path without a decision provider"
            )))
        }
    }

    /// Replace `player_id`'s next draw with a program when one applies.
    /// Returns whether the draw was replaced. `dredge_available` reports an
    /// optional dredge replacement for the same draw; its order against a
    /// program replacement is not chosen here and fails explicitly.
    pub(super) fn replace_draw_with_program(
        &mut self,
        player_id: &str,
        dredge_available: bool,
        provider: &mut dyn DecisionProvider,
    ) -> Result<bool, EngineError> {
        let proposals = self.draw_replacement_proposals(player_id);
        if proposals.is_empty() {
            return Ok(false);
        }
        if dredge_available {
            return Err(EngineError::new(
                "ordering dredge against a draw replacement program is not supported",
            ));
        }
        let Some(proposal) =
            self.select_program_replacement(proposals, player_id, "drawReplacement", provider)?
        else {
            // Every applicable replacement was offered and declined: the
            // draw happens (CR 614.1a).
            return Ok(false);
        };
        self.record_event(
            "cardDrawReplaced",
            Some(player_id.to_string()),
            None,
            json!({ "replacementSourceId": proposal.source_id }),
        );
        self.perform_replacement_program(&proposal, player_id, "drawReplacement", provider)?;
        Ok(true)
    }

    /// CR 616.1: the affected player chooses which applicable program
    /// replacement applies; an offered one (`you may`) is accepted or
    /// declined by its controller, and a declined one leaves the others.
    /// Once one applies the event no longer exists, so no other one
    /// applies to it. A created `next time` replacement is used up here.
    /// `None` when every proposal was declined.
    pub(super) fn select_program_replacement(
        &mut self,
        mut proposals: Vec<ReplacementProposal<ReplacedDrawProgram>>,
        player_id: &str,
        request: &str,
        provider: &mut dyn DecisionProvider,
    ) -> Result<Option<ReplacementProposal<ReplacedDrawProgram>>, EngineError> {
        let proposal = loop {
            if proposals.is_empty() {
                return Ok(None);
            }
            let chosen = if proposals.len() == 1 {
                0
            } else {
                let options = proposals
                    .iter()
                    .map(|proposal| ReplacementChoiceOption {
                        id: &proposal.id,
                        source_id: &proposal.source_id,
                        source_name: &proposal.source_name,
                        outcomes: None,
                    })
                    .collect::<Vec<_>>();
                let id =
                    self.choose_replacement(player_id, request, request, 0, &options, provider)?;
                proposals
                    .iter()
                    .position(|proposal| proposal.id == id)
                    .ok_or_else(|| EngineError::new("program replacement choice has no proposal"))?
            };
            let proposal = proposals.remove(chosen);
            if !proposal.program.optional
                || self.accept_optional_replacement(
                    &proposal.program.source.controller,
                    request,
                    &ReplacementChoiceOption {
                        id: &proposal.id,
                        source_id: &proposal.source_id,
                        source_name: &proposal.source_name,
                        outcomes: None,
                    },
                    provider,
                )?
            {
                break proposal;
            }
        };
        // A `next time` replacement is used up by the event it replaces.
        if let Some(ordinal) = proposal.program.one_shot_modifier
            && ordinal < self.state.rule_modifiers.len()
        {
            self.state.rule_modifiers.remove(ordinal);
        }
        Ok(Some(proposal))
    }

    /// Performs the program of an applied replacement: its controller
    /// performs it, with the affected player as `that player` (CR 614.1a).
    /// Nothing is put on the stack (CR 614.1a, 115.1).
    pub(super) fn perform_replacement_program(
        &mut self,
        proposal: &ReplacementProposal<ReplacedDrawProgram>,
        player_id: &str,
        request: &str,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let program = &proposal.program;
        let stack_object = StackObject {
            id: format!("{request}:{}", proposal.id),
            controller: program.source.controller.clone(),
            card: program.source.clone(),
            cant_be_countered: false,
            exile_on_leave_stack: false,
            ability_kind: Some("replacementEffect".to_string()),
            ability_rule: None,
            decisions: BTreeMap::from([(
                "triggeringPlayerId".to_string(),
                Value::String(player_id.to_string()),
            )]),
            targets: BTreeMap::new(),
        };
        let _depth = DepthGuard::enter()?;
        let _applying = ApplyingGuard::enter(program.identity.clone());
        let mut bindings = BTreeMap::new();
        let mut decisions = stack_object.decisions.clone();
        self.execute_effects(
            &program.effects,
            &stack_object,
            &mut bindings,
            &mut decisions,
            provider,
        )
    }
}

#[cfg(test)]
#[path = "draw_replacement_tests.rs"]
mod tests;
