//! Prepared spell copies and phasing out.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn ensure_prepared_spell_copy(
        &mut self,
        source_id: &str,
    ) -> Result<(), EngineError> {
        let Some((controller_index, card_index)) = self.permanent_position(source_id) else {
            return Ok(());
        };
        let source = self.state.players[controller_index].battlefield[card_index].clone();
        if !source.flags.get("prepared").copied().unwrap_or(false)
            || source.flags.get("phasedOut").copied().unwrap_or(false)
            || self.state.permissions.iter().any(|permission| {
                value_kind(permission) == Some("preparedSpellPermission")
                    && permission["sourceCardInstanceId"].as_str() == Some(source_id)
            })
        {
            return Ok(());
        }
        let Some(spell_definition) = prepared_spell_definition(&source.definition) else {
            return Ok(());
        };
        self.copy_sequence += 1;
        let copy_id = format!(
            "copy:prepared:{}:{}",
            source.instance_id, self.copy_sequence
        );
        let mut flags = BTreeMap::new();
        flags.insert("isSpellCopy".to_string(), true);
        let mut copy = CardInstance {
            instance_id: copy_id.clone(),
            definition: spell_definition.into(),
            printed_definition: None,
            owner: source.controller.clone(),
            controller: source.controller.clone(),
            tapped: false,
            summoning_sick: false,
            damage_marked: 0,
            power_modifier: 0,
            toughness_modifier: 0,
            counters: BTreeMap::new(),
            flags,
            battle_protector: None,
            attached_to: None,
        };
        self.admit_new_card_carrier(&mut copy)?;
        self.state.players[controller_index].exile.push(copy);
        let permission = json!({
            "kind": "preparedSpellPermission",
            "action": "cast",
            "cardInstanceId": copy_id,
            "normalCostsApply": true,
            "normalTimingApplies": true,
            "playerId": source.controller,
            "sourceCardInstanceId": source.instance_id,
        });
        self.state.permissions.push(permission.clone());
        self.record_event(
            "preparedSpellCopyCreated",
            Some(source.controller),
            Some(copy_id),
            permission,
        );
        Ok(())
    }

    pub(in crate::engine) fn phase_out_permanent(&mut self, instance_id: &str) {
        let Some((player_index, card_index)) = self.permanent_position(instance_id) else {
            return;
        };
        if self.state.players[player_index].battlefield[card_index]
            .flags
            .get("phasedOut")
            .copied()
            .unwrap_or(false)
        {
            return;
        }
        self.remove_prepared_spell_copy(instance_id);
        // CR 506.4: a permanent that phases out leaves combat.
        self.remove_permanent_from_combat(instance_id);
        let controller = self.state.players[player_index].battlefield[card_index]
            .controller
            .clone();
        self.state.players[player_index].battlefield[card_index]
            .flags
            .insert("phasedOut".to_string(), true);
        self.record_event(
            "permanentPhasedOut",
            Some(controller),
            Some(instance_id.to_string()),
            json!({}),
        );
        // CR 702.26g: its attached permanents phase out with it.
        self.phase_out_attachments_indirectly(instance_id);
    }

    pub(in crate::engine) fn remove_prepared_spell_copy(&mut self, source_id: &str) {
        let copy_ids = self
            .state
            .permissions
            .iter()
            .filter(|permission| {
                value_kind(permission) == Some("preparedSpellPermission")
                    && permission["sourceCardInstanceId"].as_str() == Some(source_id)
            })
            .filter_map(|permission| permission["cardInstanceId"].as_str().map(ToOwned::to_owned))
            .collect::<BTreeSet<_>>();
        self.state.permissions.retain(|permission| {
            value_kind(permission) != Some("preparedSpellPermission")
                || permission["sourceCardInstanceId"].as_str() != Some(source_id)
        });
        let mut removed = Vec::new();
        for player in &mut self.state.players {
            let mut card_index = 0;
            while card_index < player.exile.len() {
                if copy_ids.contains(&player.exile[card_index].instance_id) {
                    let copy = player.exile.remove(card_index);
                    removed.push((player.id.clone(), copy.controller, copy.instance_id));
                } else {
                    card_index += 1;
                }
            }
        }
        for (owner, controller, copy_id) in removed {
            self.record_event(
                "spellCopyCeasedToExist",
                Some(owner),
                Some(copy_id),
                json!({
                    "lastKnownController": controller,
                    "sourceCardInstanceId": source_id,
                    "zone": "exile",
                }),
            );
        }
    }

    pub(in crate::engine) fn set_permanent_prepared(
        &mut self,
        source_id: &str,
        prepared: bool,
    ) -> Result<(), EngineError> {
        let Some((controller_index, card_index)) = self.permanent_position(source_id) else {
            return Ok(());
        };
        let was_prepared = self.state.players[controller_index].battlefield[card_index]
            .flags
            .get("prepared")
            .copied()
            .unwrap_or(false);
        if was_prepared == prepared {
            return Ok(());
        }
        let controller = self.state.players[controller_index].battlefield[card_index]
            .controller
            .clone();
        self.state.players[controller_index].battlefield[card_index]
            .flags
            .insert("prepared".to_string(), prepared);
        if prepared {
            self.ensure_prepared_spell_copy(source_id)?;
        } else {
            self.remove_prepared_spell_copy(source_id);
        }
        self.record_event(
            if prepared {
                "permanentPrepared"
            } else {
                "permanentUnprepared"
            },
            Some(controller),
            Some(source_id.to_string()),
            json!({}),
        );
        Ok(())
    }
}
