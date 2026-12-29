//! Passing until the stack has resolved (CR 732.2a): one answer for the
//! priorities a player would pass one after the other.
//!
//! A player with priority may say that it passes until the objects on the
//! stack have resolved. Nothing is skipped but the question: each object
//! resolves by the ordinary rules, state-based actions and triggers included,
//! and every other player still receives priority before each of them and
//! answers for itself. The player is asked again as soon as something is not
//! what it said it passes on:
//!
//! * any player does anything but pass;
//! * the next object is of a kind it has not passed on: another card,
//!   controller or ability, or another target;
//! * the stack is empty.
//!
//! Its choices while an object resolves (a scry, a target) are always asked.

use super::super::*;

/// Marks the pass option that stands for every priority until the stack is empty.
const UNTIL_STACK_RESOLVES: &str = "passUntilStackResolves";
/// Objects that may resolve on one answer: triggers that keep making more of
/// themselves give the decision back.
const MAX_STANDING_RESOLUTIONS: usize = 4096;

/// What a pass lets resolve: what the object is, and what it aims at.
fn top_kind(state: &GameState) -> Option<String> {
    let object = state.stack.last()?;
    Some(kind_of(object))
}

fn kind_of(object: &StackObject) -> String {
    let rule = object.ability_rule.as_ref().map(Value::to_string);
    format!(
        "{}|{}|{}|{}|{:?}",
        object.controller,
        object.card.definition.id,
        object.ability_kind.as_deref().unwrap_or_default(),
        rule.unwrap_or_default(),
        object.targets,
    )
}

pub(super) fn is_standing_pass(action: &LegalAction) -> bool {
    action.kind == ActionKind::PassPriority && action.decisions.contains_key(UNTIL_STACK_RESOLVES)
}

/// The players that pass until the stack has resolved, in one priority window.
#[derive(Default)]
pub(super) struct StackPasses {
    /// Per player that said so, the kinds of objects it passes on.
    standing: BTreeMap<usize, BTreeSet<String>>,
    /// Per player, the kinds it has passed on in this window.
    passed: BTreeMap<usize, BTreeSet<String>>,
    /// What resolved since the first of them said so: name, and how many.
    resolved: Vec<(String, usize)>,
    resolutions: usize,
    player_id: Option<String>,
}

impl StackPasses {
    pub(super) fn active(&self) -> bool {
        !self.standing.is_empty()
    }

    pub(super) fn start(&mut self, state: &GameState, player_index: usize) {
        if !self.active() {
            self.resolutions = 0;
            self.player_id = Some(state.players[player_index].id.clone());
        }
        let mut kinds = self.passed.get(&player_index).cloned().unwrap_or_default();
        kinds.extend(state.stack.iter().map(kind_of));
        self.standing.insert(player_index, kinds);
    }

    /// Whether the player already said it passes here. If it did not mean
    /// this object, it is asked from now on.
    pub(super) fn answers(&mut self, state: &GameState, player_index: usize) -> bool {
        let Some(kinds) = self.standing.get(&player_index) else {
            return false;
        };
        if self.resolutions < MAX_STANDING_RESOLUTIONS
            && top_kind(state).is_some_and(|kind| kinds.contains(&kind))
        {
            return true;
        }
        self.standing.remove(&player_index);
        false
    }

    pub(super) fn note_pass(&mut self, state: &GameState, player_index: usize) {
        if let Some(kind) = top_kind(state) {
            self.passed.entry(player_index).or_default().insert(kind);
        }
    }

    pub(super) fn note_resolution(&mut self, state: &GameState) {
        if !self.active() {
            return;
        }
        let Some(object) = state.stack.last() else {
            return;
        };
        self.resolutions += 1;
        let name = &object.card.definition.name;
        match self.resolved.iter_mut().find(|(known, _)| known == name) {
            Some((_, count)) => *count += 1,
            None => self.resolved.push((name.clone(), 1)),
        }
    }

    /// Someone acted: what the players said no longer holds.
    pub(super) fn end(&mut self) {
        self.standing.clear();
    }
}

impl GameEngine {
    /// The option to pass until the stack has resolved; none for a single object.
    pub(super) fn standing_pass_action(&self, player_index: usize) -> Option<LegalAction> {
        let objects = self.state.stack.len();
        if objects < 2 {
            return None;
        }
        let mut action = self.pass_priority_action(player_index);
        action.id = format!("{}:stack", action.id);
        action.label = format!("Pass until the stack has resolved (x{objects})");
        action
            .decisions
            .insert(UNTIL_STACK_RESOLVES.to_string(), Value::Bool(true));
        action
            .decisions
            .insert("stackObjects".to_string(), Value::from(objects));
        Some(action)
    }

    /// Tells what resolved on one answer, once nobody stands by it any more.
    pub(super) fn flush_stack_passes(&mut self, passes: &mut StackPasses) {
        if passes.active() || passes.resolved.is_empty() {
            return;
        }
        let resolved = std::mem::take(&mut passes.resolved);
        let objects = resolved.iter().map(|(_, count)| count).sum::<usize>();
        if objects < 2 {
            return;
        }
        let kinds = resolved
            .into_iter()
            .map(|(name, count)| json!({ "name": name, "count": count }))
            .collect::<Vec<_>>();
        self.record_event(
            "stackResolvedTogether",
            passes.player_id.take(),
            None,
            json!({ "objects": objects, "kinds": kinds }),
        );
    }
}
