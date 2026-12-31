//! Start a game from an explicit position instead of a shuffled opening.
//!
//! A [`GamePosition`] lists every card of every player by zone, the state of
//! each permanent, and the turn, step and priority entry point. Building the
//! position is setup, not gameplay: cards are placed without moving through
//! zones, and only permanents that do not set `noEnterTriggers` publish their
//! enters-the-battlefield event afterwards, as if they had just been put onto
//! the battlefield. The game then resumes inside the given step.

use super::*;

/// Where `execute_turn` resumes after a position was configured.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::engine) struct TurnEntry {
    pub(in crate::engine) step: GameStep,
    pub(in crate::engine) begin_step: bool,
}

pub(in crate::engine) fn step_rank(step: &GameStep) -> u8 {
    match step {
        GameStep::Untap => 0,
        GameStep::Upkeep => 1,
        GameStep::Draw => 2,
        GameStep::PrecombatMain => 3,
        GameStep::BeginningOfCombat => 4,
        GameStep::DeclareAttackers => 5,
        GameStep::DeclareBlockers => 6,
        GameStep::CombatDamage => 7,
        GameStep::PostcombatMain => 8,
        GameStep::EndStep => 9,
        GameStep::Cleanup => 10,
    }
}

impl TurnEntry {
    /// The turn still has to run `step` (its priority window at least).
    pub(in crate::engine) fn runs(&self, step: &GameStep) -> bool {
        step_rank(step) >= step_rank(&self.step)
    }

    /// `step` still has to begin: transition, turn-based actions, triggers.
    pub(in crate::engine) fn begins(&self, step: &GameStep) -> bool {
        let (rank, entry) = (step_rank(step), step_rank(&self.step));
        rank > entry || (rank == entry && self.begin_step)
    }

    pub(in crate::engine) fn is_inside_combat(&self) -> bool {
        matches!(
            self.step,
            GameStep::BeginningOfCombat | GameStep::DeclareAttackers | GameStep::DeclareBlockers
        )
    }
}

struct PlacedPermanent {
    instance_id: String,
    publish_entry: bool,
}

