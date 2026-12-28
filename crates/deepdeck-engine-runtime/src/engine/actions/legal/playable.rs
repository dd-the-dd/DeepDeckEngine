//! What a player told only its playable cards learns: which objects it can
//! use, one yes or no each, then the choices of the one it opens, asked one
//! thing at a time.
//!
//! The generators stay the only authority on what is legal: a yes is an
//! action they made, a no is every ability and every way to cast tried.

use super::super::super::*;

impl GameEngine {
    /// Every object the player can use now, and the actions no object is the
    /// source of. Each object stops at its first proof, its mana abilities
    /// looked at only when it can do nothing else.
    pub(in crate::engine) fn playable_cards(
        &self,
        discovery: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
    ) -> Result<(Vec<PlayableCard>, Vec<LegalAction>), EngineError> {
        // Read-only: every question shares one collection of the statics.
        let _static_modifier_frame = statics::StaticModifierFrame::enter(self);
        let open = ActionSelection::default();
        let mut playable = Vec::new();
        for card in self.usable_objects(player_index) {
            let mut proof = self.first_action(discovery, player_index, card, &open, false)?;
            let mana_only = proof.is_none();
            if mana_only {
                proof = self.first_action(discovery, player_index, card, &open, true)?;
            }
            if let Some(proof) = proof {
                playable.push(PlayableCard {
                    card_instance_id: card.instance_id.clone(),
                    mana_only,
                    cast_cost: self.ordinary_cast_cost(proof),
                });
            }
        }
        let player = &self.state.players[player_index];
        let mut sourceless = Vec::new();
        self.push_planar_die_actions(discovery, player_index, player, &mut sourceless)?;
        self.push_life_for_mana_actions(player, &mut sourceless)?;
        let mut sourceless = self.finish_legal_priority_actions(
            player_index,
            None,
            sourceless,
            &mut super::LegalPriorityProfile::from_env(),
            Instant::now(),
        );
        sourceless.retain(|action| {
            action.kind != ActionKind::PassPriority && action.card_instance_id.is_none()
        });
        Ok((playable, sourceless))
    }

    /// What the cast `proof` shows possible costs in mana, whether or not the
    /// proof pays an alternative cost instead. X is not announced yet: it
    /// stays in the cost, beside what the rest costs.
    fn ordinary_cast_cost(&self, mut proof: LegalAction) -> Option<String> {
        if proof.decisions.get("useAlternativeCost") == Some(&Value::Bool(true)) {
            proof
                .decisions
                .retain(|id, _| !id.starts_with("alternative") && id != "effectiveAlternativeCost");
            proof
                .decisions
                .insert("useAlternativeCost".to_string(), Value::Bool(false));
        }
        let cost = self.offered_cast_cost(&proof)?;
        let (_, definition) = self.offered_casting_definition(&proof)?;
        let unannounced = definition.mana_cost.matches("{X}").collect::<String>();
        // Nothing but X is left to pay.
        let rest = if unannounced.is_empty() || cost != "{0}" {
            cost.as_str()
        } else {
            ""
        };
        Some(format!("{unannounced}{rest}"))
    }

