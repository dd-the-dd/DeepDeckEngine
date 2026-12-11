//! `End the turn` (CR 723.1): a turn-structure action of a resolving spell
//! or ability.
//!
//! - CR 723.1a: the resolving spell is exiled when it finishes resolving
//!   (the shared `exileResolvingSpell` record); an ability simply ceases.
//! - CR 723.1b: every other object on the stack is exiled now. A copy of a
//!   spell and an ability cease to exist.
//! - CR 723.1c-e: combat ends, the turn skips to its cleanup step. The turn
//!   runner's forced-turn finisher owns that boundary; the priority window
//!   stops granting priority once the end is requested.

use super::super::*;

impl GameEngine {
    /// Exile every spell on the stack that is a card (copies and abilities
    /// cease to exist), recording `event` with `reason` for each one.
    pub(in crate::engine) fn exile_stack_for_turn_end(
        &mut self,
        event: &str,
        reason: &str,
    ) -> Result<(), EngineError> {
        let abandoned_stack = std::mem::take(&mut self.state.stack);
        for object in abandoned_stack {
            if !stack_object_is_spell(&object) || is_spell_copy(&object.card) {
                continue;
            }
            let owner_index = self.player_index(&object.card.owner)?;
            let card_id = object.card.instance_id.clone();
            let movement_source = self.detached_spell_movement_source(&object)?;
            let mut card = object.card;
            self.commit_card_zone_transition(
                &mut card,
                &movement_source,
                &card_zone_transition::ObjectZone::Exile,
                card_zone_transition::ObjectTransitionReason::Move,
            )?;
            self.state.players[owner_index].exile.push(card);
            self.record_event(
                event,
                Some(self.state.players[owner_index].id.clone()),
                Some(card_id),
                json!({ "reason": reason }),
            );
        }
        Ok(())
    }

    /// The `endTurn` effect of `stack_object` (CR 723.1).
    pub(in crate::engine) fn end_the_turn(
        &mut self,
        stack_object: &StackObject,
    ) -> Result<(), EngineError> {
        if stack_object_is_spell(stack_object) && !is_spell_copy(&stack_object.card) {
            self.state.rule_modifiers.push(json!({
                "kind": "exileResolvingSpell",
                "cardInstanceId": stack_object.card.instance_id,
            }));
        }
        self.exile_stack_for_turn_end("stackObjectExiledByTurnEnd", "endTurnEffect")?;
        self.clear_combat_state();
        self.force_end_turn = true;
        self.turn_ended_by_effect = true;
        self.record_event(
            "turnEndRequested",
            self.state
                .players
                .get(self.state.active_player)
                .map(|player| player.id.clone()),
            Some(stack_object.card.instance_id.clone()),
            json!({ "reason": "endTurnEffect" }),
        );
        Ok(())
    }
}
