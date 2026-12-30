//! Simultaneous triggered abilities go on the stack in APNAP order, each
//! player putting theirs in the order they choose (CR 603.3b).
//!
//! A trigger is put on the stack as it is collected, before its targets are
//! chosen. Before the next player receives priority, and before targets are
//! chosen, the triggered abilities put on the stack since the last ordering
//! (the top of the stack) are regrouped: the active player's at the bottom,
//! then each other player's in turn order (CR 101.4). A player with two or
//! more different ones chooses, one at a time, the one that resolves first.
//! The first option keeps the order in which they were collected. Instances
//! of one ability of one source, or of one ability triggered by one event,
//! are interchangeable: they keep that order without a decision.

use super::super::*;

/// Marks a triggered stack object whose place on the stack is settled.
const ORDER_SETTLED: &str = "triggerOrderSettled";

fn awaits_ordering(object: &StackObject) -> bool {
    object.ability_kind.as_deref() == Some("triggeredAbility")
        && object.decisions.get(ORDER_SETTLED) != Some(&Value::Bool(true))
}

/// Whether two triggered abilities are interchangeable: the same ability,
/// either of one source (triggered by several events) or triggered by one
/// event (on several objects).
fn interchangeable(left: &StackObject, right: &StackObject) -> bool {
    left.ability_rule == right.ability_rule
        && (left.card.instance_id == right.card.instance_id || left.decisions == right.decisions)
}

/// A short description of a triggered ability: its source and what it does.
fn trigger_label(object: &StackObject) -> String {
    let effects = object
        .ability_rule
        .as_ref()
        .and_then(|rule| rule["effects"].as_array())
        .map(|effects| {
            effects
                .iter()
                .filter_map(value_kind)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    if effects.is_empty() {
        object.card.definition.name.clone()
    } else {
        format!("{}: {effects}", object.card.definition.name)
    }
}

impl GameEngine {
    /// CR 603.3b: settles the order of the triggered abilities put on the
    /// stack since the last ordering.
    pub(in crate::engine) fn order_simultaneous_triggers(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        // Life paid while something resolved.
        self.publish_life_payments();
        self.check_quantity_failure()?;
        let start = self
            .state
            .stack
            .iter()
            .rposition(|object| !awaits_ordering(object))
            .map_or(0, |index| index + 1);
        if start == self.state.stack.len() {
            return Ok(());
        }
        // (they stay on the stack while their players are asked: a player sees what it puts in order)
        let pending = self.state.stack[start..].to_vec();
        let player_count = self.state.players.len().max(1);
        let apnap = (0..player_count)
            .map(|offset| {
                self.state.players[(self.state.active_player + offset) % player_count]
                    .id
                    .clone()
            })
            .collect::<Vec<_>>();
        let mut ordered = Vec::with_capacity(pending.len());
        for player_id in &apnap {
            let group = pending
                .iter()
                .filter(|object| &object.controller == player_id)
                .cloned()
                .collect::<Vec<_>>();
            ordered.extend(self.choose_trigger_order(player_id, group, provider)?);
        }
        // A controller that is not a game player keeps its collected place.
        ordered.extend(
            pending
                .into_iter()
                .filter(|object| !apnap.contains(&object.controller)),
        );
        for object in &mut ordered {
            object
                .decisions
                .insert(ORDER_SETTLED.to_string(), Value::Bool(true));
        }
        self.state.stack.truncate(start);
        self.state.stack.extend(ordered);
        Ok(())
    }

    /// One player's triggered abilities, bottom of the stack first, in the
    /// order the player chooses: it picks the one that resolves first, then
    /// the next, until one remains.
    fn choose_trigger_order(
        &mut self,
        player_id: &str,
        group: Vec<StackObject>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<Vec<StackObject>, EngineError> {
        // Top of the stack first: the collected order is the first option.
        let mut remaining = group.into_iter().rev().collect::<Vec<_>>();
        let mut resolve_first = Vec::with_capacity(remaining.len());
        while remaining.len() > 1
            && remaining
                .iter()
                .any(|object| !interchangeable(object, &remaining[0]))
        {
            let decision_id = format!("triggerOrder:{}", remaining[0].id);
            // An option's answer is its place among the remaining abilities,
            // not a stack id: a repeated loop iteration makes the same choice
            // (`priority::loop_protocol`).
            let options = remaining
                .iter()
                .enumerate()
                .map(|(position, object)| LegalAction {
                    id: format!("triggerOrder:{}", object.id),
                    kind: ActionKind::ChooseResolution,
                    player_id: player_id.to_string(),
                    label: format!("Resolve first: {}", trigger_label(object)),
                    card_instance_id: Some(object.card.instance_id.clone()),
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::from([(decision_id.clone(), Value::from(position))]),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                })
                .collect::<Vec<_>>();
            let request = EngineDecisionRequest {
                decided_by_player_id: None,
                id: decision_id.clone(),
                kind: DecisionKind::ResolutionChoice,
                player_id: player_id.to_string(),
                source_card: Some(remaining[0].card.clone()),
                source_card_instance_id: Some(remaining[0].card.instance_id.clone()),
                choice: Some(DecisionChoice::OptionSelection {
                    decision_id,
                    options: options.iter().map(|option| option.label.clone()).collect(),
                    prompt: "Order your triggered abilities: choose the one that resolves first."
                        .to_string(),
                }),
                options,
            };
            let chosen = self.choose_action(provider, request)?;
            let index = remaining
                .iter()
                .position(|object| chosen.id == format!("triggerOrder:{}", object.id))
                .ok_or_else(|| EngineError::new("trigger order choice names no trigger"))?;
            let object = remaining.remove(index);
            self.record_event(
                "triggerOrderChosen",
                Some(player_id.to_string()),
                Some(object.card.instance_id.clone()),
                json!({ "stackId": object.id }),
            );
            resolve_first.push(object);
        }
        resolve_first.extend(remaining);
        // The stack's last object resolves first.
        resolve_first.reverse();
        Ok(resolve_first)
    }
}
