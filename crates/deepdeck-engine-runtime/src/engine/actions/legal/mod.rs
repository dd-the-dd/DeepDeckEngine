//! Legal priority actions.

mod activations;
mod hand_casts;
mod permanent_activations;
mod special_actions;
mod spells;

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn try_legal_priority_actions(
        &self,
        player_index: usize,
    ) -> Result<Vec<LegalAction>, EngineError> {
        self.state
            .players
            .get(player_index)
            .ok_or_else(|| EngineError::new("invalid legal-action player index"))?;
        let session = mana_discovery_session::ManaDiscoverySession::new(self);
        let started = Instant::now();
        let player = &self.state.players[player_index];
        let mut actions = Vec::new();
        let mut card_sources = player
            .hand
            .iter()
            .map(|card| (card, "hand"))
            .collect::<Vec<_>>();
        let mut seen_sources = player
            .hand
            .iter()
            .map(|card| card.instance_id.clone())
            .collect::<BTreeSet<_>>();
        let was_discarded_this_turn = |card: &CardInstance| {
            self.state.events.iter().any(|event| {
                event.turn_number == self.state.turn_number
                    && event.kind == "cardDiscarded"
                    && event.player_id.as_deref() == Some(player.id.as_str())
                    && event.card_instance_id.as_deref() == Some(card.instance_id.as_str())
            })
        };
        let has_mayhem = |card: &CardInstance| mayhem_ability(&card.definition).is_some();
        // One enumeration of casting sources (casting_permission_modes.rs):
        // each candidate is admitted by its route, from the zone it is in.
        let permission_named = self
            .state
            .permissions
            .iter()
            .filter_map(|permission| permission["cardInstanceId"].as_str())
            .filter_map(|instance_id| {
                let zone = self.card_outside_battlefield_zone(instance_id)?;
                Some((self.card_outside_battlefield(instance_id)?, zone))
            });
        let candidates = player
            .command_zone
            .iter()
            .map(|card| (card, "commandZone"))
            .chain(player.graveyard.iter().map(|card| (card, "graveyard")))
            .chain(player.exile.iter().map(|card| (card, "exile")))
            .chain(player.library.last().map(|card| (card, "library")))
            .chain(permission_named)
            .collect::<Vec<_>>();
        for (card, zone) in candidates {
            if !seen_sources.contains(&card.instance_id)
                && self.casting_route(player, card, zone, false).is_some()
            {
                seen_sources.insert(card.instance_id.clone());
                card_sources.push((card, zone));
            }
        }
        let active_main = player_index == self.state.active_player
            && matches!(
                self.state.step,
                GameStep::PrecombatMain | GameStep::PostcombatMain
            );
        self.push_companion_actions(&session, player_index, player, active_main, &mut actions)?;
        self.push_planar_die_actions(&session, player_index, player, &mut actions)?;
        self.push_land_play_actions(
            player,
            active_main,
            &card_sources,
            &was_discarded_this_turn,
            &has_mayhem,
            &mut actions,
        )?;

        self.push_spell_cast_actions(
            &session,
            player_index,
            player,
            active_main,
            &card_sources,
            &was_discarded_this_turn,
            &has_mayhem,
            &mut actions,
        )?;
        if !self.spell_casting_prohibited(&player.id) {
            self.push_prototype_cast_actions(
                &session,
                player_index,
                player,
                active_main,
                &mut actions,
            )?;
            self.push_face_down_cast_actions(
                &session,
                player_index,
                player,
                active_main,
                &mut actions,
            )?;
            self.push_blitz_cast_actions(
                &session,
                player_index,
                player,
                active_main,
                &mut actions,
            )?;
            self.push_dash_cast_actions(&session, player_index, player, active_main, &mut actions)?;
            self.push_warp_cast_actions(&session, player_index, player, active_main, &mut actions)?;
        }
        for card in &player.hand {
            if self.player_activations_prohibited(&player.id) {
                continue;
            }
            self.push_foretell_actions(&session, player_index, player, card, &mut actions)?;
            self.push_suspend_actions(
                &session,
                player_index,
                player,
                active_main,
                card,
                &mut actions,
            )?;
            self.push_plot_actions(
                &session,
                player_index,
                player,
                active_main,
                card,
                &mut actions,
            )?;
            self.push_cycling_actions(&session, player_index, player, card, &mut actions)?;
            self.push_typed_cycling_actions(&session, player_index, player, card, &mut actions)?;
        }
        self.push_off_battlefield_activation_actions(&session, player_index, player, &mut actions)?;
        self.push_equip_actions(&session, player_index, player, active_main, &mut actions)?;
        self.push_room_unlock_actions(&session, player_index, player, active_main, &mut actions)?;
        self.push_splinter_twin_actions(player, &mut actions)?;
        self.push_dragon_throne_actions(&session, player_index, player, &mut actions)?;
        self.push_turn_face_up_actions(&session, player_index, player, &mut actions)?;
        actions.extend(session.mana_activation_actions(player_index)?);
        self.push_permanent_activation_actions(&session, player_index, player, &mut actions)?;
        self.push_life_for_mana_actions(player, &mut actions)?;
        actions.push(LegalAction {
            id: format!("pass:{}:{}", player.id, self.state.events.len()),
            kind: ActionKind::PassPriority,
            player_id: player.id.clone(),
            label: "Pass priority".to_string(),
            card_instance_id: None,
            payment_sources: Vec::new(),
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
            target_order: Vec::new(),
            attacker_id: None,
            blocker_id: None,
        });
        if self.state.stack.iter().any(|object| {
            stack_object_is_spell(object)
                && (has_keyword(&object.card.definition, "splitSecond")
                    || self
                        .battlefield_static_modifiers()
                        .iter()
                        .any(|(source, modifier)| {
                            value_kind(modifier) == Some("grantKeywordToSpells")
                                && modifier["keyword"].as_str() == Some("splitSecond")
                                && self.event_player_reference_matches(
                                    &modifier["player"],
                                    source,
                                    &object.controller,
                                )
                                && Self::static_card_filter_matches(
                                    source,
                                    &object.card.definition,
                                    &modifier["where"],
                                )
                        }))
        }) {
            actions.retain(|action| {
                action.kind == ActionKind::PassPriority
                    || (action.kind == ActionKind::ActivateAbility
                        && action.decisions.get("manaAbility") == Some(&Value::Bool(true)))
            });
        }
        // CR 702.26b: phasing keeps the object in its battlefield vector, but
        // it cannot be an action source. Cover all specialized generators too
        // (equip, mana, room, morph, etc.), not only ordinary activated rules.
        let phased_out_sources = self
            .state
            .players
            .iter()
            .flat_map(|candidate| candidate.battlefield.iter())
            .filter(|card| card.flags.get("phasedOut").copied().unwrap_or(false))
            .map(|card| card.instance_id.as_str())
            .collect::<BTreeSet<_>>();
        actions.retain(|action| {
            action
                .card_instance_id
                .as_deref()
                .is_none_or(|source| !phased_out_sources.contains(source))
        });
        let elapsed = started.elapsed();
        if elapsed >= Duration::from_millis(500) {
            eprintln!(
                "[engine-slow] legal-priority elapsedMs={} turn={} step={:?} player={} hand={} battlefield={} stack={} options={}",
                elapsed.as_millis(),
                self.state.turn_number,
                self.state.step,
                player.id,
                player.hand.len(),
                player.battlefield.len(),
                self.state.stack.len(),
                actions.len(),
            );
        }
        Ok(actions)
    }
}