impl GameEngine {
    pub(in crate::engine) fn configure_game_position_body(
        &mut self,
        position: &GamePosition,
    ) -> Result<Vec<String>, EngineError> {
        validate_position_shape(position)?;
        let configured = position
            .players
            .iter()
            .map(|player| player.player_id.as_str())
            .collect::<BTreeSet<_>>();
        if configured.len() != position.players.len()
            || configured.len() != self.state.players.len()
            || self
                .state
                .players
                .iter()
                .any(|player| !configured.contains(player.id.as_str()))
        {
            return Err(EngineError::new(
                "position must configure every game player exactly once",
            ));
        }
        let active_player = self.player_index(&position.active_player_id)?;

        // Every owned card outside the sideboard is available exactly once.
        let mut pools = BTreeMap::<String, Vec<CardInstance>>::new();
        let mut definitions = BTreeMap::<(String, String), CardDefinition>::new();
        for player in &mut self.state.players {
            let pool = std::mem::take(&mut player.hand)
                .into_iter()
                .chain(std::mem::take(&mut player.library))
                .chain(std::mem::take(&mut player.battlefield))
                .chain(std::mem::take(&mut player.graveyard))
                .chain(std::mem::take(&mut player.exile))
                .chain(std::mem::take(&mut player.command_zone))
                .collect::<Vec<_>>();
            for card in &pool {
                let printed = card.printed_definition.as_ref().unwrap_or(&card.definition);
                definitions
                    .entry((card.owner.clone(), printed.id.clone()))
                    .or_insert_with(|| printed.to_definition());
            }
            pools.insert(player.id.clone(), pool);
        }
        let player_ids = self
            .state
            .players
            .iter()
            .map(|player| player.id.clone())
            .collect::<BTreeSet<_>>();

        let mut local_ids = BTreeMap::<String, String>::new();
        let mut placed = Vec::<PlacedPermanent>::new();
        // (instance id, attachment local id / attack / block) resolved below.
        let mut attachments = Vec::<(String, String)>::new();
        let mut attacks = Vec::<(String, String, String)>::new();
        let mut blocks = Vec::<(String, String)>::new();
        // Exiled adventurer cards on an adventure, with their owner.
        let mut on_adventure = Vec::<(CardInstance, String)>::new();

        for configured in &position.players {
            let zone_owner = configured.player_id.clone();
            let mut zones = BTreeMap::<&str, Vec<CardInstance>>::new();
            for (zone, cards) in [
                ("hand", &configured.hand),
                ("library", &configured.library),
                ("graveyard", &configured.graveyard),
                ("exile", &configured.exile),
                ("command", &configured.command),
                ("battlefield", &configured.battlefield),
            ] {
                let mut instances = Vec::with_capacity(cards.len());
                for entry in cards {
                    let owner_id = entry.owner_id.clone().unwrap_or_else(|| zone_owner.clone());
                    if !player_ids.contains(&owner_id) {
                        return Err(EngineError::new(format!(
                            "position card owner {owner_id} is not a game player"
                        )));
                    }
                    let (mut card, from_deck) =
                        self.take_position_card(&mut pools, &definitions, &owner_id, entry)?;
                    card.controller = if zone == "battlefield" {
                        zone_owner.clone()
                    } else {
                        owner_id.clone()
                    };
                    if let Some(local_id) = &entry.local_id {
                        if player_ids.contains(local_id) {
                            return Err(EngineError::new(format!(
                                "position local id {local_id} collides with a player id"
                            )));
                        }
                        if local_ids
                            .insert(local_id.clone(), card.instance_id.clone())
                            .is_some()
                        {
                            return Err(EngineError::new(format!(
                                "position local id {local_id} is used more than once"
                            )));
                        }
                    }
                    if zone == "battlefield" {
                        self.apply_position_permanent_state(&mut card, entry)?;
                        if from_deck {
                            // A deck card changes zone: it becomes a new object.
                            self.prepare_battlefield_entry_identity(&mut card);
                        }
                        if let Some(target) = &entry.attached_to {
                            attachments.push((card.instance_id.clone(), target.clone()));
                        }
                        if let Some(defender) = &entry.attacking {
                            attacks.push((
                                card.instance_id.clone(),
                                zone_owner.clone(),
                                defender.clone(),
                            ));
                        }
                        if let Some(attacker) = &entry.blocking {
                            blocks.push((card.instance_id.clone(), attacker.clone()));
                        }
                        placed.push(PlacedPermanent {
                            instance_id: card.instance_id.clone(),
                            publish_entry: !entry.no_enter_triggers,
                        });
                    }
                    if entry.on_adventure {
                        if !adventure::has_adventure(&card.definition) {
                            return Err(EngineError::new(format!(
                                "position card {} is on an adventure but has no linked Adventure",
                                card_label(entry)
                            )));
                        }
                        on_adventure.push((card.clone(), owner_id.clone()));
                    }
                    instances.push(card);
                }
                zones.insert(zone, instances);
            }
            let player_index = self.player_index(&zone_owner)?;
            let player = &mut self.state.players[player_index];
            player.hand = zones.remove("hand").unwrap_or_default();
            let mut library = zones.remove("library").unwrap_or_default();
            // The engine draws from the end of the library vector.
            library.reverse();
            player.library = library;
            player.graveyard = zones.remove("graveyard").unwrap_or_default();
            player.exile = zones.remove("exile").unwrap_or_default();
            player.command_zone = zones.remove("command").unwrap_or_default();
            player.battlefield = zones.remove("battlefield").unwrap_or_default();
            player.life = configured.life;
            player.has_lost = false;
            player.counters = configured.counters.clone();
            player.commander_damage.clear();
            player.mana_pool = configured
                .mana_pool
                .iter()
                .map(|symbol| FloatingMana {
                    symbol: symbol.clone(),
                    spend_restriction: None,
                })
                .collect();
            player.land_plays_remaining = 0;
        }

        for (instance_id, target) in attachments {
            let target_id = local_ids.get(&target).cloned().ok_or_else(|| {
                EngineError::new(format!("position attachment target {target} is unknown"))
            })?;
            if self.permanent_position(&target_id).is_none() {
                return Err(EngineError::new(format!(
                    "position attachment target {target} is not on the battlefield"
                )));
            }
            if target_id == instance_id {
                return Err(EngineError::new("a permanent cannot be attached to itself"));
            }
            let (player_index, card_index) = self
                .permanent_position(&instance_id)
                .expect("placed permanent is on the battlefield");
            self.state.players[player_index].battlefield[card_index].attached_to = Some(target_id);
        }

        let mut combat = CombatState::default();
        for (attacker_id, controller_id, defender) in attacks {
            let (target, defending_player_id) = if player_ids.contains(&defender) {
                (
                    TargetRef::Player {
                        player_id: defender.clone(),
                    },
                    defender,
                )
            } else {
                let defender_id = local_ids.get(&defender).cloned().ok_or_else(|| {
                    EngineError::new(format!("position attack target {defender} is unknown"))
                })?;
                let (player_index, card_index) =
                    self.permanent_position(&defender_id).ok_or_else(|| {
                        EngineError::new(format!(
                            "position attack target {defender} is not on the battlefield"
                        ))
                    })?;
                let defended = &self.state.players[player_index].battlefield[card_index];
                let defending_player_id = defended
                    .battle_protector
                    .clone()
                    .unwrap_or_else(|| defended.controller.clone());
                (
                    TargetRef::Permanent {
                        instance_id: defender_id,
                    },
                    defending_player_id,
                )
            };
            if defending_player_id == controller_id {
                return Err(EngineError::new(
                    "a position attacker cannot attack its own controller",
                ));
            }
            if controller_id != position.active_player_id {
                return Err(EngineError::new(
                    "only the active player's creatures can be attacking",
                ));
            }
            let (player_index, card_index) = self
                .permanent_position(&attacker_id)
                .expect("placed permanent is on the battlefield");
            self.state.players[player_index].battlefield[card_index]
                .flags
                .insert("attacking".to_string(), true);
            combat.attackers.push(DeclaredAttacker {
                attacker_id,
                defender: target,
                defending_player_id,
            });
        }
        for (blocker_id, attacker) in blocks {
            let attacker_id = local_ids.get(&attacker).cloned().ok_or_else(|| {
                EngineError::new(format!("position blocked attacker {attacker} is unknown"))
            })?;
            let defending_player_id = combat
                .attackers
                .iter()
                .find(|declared| declared.attacker_id == attacker_id)
                .map(|declared| declared.defending_player_id.clone())
                .ok_or_else(|| {
                    EngineError::new(format!("position blocked card {attacker} is not attacking"))
                })?;
            let (player_index, card_index) = self
                .permanent_position(&blocker_id)
                .expect("placed permanent is on the battlefield");
            let blocker = &mut self.state.players[player_index].battlefield[card_index];
            if blocker.controller != defending_player_id {
                return Err(EngineError::new(
                    "a position blocker must be controlled by the attacked player",
                ));
            }
            blocker.flags.insert("blocking".to_string(), true);
            combat.blockers.push(DeclaredBlocker {
                attacker_id,
                blocker_id,
            });
        }
        if combat.attackers.is_empty()
            && matches!(position.step, GameStep::DeclareBlockers)
            && !position.begin_step
        {
            // An empty combat has no declare-blockers priority window.
            return Err(EngineError::new(
                "a declareBlockers position needs at least one attacking creature",
            ));
        }

        let active_player_id = position.active_player_id.clone();
        let lands_played = position
            .players
            .iter()
            .find(|player| player.player_id == active_player_id)
            .map_or(0, |player| player.lands_played_this_turn);
        let land_plays = 1_i32.saturating_add(self.additional_land_play_count(&active_player_id));
        self.state.players[active_player].land_plays_remaining = land_plays
            .saturating_sub(i32::try_from(lands_played).unwrap_or(i32::MAX))
            .max(0);

        self.state.status = GameStatus::InProgress;
        self.state.turn_number = position.turn_number;
        self.state.active_player = active_player;
        self.state.priority_player = Some(active_player);
        self.state.step = position.step.clone();
        self.state.stack.clear();
        self.state.combat = combat;
        self.state.permissions.clear();
        // CR 715.3d: a card on an adventure may be cast as its creature by
        // its owner for as long as it stays in exile. The setup identity
        // update gives the card its exile incarnation after this body, so the
        // permission is bound to it then (`bind_position_permissions`).
        self.state
            .permissions
            .extend(on_adventure.iter().map(|(card, owner_id)| {
                let mut permission = adventure::adventure_cast_permission(card, owner_id);
                if let Some(fields) = permission.as_object_mut() {
                    fields.remove("zoneIdentity");
                }
                permission
            }));
        self.state.rule_modifiers.clear();
        // CR 401.2: a library's order is hidden; a player the position says
        // knows it keeps that knowledge until a change it cannot follow.
        for configured in &position.players {
            let player_index = self.player_index(&configured.player_id)?;
            let known = self.state.players[player_index]
                .library
                .iter()
                .rev()
                .map(|card| card.instance_id.clone())
                .collect::<Vec<_>>();
            let mut viewers = BTreeSet::new();
            for viewer_id in &configured.library_known_to {
                if !player_ids.contains(viewer_id) || !viewers.insert(viewer_id) {
                    return Err(EngineError::new(format!(
                        "position libraryKnownTo {viewer_id} is not a distinct game player"
                    )));
                }
                if !known.is_empty() {
                    self.state.rule_modifiers.push(json!({
                        "kind": "knownLibraryCards",
                        "playerId": configured.player_id,
                        "viewerId": viewer_id,
                        "cardInstanceIds": known,
                    }));
                }
            }
        }
        self.state.events.clear();
        self.state.outcome = None;
        self.pending_empty_draws.clear();
        self.force_end_turn = false;
        self.turn_entry = Some(TurnEntry {
            step: position.step.clone(),
            begin_step: position.begin_step || position.step == GameStep::Untap,
        });
        Ok(placed
            .into_iter()
            .filter(|permanent| permanent.publish_entry)
            .map(|permanent| permanent.instance_id)
            .collect())
    }