    /// The objects an action of the player can come from, each once.
    fn usable_objects(&self, player_index: usize) -> Vec<&CardInstance> {
        let player = &self.state.players[player_index];
        let named = self
            .state
            .permissions
            .iter()
            .filter_map(|permission| permission["cardInstanceId"].as_str())
            .filter_map(|instance_id| self.card_outside_battlefield(instance_id));
        let outside_game_permitted = self.state.permissions.iter().any(|permission| {
            value_kind(permission) == Some(casting_permission_modes::ZONE_PLAY_PERMISSION)
                && permission["sourceZone"].as_str() == Some("outsideGame")
        });
        let outside_game = player.sideboard.iter().filter(|card| {
            outside_game_permitted
                || card
                    .flags
                    .get("companionEligible")
                    .copied()
                    .unwrap_or(false)
        });
        let others = self
            .state
            .players
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != player_index)
            .flat_map(|(_, other)| &other.battlefield)
            .filter(|permanent| {
                permanent.controller == player.id
                    || self.effective_rules(permanent).iter().any(|rule| {
                        value_kind(rule) == Some("activatedAbility")
                            && rule["anyPlayerMayActivate"].as_bool() == Some(true)
                    })
            });
        let mut seen = BTreeSet::new();
        player
            .hand
            .iter()
            .chain(&player.battlefield)
            .chain(&player.command_zone)
            .chain(&player.graveyard)
            .chain(&player.exile)
            .chain(player.library.last())
            .chain(outside_game)
            .chain(named)
            .chain(others)
            .filter(|card| seen.insert(card.instance_id.as_str()))
            .collect()
    }

    /// The first action of `card` agreeing with `selection`, tried at the
    /// lowest numbers, then at all of them. Without `mana`, one that is not a
    /// mana ability.
    fn first_action(
        &self,
        discovery: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        card: &CardInstance,
        selection: &ActionSelection,
        mana: bool,
    ) -> Result<Option<LegalAction>, EngineError> {
        let source = card.instance_id.as_str();
        let wanted = |action: &LegalAction| {
            action.card_instance_id.as_deref() == Some(source)
                && (mana || !action_selection_frame::is_mana_ability(action))
                && selection.agrees_with(action)
        };
        for lowest in [true, false] {
            let mut frame = action_selection_frame::ActionSelectionFrame::enter(
                self, card, selection, true, lowest,
            );
            if !mana {
                frame = frame.without_mana();
            }
            // With nothing chosen, which action is found tells nothing.
            if selection.is_empty() {
                frame = frame.any_way();
            }
            let generated = self.legal_priority_actions_in_scope(
                discovery,
                player_index,
                Some(source),
                Some(&wanted),
            );
            let untried = frame.untried();
            drop(frame);
            let found = generated?.0.into_iter().find(&wanted);
            if found.is_some() || untried.is_empty() {
                return Ok(found);
            }
        }
        Ok(None)
    }

    /// What the opened `source` asks next, given the choices already made: the
    /// actions left, and the numbers to announce before the rest is listed.
    /// An ability or a cast that waits for a number appears once.
    pub(in crate::engine) fn opened_choices(
        &self,
        discovery: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        source: &str,
        selection: &ActionSelection,
    ) -> Result<(Vec<LegalAction>, Vec<OpenNumber>), EngineError> {
        // Unknown and hidden objects alike have no action.
        let Some(card) = self.known_object(source) else {
            return Ok((Vec::new(), Vec::new()));
        };
        let frame =
            action_selection_frame::ActionSelectionFrame::enter(self, card, selection, false, true);
        let generated =
            self.legal_priority_actions_in_scope(discovery, player_index, Some(source), None);
        let untried = frame.untried();
        drop(frame);
        let mut actions = generated?.0;
        actions.retain(|action| selection.agrees_with(action));
        let at_lowest = actions.len();
        if !untried.is_empty() {
            // An ability, or the cast, may need more than its lowest number.
            for way in self.ways_to_use(card) {
                let (id, _) = &way;
                if selection.decisions.contains_key(id)
                    || actions
                        .iter()
                        .any(|action| action.decisions.get(id) == Some(&way.1))
                {
                    continue;
                }
                let mut stated = selection.clone();
                stated.decisions.insert(way.0, way.1);
                actions.extend(self.first_action(discovery, player_index, card, &stated, true)?);
            }
        }
        if !selection.is_empty() {
            let statement = selection.digest();
            for action in &mut actions {
                action.id = format!("{}~{statement:016x}", action.id);
            }
        }
        let mut numbers = Vec::<OpenNumber>::new();
        let mut waiting = BTreeSet::new();
        let mut offered = Vec::new();
        for (index, action) in actions.into_iter().enumerate() {
            let open = untried
                .iter()
                .filter(|(id, _)| {
                    action
                        .decisions
                        .get(id.as_str())
                        .is_some_and(Value::is_number)
                })
                .collect::<Vec<_>>();
            if open.is_empty() {
                offered.push(action);
                continue;
            }
            let way = format!(
                "{:?}{:?}{:?}{:?}",
                action.kind,
                action.decisions.get("abilityRuleIndex"),
                action.decisions.get("castSourceZone"),
                open,
            );
            if !waiting.insert(way) {
                continue;
            }
            for (id, (_, highest)) in open {
                let number = match numbers.iter().position(|number| number.decision_id == **id) {
                    Some(position) => &mut numbers[position],
                    None => {
                        numbers.push(OpenNumber {
                            decision_id: id.clone(),
                            action_ids: Vec::new(),
                            minimum: None,
                            maximum: *highest,
                        });
                        numbers.last_mut().expect("just added")
                    }
                };
                number.action_ids.push(action.id.clone());
                if index < at_lowest {
                    number.minimum = action.decisions[id.as_str()].as_i64();
                }
            }
            offered.push(action);
        }
        Ok((offered, numbers))
    }

    /// The statements that tell the abilities and the cast of `card` apart.
    fn ways_to_use(&self, card: &CardInstance) -> Vec<(String, Value)> {
        let abilities = card.definition.printed_rules().len()
            + self
                .permanent_position(&card.instance_id)
                .map_or(0, |_| self.granted_activated_abilities(card).len());
        (0..abilities)
            .map(|index| ("abilityRuleIndex".to_string(), Value::from(index)))
            .chain(
                self.card_outside_battlefield_zone(&card.instance_id)
                    .map(|zone| ("castSourceZone".to_string(), Value::from(zone))),
            )
            .collect()
    }
}
