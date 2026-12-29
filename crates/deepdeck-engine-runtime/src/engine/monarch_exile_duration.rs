//! `exile PERMANENT until an opponent becomes the monarch` (CR 610.3, 724.1).
//!
//! ```text
//! { kind: exilePermanent, permanent,
//!   until: { kind: opponentBecomesMonarch, player: controllerOf(self) } }
//! ```
//!
//! The duration names an event, not the source: the source leaving the
//! battlefield does not end it. The event ends every exile whose controller
//! is an opponent of the new monarch, and the shared linked-return wave puts
//! those cards back under their owners' control (CR 610.3c). An opponent who
//! already is the monarch ends nothing; one who became it after the ability
//! was put on the stack prevents the exile (CR 610.3a).
use super::*;

/// The record of one running duration, next to the CR 607.2a link the exile
/// writes when a linked reader asks for it.
const DURATION_RECORD: &str = "exiledUntilOpponentBecomesMonarch";

/// Whether `until` is this duration, for the ability's controller.
pub(super) fn until_opponent_becomes_monarch(until: &Value) -> bool {
    value_kind(until) == Some("opponentBecomesMonarch")
        && value_kind(&until["player"]) == Some("controllerOf")
        && matches!(
            value_kind(&until["player"]["object"]),
            Some("self" | "abilitySource")
        )
}

impl GameEngine {
    /// Whether an opponent of the resolving object's controller became the
    /// monarch after that object was put on the stack. Without a recorded
    /// placement (a program run outside the stack) nothing precedes it.
    pub(super) fn opponent_became_monarch_since_stacked(&self, stack_object: &StackObject) -> bool {
        let Some(placed) = self.state.events.iter().position(|event| {
            event.kind != "becameMonarch"
                && event.detail["stackId"].as_str() == Some(stack_object.id.as_str())
        }) else {
            return false;
        };
        self.state.events[placed..].iter().any(|event| {
            event.kind == "becameMonarch"
                && event
                    .player_id
                    .as_deref()
                    .is_some_and(|player_id| player_id != stack_object.controller)
        })
    }

    /// Records the duration of one object this instruction just exiled. A
    /// token has left exile by the time the duration ends (CR 111.7).
    pub(super) fn register_exile_until_opponent_monarch(
        &mut self,
        stack_object: &StackObject,
        exiled_id: &str,
        last_known_definition: &CardDefinition,
    ) -> Result<(), EngineError> {
        let card = self
            .state
            .players
            .iter()
            .flat_map(|player| player.exile.iter())
            .find(|card| card.instance_id == exiled_id)
            .ok_or_else(|| EngineError::new("an `until` exile requires the object in exile"))?;
        let identity = object_identity::object_identity_of(card)?.zone_identity;
        self.register_linked_exiled_permanent(
            &stack_object.card,
            exiled_id,
            false,
            last_known_definition,
        )?;
        self.state.rule_modifiers.push(json!({
            "kind": DURATION_RECORD,
            "controllerId": stack_object.controller,
            "sourceCardInstanceId": stack_object.card.instance_id,
            "cardInstanceId": exiled_id,
            "exileIdentity": identity,
        }));
        Ok(())
    }

    /// `player_id` became the monarch: every duration of an opponent of
    /// theirs ends. The cards return in one wave before the next priority.
    pub(super) fn queue_exiles_ended_by_new_monarch(&mut self, player_id: &str) {
        let mut ended = Vec::new();
        self.state.rule_modifiers.retain(|modifier| {
            let ends = value_kind(modifier) == Some(DURATION_RECORD)
                && modifier["controllerId"]
                    .as_str()
                    .is_some_and(|controller| controller != player_id);
            if ends
                && let (Some(card_id), Some(identity)) = (
                    modifier["cardInstanceId"].as_str(),
                    modifier["exileIdentity"].as_str(),
                )
            {
                ended.push((card_id.to_string(), identity.to_string()));
            }
            !ends
        });
        self.queue_exiled_object_returns(ended);
    }
}