    /// Binds every permission a position granted to its card's final
    /// incarnation (CR 400.7), once the setup identity update has run.
    pub(in crate::engine) fn bind_position_permissions(&mut self) {
        let mut permissions = std::mem::take(&mut self.state.permissions);
        for permission in &mut permissions {
            self.bind_card_permission_to_incarnation(permission);
        }
        self.state.permissions = permissions;
    }

    fn take_position_card(
        &mut self,
        pools: &mut BTreeMap<String, Vec<CardInstance>>,
        definitions: &BTreeMap<(String, String), CardDefinition>,
        owner_id: &str,
        entry: &GamePositionCard,
    ) -> Result<(CardInstance, bool), EngineError> {
        let inline = match (&entry.definition_id, &entry.definition) {
            (Some(definition_id), None) if !entry.is_token => {
                let pool = pools.get_mut(owner_id).expect("every player has a pool");
                let index = pool
                    .iter()
                    .position(|card| {
                        card.printed_definition
                            .as_ref()
                            .unwrap_or(&card.definition)
                            .id
                            == *definition_id
                    })
                    .ok_or_else(|| {
                        EngineError::new(format!(
                            "position needs one more {definition_id} than {owner_id}'s setup deck holds"
                        ))
                    })?;
                let mut card = pool.remove(index);
                apply_card_face(&mut card, 0);
                return Ok((card, true));
            }
            (Some(definition_id), None) => definitions
                .get(&(owner_id.to_string(), definition_id.clone()))
                .cloned()
                .ok_or_else(|| {
                    EngineError::new(format!(
                        "position token {definition_id} is not in {owner_id}'s setup deck"
                    ))
                })?,
            (None, Some(definition)) => definition.clone(),
            _ => {
                return Err(EngineError::new(
                    "a position card needs exactly one of definitionId and definition",
                ));
            }
        };
        let mut definition = inline;
        adventure::restore_linked_spell_card_characteristics(&mut definition);
        definition.is_token |= entry.is_token;
        restore_printed_values(&mut definition);
        self.copy_sequence += 1;
        let mut card = CardInstance {
            instance_id: format!(
                "{owner_id}:position:{}:{}",
                self.copy_sequence, definition.id
            ),
            printed_definition: Some(definition.clone().into()),
            definition: definition.into(),
            owner: owner_id.to_string(),
            controller: owner_id.to_string(),
            tapped: false,
            summoning_sick: false,
            damage_marked: 0,
            power_modifier: 0,
            toughness_modifier: 0,
            counters: BTreeMap::new(),
            flags: BTreeMap::new(),
            battle_protector: None,
            attached_to: None,
        };
        apply_card_face(&mut card, 0);
        self.admit_new_card_carrier(&mut card)?;
        Ok((card, false))
    }

