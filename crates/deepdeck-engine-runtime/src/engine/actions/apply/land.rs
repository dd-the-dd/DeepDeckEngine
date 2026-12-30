//! Applying a land play.

use super::super::super::*;

impl GameEngine {
    /// Plays a land card.
    pub(super) fn apply_play_land(
        &mut self,
        action: &LegalAction,
        provider: &mut dyn DecisionProvider,
        player_index: usize,
    ) -> Result<(), EngineError> {
        let instance_id = action
            .card_instance_id
            .as_deref()
            .ok_or_else(|| EngineError::new("land action has no source card"))?;
        let source_zone = action
            .decisions
            .get("castSourceZone")
            .and_then(Value::as_str)
            .unwrap_or("hand");
        if self
            .battlefield_entry_admission_for_id(instance_id, source_zone)
            .is_prohibited()
        {
            return Err(EngineError::new(
                "the land card cannot enter the battlefield from its source zone",
            ));
        }
        let (mut card, movement_source) = self.take_action_source_card(player_index, action)?;
        card_zone_transition::reset_movement_card(&mut card, &movement_source)?;
        if let Some(face_index) = action
            .decisions
            .get("splitFaceIndex")
            .and_then(Value::as_u64)
            .and_then(|value| usize::try_from(value).ok())
            && !apply_split_face(&mut card, face_index)
        {
            return Err(EngineError::new("modal land face is no longer available"));
        }
        card.controller = action.player_id.clone();
        let used_after_play = i32::try_from(
            self.state
                .events
                .iter()
                .filter(|event| {
                    event.turn_number == self.state.turn_number
                        && event.kind == "landPlayed"
                        && event.player_id.as_deref() == Some(action.player_id.as_str())
                })
                .count(),
        )
        .unwrap_or(i32::MAX)
        .saturating_add(1);
        self.state.players[player_index].land_plays_remaining = 1_i32
            .saturating_add(self.additional_land_play_count(&action.player_id))
            .saturating_sub(used_after_play)
            .max(0);
        self.apply_enter_replacements_allowing_replaced_entry(&mut card, provider)?;
        if card.flags.remove("enterGraveyardInstead").unwrap_or(false) {
            let card_id = card.instance_id.clone();
            // Only a land that does not enter goes to a graveyard: its owner
            // orders the replacements of that move here (CR 616.1), and an
            // ordinary land play neither reads them nor asks about them.
            let owner_index = self.player_index(&card.owner)?;
            let land_graveyard_destination =
                self.prepare_graveyard_destination_with(owner_index, &card, Some(&mut *provider))?;
            let destination = if self.put_owned_card_into_prepared_graveyard(
                player_index,
                card_zone_transition::OwnedMovementCard {
                    source: movement_source.clone(),
                    card,
                },
                land_graveyard_destination,
            )? {
                "graveyard"
            } else {
                "exile"
            };
            self.record_event(
                "landPlayed",
                Some(action.player_id.clone()),
                Some(card_id.clone()),
                json!({ "enteredBattlefield": false }),
            );
            self.record_event(
                "permanentEntryReplaced",
                Some(action.player_id.clone()),
                Some(card_id),
                json!({ "destination": destination }),
            );
            return Ok(());
        }
        card.summoning_sick = true;
        let card_id = card.instance_id.clone();
        self.commit_card_zone_transition(
            &mut card,
            &movement_source,
            &card_zone_transition::ObjectZone::Battlefield,
            card_zone_transition::ObjectTransitionReason::Move,
        )?;
        let trigger_source = card.clone();
        self.state.players[player_index].battlefield.push(card);
        if matches!(
            movement_source.zone,
            card_zone_transition::ObjectZone::Graveyard(_)
        ) {
            self.enqueue_cards_left_graveyard_triggers(
                &movement_source.storage_player_id,
                &[card_id.clone()],
            );
        }
        self.record_event(
            "landPlayed",
            Some(action.player_id.clone()),
            Some(card_id.clone()),
            json!({
                "fromZone": action.decisions["castSourceZone"]
                    .as_str()
                    .unwrap_or("hand"),
            }),
        );
        self.enqueue_player_event_triggers("landPlayed", &action.player_id, Some(&card_id));
        if action.decisions["castSourceZone"].as_str() == Some("exile") {
            self.enqueue_player_event_triggers(
                "landPlayedFromExile",
                &action.player_id,
                Some(&card_id),
            );
        }
        self.ensure_prepared_spell_copy(&card_id)?;
        self.enqueue_enter_battlefield_triggers(&trigger_source);
        self.check_life_totals_with_provider(Some(provider))
    }
}
