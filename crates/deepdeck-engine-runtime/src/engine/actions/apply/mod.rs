//! Applying a chosen priority action.

mod card_activations;
mod land;
mod permanent_activations;
mod spell;

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn apply_priority_action_inner(
        &mut self,
        action: &LegalAction,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let player_index = self.player_index(&action.player_id)?;
        match action.kind {
            ActionKind::PlayLand => {
                self.apply_play_land(action, provider, player_index)?;
            }
            ActionKind::CastSpell => {
                self.apply_cast_spell(action, provider, player_index)?;
            }
            ActionKind::ActivateAbility => {
                self.apply_activate_ability(action, provider, player_index)?;
            }
            _ => {
                return Err(EngineError::new(
                    "non-priority action passed to priority action executor",
                ));
            }
        }
        self.publish_life_payments();
        self.check_quantity_failure()
    }

    /// Applies an ability activation or special action, dispatched by its decisions.
    fn apply_activate_ability(
        &mut self,
        action: &LegalAction,
        provider: &mut dyn DecisionProvider,
        player_index: usize,
    ) -> Result<(), EngineError> {
        if action
            .decisions
            .get("companionToHand")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return self.apply_companion_to_hand(action, player_index, Some(&mut *provider));
        }
        if Self::is_planar_die_action(action) {
            return self.apply_planar_die_action(action, player_index, Some(&mut *provider));
        }
        if action
            .decisions
            .get("lifeForMana")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return self.apply_life_for_mana(action, provider, player_index);
        }
        if action
            .decisions
            .get("foretell")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return self.apply_foretell(action, provider, player_index);
        }
        if action
            .decisions
            .get("suspend")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return self.apply_suspend(action, provider, player_index);
        }
        if action
            .decisions
            .get("plot")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return self.apply_plot(action, provider, player_index);
        }
        if let Some(door_index) = action
            .decisions
            .get("roomUnlockDoor")
            .and_then(Value::as_u64)
            .and_then(|index| usize::try_from(index).ok())
        {
            return self.apply_room_door_unlock(action, provider, player_index, door_index);
        }
        if action
            .decisions
            .get("offBattlefieldActivation")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return self.apply_off_battlefield_activation(action, provider, player_index);
        }
        if action
            .decisions
            .get("splinterTwin")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return self.apply_splinter_twin_activation(action, provider);
        }
        if action
            .decisions
            .get("turnFaceUp")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return self.apply_turn_face_up(action, provider, player_index);
        }
        if action
            .decisions
            .get("cycling")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return self.apply_cycling(action, provider, player_index);
        }
        let typed_cycling_kind = ["basicLandcycling", "typecycling"]
            .into_iter()
            .find(|kind| {
                action
                    .decisions
                    .get(*kind)
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            });
        if let Some(typed_cycling_kind) = typed_cycling_kind {
            return self.apply_typed_cycling(action, provider, player_index, typed_cycling_kind);
        }
        if action
            .decisions
            .get("equip")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return self.apply_equip(action, provider, player_index);
        }
        if action
            .decisions
            .get("manaAbility")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            self.apply_mana_ability_action(player_index, action, provider)?;
            self.check_state_based_actions_with_provider(Some(provider))?;
            return Ok(());
        }
        self.apply_permanent_activated_ability(action, provider, player_index)?;
        Ok(())
    }
}