    fn apply_position_permanent_state(
        &self,
        card: &mut CardInstance,
        entry: &GamePositionCard,
    ) -> Result<(), EngineError> {
        if entry.counters.values().any(|count| *count < 0) || entry.damage < 0 {
            return Err(EngineError::new(format!(
                "position counters and damage on {} cannot be negative",
                card.definition.id
            )));
        }
        if entry.transformed && !apply_card_face(card, 1) {
            return Err(EngineError::new(format!(
                "position card {} has no back face to transform to",
                card.definition.id
            )));
        }
        card.tapped = entry.tapped;
        card.summoning_sick = entry.entered_this_turn;
        card.damage_marked = entry.damage;
        card.counters = entry
            .counters
            .iter()
            .filter(|(_, count)| **count > 0)
            .map(|(kind, count)| (kind.clone(), *count))
            .collect();
        if entry.entered_this_turn {
            card.flags.insert("enteredThisTurn".to_string(), true);
        }
        Ok(())
    }

    /// Publishes the enters-the-battlefield event of each listed permanent,
    /// in position order, so that enters triggers are put on the stack.
    pub(in crate::engine) fn publish_position_entries(&mut self, instance_ids: &[String]) {
        for instance_id in instance_ids {
            if let Some((player_index, card_index)) = self.permanent_position(instance_id) {
                let source = self.state.players[player_index].battlefield[card_index].clone();
                let entered_this_turn = source.flags.contains_key("enteredThisTurn");
                self.publish_prepared_enter_battlefield_triggers(&source);
                if !entered_this_turn
                    && let Some((player_index, card_index)) = self.permanent_position(instance_id)
                {
                    self.state.players[player_index].battlefield[card_index]
                        .flags
                        .remove("enteredThisTurn");
                }
            }
        }
        self.record_event(
            "gamePositionConfigured",
            Some(self.state.players[self.state.active_player].id.clone()),
            None,
            json!({
                "step": self.state.step,
                "turnNumber": self.state.turn_number,
                "enteredPermanentCount": instance_ids.len(),
            }),
        );
    }
}

