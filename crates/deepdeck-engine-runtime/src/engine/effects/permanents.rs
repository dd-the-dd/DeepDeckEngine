//! Permanent-changing effects: transform, control change, goad, dungeons,
//! reveals and the monarch.

use super::super::*;

impl GameEngine {
    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]

    pub(in crate::engine) fn transform_permanent(
        &mut self,
        instance_id: &str,
        requested_face_index: Option<usize>,
    ) -> Option<CardInstance> {
        let (player_index, card_index) = self.permanent_position(instance_id)?;
        let card = &mut self.state.players[player_index].battlefield[card_index];
        let current_face_index =
            usize::from(card.flags.get("transformed").copied().unwrap_or(false));
        let face_index = requested_face_index.unwrap_or(1usize.saturating_sub(current_face_index));
        if face_index == current_face_index {
            return None;
        }
        if !apply_card_face(card, face_index) {
            if face_index == 0 {
                card.flags.remove("transformed");
            } else {
                card.flags.insert("transformed".to_string(), true);
            }
        }
        Some(card.clone())
    }

    pub(in crate::engine) fn enqueue_permanent_transformed_triggers(
        &mut self,
        source: &CardInstance,
    ) {
        let rules = self
            .effective_rules(&source)
            .iter()
            .filter(|rule| {
                triggered_rule_supported(rule)
                    && triggered_event_variants(&rule["event"])
                        .iter()
                        .any(|event| value_kind(event) == Some("permanentTransformed"))
            })
            .cloned()
            .collect::<Vec<_>>();
        for rule in rules {
            self.put_triggered_ability_on_stack(source, rule);
            if self.check_quantity_failure().is_err() {
                return;
            }
        }
    }

    pub(in crate::engine) fn enqueue_turned_face_up_triggers(&mut self, source: &CardInstance) {
        self.publish_turned_face_up_observers(source);
    }

    fn selected_mode(stack_object: &StackObject, decision_id: &str, mode: &str) -> bool {
        stack_object.decisions[decision_id]
            .as_array()
            .is_some_and(|values| values.iter().any(|value| value.as_str() == Some(mode)))
    }

    pub(in crate::engine) fn target_permanent_id(
        stack_object: &StackObject,
        target_id: &str,
    ) -> Option<String> {
        stack_object
            .targets
            .get(target_id)
            .and_then(|target| match target {
                TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                _ => None,
            })
    }

    pub(in crate::engine) fn change_permanent_controller(
        &mut self,
        instance_id: &str,
        new_controller: &str,
    ) -> Result<Option<String>, EngineError> {
        let Some((current_player_index, card_index)) = self.permanent_position(instance_id) else {
            return Ok(None);
        };
        let original_controller = self.state.players[current_player_index].battlefield[card_index]
            .controller
            .clone();
        if original_controller == new_controller {
            return Ok(Some(original_controller));
        }
        // CR 506.4: a permanent whose controller changes leaves combat.
        self.remove_permanent_from_combat(instance_id);
        let mut permanent = self.state.players[current_player_index]
            .battlefield
            .remove(card_index);
        permanent.flags.remove("suspendedCastHaste");
        if permanent.definition.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("triggeredAbility")
                && value_kind(&rule["condition"]) == Some("sourceNeedsEcho")
        }) {
            permanent.flags.insert(ECHO_DUE_FLAG.to_string(), true);
        }
        permanent.controller = new_controller.to_string();
        permanent.summoning_sick = true;
        let new_controller_index = self.player_index(new_controller)?;
        self.state.players[new_controller_index]
            .battlefield
            .push(permanent);
        // CR 108.4, 603.7c: the triggers created over this permanent whose
        // controller just lost control of it.
        self.publish_created_control_lost_triggers(instance_id, &original_controller);
        Ok(Some(original_controller))
    }

    pub(in crate::engine) fn goad_permanent(&mut self, instance_id: &str, goading_player_id: &str) {
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("goaded")
                || modifier["objectId"].as_str() != Some(instance_id)
                || modifier["goadingPlayerId"].as_str() != Some(goading_player_id)
        });
        self.state.rule_modifiers.push(json!({
            "kind": "goaded",
            "objectId": instance_id,
            "goadingPlayerId": goading_player_id,
            "expiresAtTurnOfPlayer": goading_player_id,
            "installedTurn": self.state.turn_number,
        }));
    }

    pub(in crate::engine) fn venture_into_dungeon(
        &mut self,
        stack_object: &StackObject,
        provider: &mut dyn DecisionProvider,
        player_id: &str,
        entry_procedure: Option<&str>,
    ) -> Result<(), EngineError> {
        // Load outside-game definitions only when needed. Ordinary games must
        // not parse/serialize four unused dungeons in every observation/frame.
        let card_source = Arc::clone(&self.card_source);
        for dungeon in card_source
            .builtin_dungeon_definitions()
            .map_err(EngineError::new)?
        {
            if !self
                .state
                .game_pieces
                .iter()
                .any(|piece| piece.name.eq_ignore_ascii_case(&dungeon.name))
            {
                self.state.game_pieces.push(dungeon.clone());
            }
        }
        let current_position = self.state.rule_modifiers.iter().find_map(|modifier| {
            (value_kind(modifier) == Some("dungeonPosition")
                && modifier["playerId"].as_str() == Some(player_id))
            .then(|| {
                Some((
                    modifier["dungeonId"].as_str()?.to_string(),
                    modifier["room"].as_str()?.to_string(),
                ))
            })
            .flatten()
        });

        let (dungeon, room_name) = if let Some((dungeon_id, current_room)) = current_position {
            let Some(dungeon) = self
                .state
                .game_pieces
                .iter()
                .find(|piece| piece.id == dungeon_id)
                .cloned()
            else {
                return Ok(());
            };
            let next_rooms = dungeon
                .printed_rules()
                .iter()
                .find(|rule| {
                    value_kind(rule) == Some("dungeonRoom")
                        && rule["room"].as_str() == Some(current_room.as_str())
                })
                .and_then(|rule| rule["nextRooms"].as_array())
                .map(|rooms| {
                    rooms
                        .iter()
                        .filter_map(Value::as_str)
                        .map(ToOwned::to_owned)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            if next_rooms.is_empty() {
                return Ok(());
            }
            let room_name = if next_rooms.len() == 1 {
                next_rooms[0].clone()
            } else {
                self.choose_resolution_option(
                    stack_object,
                    provider,
                    player_id,
                    next_rooms.clone(),
                    "Choose the next Dungeon room.",
                )?
                .unwrap_or_else(|| next_rooms[0].clone())
            };
            (dungeon, room_name)
        } else {
            let dungeons = self
                .state
                .game_pieces
                .iter()
                .filter(|piece| {
                    if !has_card_type(piece, "Dungeon") {
                        return false;
                    }
                    let restriction = piece.printed_rules().iter().find_map(|rule| {
                        (value_kind(rule) == Some("staticAbility"))
                            .then(|| rule["modifiers"].as_array())
                            .flatten()?
                            .iter()
                            .find(|modifier| {
                                value_kind(modifier) == Some("dungeonEntryRestriction")
                            })
                            .and_then(|modifier| modifier["procedure"].as_str())
                    });
                    match entry_procedure {
                        None => restriction.is_none(),
                        Some(procedure) => restriction
                            .is_some_and(|required| required.eq_ignore_ascii_case(procedure)),
                    }
                })
                .cloned()
                .collect::<Vec<_>>();
            if dungeons.is_empty() {
                self.record_event(
                    "dungeonVentureUnavailable",
                    Some(player_id.to_string()),
                    Some(stack_object.card.instance_id.clone()),
                    json!({ "reason": "noDungeonGamePiece" }),
                );
                return Ok(());
            }
            let names = dungeons
                .iter()
                .map(|dungeon| dungeon.name.clone())
                .collect::<Vec<_>>();
            let selected_name = if names.len() == 1 {
                names[0].clone()
            } else {
                self.choose_resolution_option(
                    stack_object,
                    provider,
                    player_id,
                    names.clone(),
                    "Choose a Dungeon to enter.",
                )?
                .unwrap_or_else(|| names[0].clone())
            };
            let dungeon = dungeons
                .into_iter()
                .find(|dungeon| dungeon.name == selected_name)
                .unwrap_or_else(|| self.state.game_pieces[0].clone());
            let Some(room_name) = dungeon.printed_rules().iter().find_map(|rule| {
                (value_kind(rule) == Some("dungeonRoom"))
                    .then(|| rule["room"].as_str().map(ToOwned::to_owned))
                    .flatten()
            }) else {
                return Ok(());
            };
            (dungeon, room_name)
        };

        let Some(room_rule) = dungeon
            .printed_rules()
            .iter()
            .find(|rule| {
                value_kind(rule) == Some("dungeonRoom")
                    && rule["room"].as_str() == Some(room_name.as_str())
            })
            .cloned()
        else {
            return Ok(());
        };
        let completed = room_rule["nextRooms"].as_array().is_none_or(Vec::is_empty);
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("dungeonPosition")
                || modifier["playerId"].as_str() != Some(player_id)
        });
        if !completed {
            self.state.rule_modifiers.push(json!({
                "kind": "dungeonPosition",
                "playerId": player_id,
                "dungeonId": dungeon.id,
                "room": room_name,
            }));
        }

        if room_rule["effects"]
            .as_array()
            .is_some_and(|effects| effects.iter().all(effect_supported))
        {
            let mut trigger_rule = json!({
                "kind": "triggeredAbility",
                "source": { "kind": "self" },
                "event": { "kind": "dungeonRoomEntered", "player": { "kind": "abilityController" } },
                "effects": room_rule["effects"],
            });
            if let Some(declaration) = room_rule.get("declaration") {
                trigger_rule["declaration"] = declaration.clone();
            }
            let source = card_instance(player_id, &dungeon, usize::MAX);
            self.put_triggered_ability_on_stack_with_decisions(
                &source,
                trigger_rule,
                BTreeMap::new(),
            );
            self.check_quantity_failure()?;
        } else {
            self.record_event(
                "dungeonRoomEffectUnsupported",
                Some(player_id.to_string()),
                Some(dungeon.id.clone()),
                json!({ "dungeon": dungeon.name, "room": room_name }),
            );
        }
        self.record_event(
            "dungeonRoomEntered",
            Some(player_id.to_string()),
            Some(dungeon.id.clone()),
            json!({ "dungeon": dungeon.name, "room": room_name, "completed": completed }),
        );
        if completed {
            self.enqueue_dungeon_completed_triggers(player_id, &dungeon.id);
        }
        Ok(())
    }

    pub(in crate::engine) fn reveal_creatures_to_battlefield(
        &mut self,
        player_id: &str,
        count: usize,
        source_id: &str,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let player_index = self.player_index(player_id)?;
        // Find the reveal prefix without temporarily changing the logical
        // library used by active conditions. The reverse order matches pop().
        let mut reveal_count = 0;
        let mut creature_count = 0;
        for card in self.state.players[player_index].library.iter().rev() {
            if creature_count >= count {
                break;
            }
            reveal_count += 1;
            if has_card_type(&card.definition, "Creature") {
                creature_count += 1;
            }
        }
        let split = self.state.players[player_index].library.len() - reveal_count;
        // Preserve the historical event-ID order (noncreatures, creatures),
        // while revealing without temporarily changing the logical library.
        let selected = &self.state.players[player_index].library[split..];
        let card_ids = selected
            .iter()
            .rev()
            .filter(|card| !has_card_type(&card.definition, "Creature"))
            .chain(
                selected
                    .iter()
                    .rev()
                    .filter(|card| has_card_type(&card.definition, "Creature")),
            )
            .map(|card| card.instance_id.clone())
            .collect::<Vec<_>>();
        let mut movement_sources = card_ids
            .iter()
            .map(|id| {
                self.prepare_card_movement_source(id, None)?
                    .map(|source| (id.clone(), source))
                    .ok_or_else(|| EngineError::new("revealed card source identity is missing"))
            })
            .collect::<Result<BTreeMap<_, _>, EngineError>>()?;
        self.record_event(
            "cardsRevealed",
            Some(player_id.to_string()),
            Some(source_id.to_string()),
            json!({ "cardIds": card_ids }),
        );
        // Entry follows revealing, but precedes removal from the library.
        let entry_policy = self.capture_zone_entry_policy();
        let selected = self.state.players[player_index].library.split_off(split);
        let mut revealed = Vec::new();
        let mut creatures = Vec::new();
        for card in selected.into_iter().rev() {
            if has_card_type(&card.definition, "Creature") {
                creatures.push(card);
            } else {
                revealed.push(card);
            }
        }
        // The reveal still finds/counts these creatures. Prohibited cards
        // remain in the library and take part in the instruction's shuffle;
        // they never produce a departure or battlefield-entry notification.
        let (creatures, prohibited): (Vec<_>, Vec<_>) = creatures.into_iter().partition(|card| {
            !entry_policy
                .admission(&card.definition, "library")
                .is_prohibited()
        });
        revealed.extend(prohibited);
        self.state.players[player_index].library.extend(revealed);
        let shuffled_player_id = self.state.players[player_index].id.clone();
        self.forget_imposed_library_cards(&shuffled_player_id);
        self.state.players[player_index]
            .library
            .shuffle(&mut self.rng);
        for mut card in creatures {
            card.controller = player_id.to_string();
            card.summoning_sick = true;
            let movement_source = movement_sources
                .remove(&card.instance_id)
                .ok_or_else(|| EngineError::new("revealed entrant source identity is missing"))?;
            let Some(card_zone_transition::OwnedMovementCard {
                source: movement_source,
                card: mut card,
            }) = self.apply_enter_replacements_to_moving_card(
                card_zone_transition::OwnedMovementCard {
                    source: movement_source,
                    card,
                },
                provider,
            )?
            else {
                // Its owner's graveyard replaced the entry.
                continue;
            };
            self.commit_card_zone_transition(
                &mut card,
                &movement_source,
                &card_zone_transition::ObjectZone::Battlefield,
                card_zone_transition::ObjectTransitionReason::Move,
            )?;
            let trigger_source = card.clone();
            self.state.players[player_index].battlefield.push(card);
            self.enqueue_enter_battlefield_triggers(&trigger_source);
        }
        Ok(())
    }

    pub(in crate::engine) fn become_monarch(&mut self, player_id: &str) {
        self.state
            .rule_modifiers
            .retain(|modifier| value_kind(modifier) != Some("monarch"));
        self.state.rule_modifiers.push(json!({
            "kind": "monarch",
            "playerId": player_id,
        }));
        self.record_event(
            "becameMonarch",
            Some(player_id.to_string()),
            None,
            json!({}),
        );
        self.queue_exiles_ended_by_new_monarch(player_id);
        self.publish_became_monarch(player_id);
    }

    pub(in crate::engine) fn draw_monarch_card(
        &mut self,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let monarch = self.state.rule_modifiers.iter().find_map(|modifier| {
            (value_kind(modifier) == Some("monarch"))
                .then(|| modifier["playerId"].as_str().map(ToOwned::to_owned))
                .flatten()
        });
        if let Some(player_id) = monarch {
            self.draw_cards_with_replacements(&player_id, 1, provider)?;
        }
        Ok(())
    }
}

