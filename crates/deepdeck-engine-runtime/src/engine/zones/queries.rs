//! Zone queries: card positions and owners, commander zones and
//! known hidden-zone information.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn permanent_position(
        &self,
        instance_id: &str,
    ) -> Option<(usize, usize)> {
        self.state
            .players
            .iter()
            .enumerate()
            .find_map(|(player_index, player)| {
                player
                    .battlefield
                    .iter()
                    .position(|card| {
                        card.instance_id == instance_id
                            && !card.flags.get("phasedOut").copied().unwrap_or(false)
                    })
                    .map(|card_index| (player_index, card_index))
            })
    }

    pub(in crate::engine) fn card_outside_battlefield(
        &self,
        instance_id: &str,
    ) -> Option<&CardInstance> {
        self.state.players.iter().find_map(|player| {
            player
                .library
                .iter()
                .chain(&player.hand)
                .chain(&player.graveyard)
                .chain(&player.exile)
                .chain(&player.sideboard)
                .chain(&player.command_zone)
                .find(|card| card.instance_id == instance_id)
        })
    }

    pub(in crate::engine) fn card_zone_owner_id(
        &self,
        instance_id: &str,
        zone_name: &str,
    ) -> Option<&str> {
        self.state.players.iter().find_map(|player| {
            let zone = match zone_name {
                "library" => &player.library,
                "hand" => &player.hand,
                "graveyard" => &player.graveyard,
                "exile" => &player.exile,
                "sideboard" => &player.sideboard,
                "commandZone" => &player.command_zone,
                _ => return None,
            };
            zone.iter()
                .any(|card| card.instance_id == instance_id)
                .then_some(player.id.as_str())
        })
    }

    fn commander_zone_and_card(&self, instance_id: &str) -> Option<(&'static str, CardInstance)> {
        for player in &self.state.players {
            for (zone_name, zone) in [
                ("library", &player.library),
                ("hand", &player.hand),
                ("battlefield", &player.battlefield),
                ("graveyard", &player.graveyard),
                ("exile", &player.exile),
                ("commandZone", &player.command_zone),
            ] {
                if let Some(card) = zone.iter().find(|card| card.instance_id == instance_id) {
                    return Some((zone_name, card.clone()));
                }
            }
        }
        self.state
            .stack
            .iter()
            .find(|object| stack_object_is_spell(object) && object.card.instance_id == instance_id)
            .map(|object| ("stack", object.card.clone()))
    }

    fn take_commander_from_zone(
        &mut self,
        instance_id: &str,
        zone_name: &str,
    ) -> Result<Option<card_zone_transition::OwnedMovementCard>, EngineError> {
        self.prepare_card_movement_source(instance_id, None)?
            .filter(|source| source.zone.name() == zone_name)
            .map(|source| self.take_prepared_movement_card(source))
            .transpose()
    }

    pub(in crate::engine) fn resolve_commander_zone_choices(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let required = self.state.commanders.iter().any(|commander| {
            self.commander_zone_and_card(&commander.card_instance_id)
                .is_some_and(|(zone, _)| matches!(zone, "library" | "hand" | "graveyard" | "exile"))
        });
        self.with_replacement_checkpoint(required, |engine| {
            engine.resolve_commander_zone_choices_identity_inner(provider)
        })
    }

    fn resolve_commander_zone_choices_identity_inner(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        for commander in self.state.commanders.clone() {
            let Some((zone_name, source_card)) =
                self.commander_zone_and_card(&commander.card_instance_id)
            else {
                continue;
            };
            if matches!(zone_name, "commandZone" | "battlefield" | "stack") {
                self.commander_last_zones
                    .insert(commander.card_instance_id.clone(), zone_name.to_string());
                continue;
            }
            if !matches!(zone_name, "library" | "hand" | "graveyard" | "exile")
                || self
                    .commander_last_zones
                    .get(&commander.card_instance_id)
                    .is_some_and(|previous_zone| previous_zone == zone_name)
            {
                continue;
            }
            let options = vec![
                LegalAction {
                    id: format!("commanderToCommandZone:{}", commander.card_instance_id),
                    kind: ActionKind::MoveCommanderToCommandZone,
                    player_id: commander.owner_id.clone(),
                    label: format!("Move {} to the command zone", commander.name),
                    card_instance_id: Some(commander.card_instance_id.clone()),
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::new(),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                },
                LegalAction {
                    id: format!("commanderRemain:{}:{zone_name}", commander.card_instance_id),
                    kind: ActionKind::LeaveCommanderInZone,
                    player_id: commander.owner_id.clone(),
                    label: format!("Leave {} in {zone_name}", commander.name),
                    card_instance_id: Some(commander.card_instance_id.clone()),
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::new(),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                },
            ];
            let choice = self.choose_action(
                provider,
                EngineDecisionRequest {
                    id: format!(
                        "commanderZone:{}:{}:{}",
                        self.state.turn_number, commander.card_instance_id, zone_name
                    ),
                    kind: DecisionKind::ReplacementChoice,
                    player_id: commander.owner_id.clone(),
                    source_card: Some(source_card),
                    source_card_instance_id: Some(commander.card_instance_id.clone()),
                    choice: None,
                    options,
                },
            )?;
            if choice.kind == ActionKind::MoveCommanderToCommandZone {
                let Some(mut card) =
                    self.take_commander_from_zone(&commander.card_instance_id, zone_name)?
                else {
                    return Err(EngineError::new(
                        "commander changed zones during its zone choice",
                    ));
                };
                card.controller = commander.owner_id.clone();
                let owner_index = self.player_index(&commander.owner_id)?;
                self.commit_movement_identity(
                    &mut card,
                    &card_zone_transition::ObjectZone::Command,
                    card_zone_transition::ObjectTransitionReason::CommandNewObject,
                )?;
                self.state.players[owner_index].command_zone.push(card.card);
                self.commander_last_zones.insert(
                    commander.card_instance_id.clone(),
                    "commandZone".to_string(),
                );
                self.record_event(
                    "commanderMovedToCommandZone",
                    Some(commander.owner_id),
                    Some(commander.card_instance_id),
                    json!({ "from": zone_name }),
                );
            } else {
                self.commander_last_zones
                    .insert(commander.card_instance_id, zone_name.to_string());
            }
        }
        Ok(())
    }

    pub(in crate::engine) fn card_name_for_instance(&self, instance_id: &str) -> String {
        self.permanent_position(instance_id)
            .map(|(player_index, card_index)| {
                self.state.players[player_index].battlefield[card_index]
                    .definition
                    .name
                    .clone()
            })
            .or_else(|| {
                self.card_outside_battlefield(instance_id)
                    .map(|card| card.definition.name.clone())
            })
            .or_else(|| {
                self.state
                    .stack
                    .iter()
                    .find(|object| object.card.instance_id == instance_id)
                    .map(|object| object.card.definition.name.clone())
            })
            .unwrap_or_else(|| "Unknown card".to_string())
    }

    pub(in crate::engine) fn remember_revealed_hand(&mut self, player_id: &str) {
        let card_instance_ids = self
            .player_index(player_id)
            .ok()
            .map(|player_index| {
                self.state.players[player_index]
                    .hand
                    .iter()
                    .map(|card| card.instance_id.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        self.forget_known_hand_cards(player_id);
        if !card_instance_ids.is_empty() {
            self.state.rule_modifiers.push(json!({
                "kind": "knownHandCards",
                "playerId": player_id,
                "cardInstanceIds": card_instance_ids,
            }));
        }
    }

    pub(in crate::engine) fn remember_looked_at_hand(&mut self, player_id: &str, viewer_id: &str) {
        let card_instance_ids = self
            .player_index(player_id)
            .ok()
            .map(|player_index| {
                self.state.players[player_index]
                    .hand
                    .iter()
                    .map(|card| card.instance_id.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for card_instance_id in card_instance_ids {
            self.remember_known_hand_card(player_id, viewer_id, &card_instance_id);
        }
    }

    pub(in crate::engine) fn forget_known_hand_cards(&mut self, player_id: &str) {
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("knownHandCards")
                || modifier["playerId"].as_str() != Some(player_id)
        });
    }

    pub(in crate::engine) fn forget_known_hand_card_ids(&mut self, card_instance_ids: &[String]) {
        if card_instance_ids.is_empty() {
            return;
        }
        let forgotten = card_instance_ids.iter().cloned().collect::<BTreeSet<_>>();
        for modifier in &mut self.state.rule_modifiers {
            if value_kind(modifier) != Some("knownHandCards") {
                continue;
            }
            if let Some(known) = modifier["cardInstanceIds"].as_array_mut() {
                known.retain(|instance_id| {
                    instance_id
                        .as_str()
                        .is_none_or(|instance_id| !forgotten.contains(instance_id))
                });
            }
        }
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("knownHandCards")
                || modifier["cardInstanceIds"]
                    .as_array()
                    .is_some_and(|known| !known.is_empty())
        });
    }

    pub(in crate::engine) fn forget_known_library_cards(&mut self, player_id: &str) {
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("knownLibraryCards")
                || modifier["playerId"].as_str() != Some(player_id)
        });
    }

    pub(in crate::engine) fn remember_known_hand_card(
        &mut self,
        player_id: &str,
        viewer_id: &str,
        card_instance_id: &str,
    ) {
        if let Some(modifier) = self.state.rule_modifiers.iter_mut().find(|modifier| {
            value_kind(modifier) == Some("knownHandCards")
                && modifier["playerId"].as_str() == Some(player_id)
                && modifier["viewerId"].as_str() == Some(viewer_id)
        }) {
            if let Some(known) = modifier["cardInstanceIds"].as_array_mut()
                && !known
                    .iter()
                    .any(|value| value.as_str() == Some(card_instance_id))
            {
                known.push(Value::String(card_instance_id.to_string()));
            }
            return;
        }
        self.state.rule_modifiers.push(json!({
            "kind": "knownHandCards",
            "playerId": player_id,
            "viewerId": viewer_id,
            "cardInstanceIds": [card_instance_id],
        }));
    }
}