fn validate_position_shape(position: &GamePosition) -> Result<(), EngineError> {
    if position.turn_number == 0 {
        return Err(EngineError::new("position turnNumber must be positive"));
    }
    if position.step == GameStep::CombatDamage {
        return Err(EngineError::new(
            "a position cannot start in the combat damage step",
        ));
    }
    let combat_step = matches!(
        position.step,
        GameStep::DeclareAttackers | GameStep::DeclareBlockers
    );
    for player in &position.players {
        for (zone, cards) in [
            ("hand", &player.hand),
            ("library", &player.library),
            ("graveyard", &player.graveyard),
            ("exile", &player.exile),
            ("command", &player.command),
        ] {
            if let Some(card) = cards.iter().find(|card| has_permanent_state(card)) {
                return Err(EngineError::new(format!(
                    "position card {} in {zone} has battlefield-only fields",
                    card_label(card)
                )));
            }
            if let Some(card) = cards
                .iter()
                .find(|card| card.on_adventure && zone != "exile")
            {
                return Err(EngineError::new(format!(
                    "position card {} in {zone} cannot be on an adventure; only an exiled card is",
                    card_label(card)
                )));
            }
        }
        if let Some(card) = player.battlefield.iter().find(|card| card.on_adventure) {
            return Err(EngineError::new(format!(
                "position card {} in battlefield cannot be on an adventure; only an exiled card is",
                card_label(card)
            )));
        }
        for card in &player.battlefield {
            if card.attacking.is_some() && !combat_step {
                return Err(EngineError::new(format!(
                    "position card {} is attacking outside the declare attackers or blockers step",
                    card_label(card)
                )));
            }
            if card.attacking.is_some()
                && position.step == GameStep::DeclareAttackers
                && position.begin_step
            {
                return Err(EngineError::new(
                    "attackers are declared when a declareAttackers step begins; set beginStep false to list them",
                ));
            }
            if card.blocking.is_some()
                && (position.step != GameStep::DeclareBlockers || position.begin_step)
            {
                return Err(EngineError::new(format!(
                    "position card {} can block only in a declareBlockers step that has begun",
                    card_label(card)
                )));
            }
        }
    }
    Ok(())
}

fn has_permanent_state(card: &GamePositionCard) -> bool {
    card.owner_id.is_some()
        || card.tapped
        || !card.counters.is_empty()
        || card.damage != 0
        || card.attached_to.is_some()
        || card.is_token
        || card.entered_this_turn
        || card.no_enter_triggers
        || card.transformed
        || card.attacking.is_some()
        || card.blocking.is_some()
}

fn card_label(card: &GamePositionCard) -> String {
    card.local_id
        .clone()
        .or_else(|| card.definition_id.clone())
        .or_else(|| {
            card.definition
                .as_ref()
                .map(|definition| definition.id.clone())
        })
        .unwrap_or_default()
}