/// The field of a record (a characteristic marker or granted rule on an
/// object, or a rule modifier naming one) whose effect ends as this
/// player's next turn begins (`until your next turn`, CR 611.2a).
const ENDS_AT_TURN_OF: &str = "endsAtTurnOf";
/// The turn the record was installed in: the turn it ends at is a later
/// turn of that player, never the one in progress.
const INSTALLED_TURN: &str = "installedTurn";

/// Whether a record's `until your next turn` lifetime ends as
/// `active_player_id` begins `turn_number`.
fn turn_lifetime_ends(record: &Value, active_player_id: &str, turn_number: u32) -> bool {
    record[ENDS_AT_TURN_OF].as_str() == Some(active_player_id)
        && record[INSTALLED_TURN]
            .as_u64()
            .is_some_and(|installed| installed < u64::from(turn_number))
}

impl GameEngine {
    /// `untilNextTurn` of one player reference: the lifetime a resolved
    /// effect on an object carries when it lasts until that player's next
    /// turn (CR 611.2a).
    pub(in crate::engine) fn object_turn_lifetime_supported(duration: &Value) -> bool {
        value_kind(duration) == Some("untilNextTurn")
            && singular_player_reference_supported(&duration["player"])
    }

    /// Stamps `record` with the `until your next turn` lifetime `duration`
    /// names: the player whose next turn ends it and the turn it began in.
    /// `Ok(false)` leaves any other duration to its own record contract; an
    /// unresolved player is an error, never an effect without an end.
    pub(in crate::engine) fn stamp_object_turn_lifetime(
        &self,
        record: &mut Value,
        duration: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Result<bool, EngineError> {
        if value_kind(duration) != Some("untilNextTurn") {
            return Ok(false);
        }
        let player = self
            .resolve_player(&duration["player"], stack_object, bindings)
            .ok_or_else(|| EngineError::new("until-next-turn duration player is unresolved"))?;
        record[ENDS_AT_TURN_OF] = Value::from(player);
        record[INSTALLED_TURN] = Value::from(self.state.turn_number);
        Ok(true)
    }

    /// Whether a rule an object carries is a record of a resolved effect
    /// with an `until your next turn` lifetime: not a copiable value (CR
    /// 707.2).
    pub(in crate::engine) fn has_object_turn_lifetime(record: &Value) -> bool {
        record.get(ENDS_AT_TURN_OF).is_some()
    }

    /// As `active_player_id`'s turn begins, every `until your next turn`
    /// effect of that player installed in an earlier turn ends (CR 611.2a,
    /// 500.1): the markers and granted rules recorded on battlefield
    /// objects, and the rule modifiers naming an object.
    pub(in crate::engine) fn end_object_turn_lifetimes(&mut self, active_player_id: &str) {
        let turn_number = self.state.turn_number;
        for player in &mut self.state.players {
            for permanent in &mut player.battlefield {
                permanent
                    .definition
                    .printed_rules_mut()
                    .retain(|rule| !turn_lifetime_ends(rule, active_player_id, turn_number));
            }
        }
        self.state
            .rule_modifiers
            .retain(|modifier| !turn_lifetime_ends(modifier, active_player_id, turn_number));
    }
}
