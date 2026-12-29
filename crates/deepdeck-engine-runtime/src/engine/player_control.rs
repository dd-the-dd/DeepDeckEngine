//! Controlling another player (CR 724): when a control begins and ends. What
//! it means, who makes the controlled player's decisions, is read from the
//! `playerControl` records by `GameState::deciding_player_id`.
//!
//! `controlPlayer { player, window: "nextTurn" | "nextCombatPhase",
//! extraTurnAfter? }` waits for the next turn the player actually takes (CR
//! 724.1b), or the next combat phase of a turn of theirs, and lasts exactly
//! that long. With `extraTurnAfter` the player takes an extra turn after the
//! controlled one.
//!
//! `controlSearchingPlayers { players }` (Opposition Agent) lasts while one of
//! those players searches their own library (CR 724.2, 701.23a), and
//! `exileCardsFoundInLibrary { players, spendManaAsThough? }` exiles what they
//! find: the source's controller may play those cards for as long as they
//! remain exiled. The rest of the searching effect finds nothing to move.
use super::*;
use deepdeck_engine_state::{PLAYER_CONTROL, player_control_record};

const NEXT_TURN: &str = "nextTurn";
const NEXT_COMBAT_PHASE: &str = "nextCombatPhase";
const LIBRARY_SEARCH: &str = "librarySearch";

pub(super) fn control_player_supported(effect: &Value) -> bool {
    player_reference_supported(&effect["player"])
        && matches!(
            effect["window"].as_str(),
            Some(NEXT_TURN | NEXT_COMBAT_PHASE)
        )
        && effect
            .get("extraTurnAfter")
            .is_none_or(|extra| extra.is_boolean() && effect["window"].as_str() == Some(NEXT_TURN))
}

pub(super) fn exile_found_cards_supported(modifier: &Value) -> bool {
    life::prohibited_player_set_supported(&modifier["players"])
        && modifier
            .get("spendManaAsThough")
            .is_none_or(mana_spending_policy::spend_as_though_supported)
}

/// A search of their own library by a player whose search or finds an
/// Opposition Agent reads.
pub(super) struct ControlledSearch {
    searcher_id: String,
    /// The source that exiles the found cards and the modifier that says so.
    exiler: Option<(CardInstance, Value)>,
}

/// Whether a control record is of `window`.
fn is_control_of(record: &Value, window: &str) -> bool {
    value_kind(record) == Some(PLAYER_CONTROL) && record["window"].as_str() == Some(window)
}

/// The place of a permanent's static control among the controls created (CR
/// 724.1a): the clock value of its battlefield incarnation, doubled so that
/// an effect created later at the same clock value follows it.
fn static_control_order(source: &CardInstance) -> u64 {
    // `object:incarnation:CLOCK:INSTANCE` (`object_identity.rs`).
    GameEngine::tracked_zone_identity(source)
        .and_then(|identity| identity.split(':').nth(2)?.parse::<u64>().ok())
        .unwrap_or(0)
        * 2
}

impl GameEngine {
    /// `controlPlayer`: the control waits for its turn or combat phase.
    pub(super) fn gain_control_of_player(
        &mut self,
        effect: &Value,
        player_id: &str,
        stack_object: &StackObject,
    ) {
        let window = effect["window"].as_str().unwrap_or(NEXT_TURN);
        let mut record = player_control_record(
            &stack_object.controller,
            player_id,
            window,
            true,
            self.state.battlefield_incarnation_sequence as u64 * 2 + 1,
        );
        if effect["extraTurnAfter"].as_bool() == Some(true) {
            record["extraTurnAfter"] = Value::Bool(true);
        }
        self.state.rule_modifiers.push(record);
        self.record_event(
            "playerControlGained",
            Some(stack_object.controller.clone()),
            Some(stack_object.card.instance_id.clone()),
            json!({ "playerId": player_id, "window": window }),
        );
    }

    /// The turn after the current one is `player_id`'s and is taken: the
    /// controls of the turn that ended are over (CR 724.1), those waiting for
    /// this player's next turn apply, and each extra turn one of them gives
    /// follows it.
    pub(super) fn begin_controlled_turn(&mut self, player_id: &str) {
        let mut extra_turns = 0;
        self.state.rule_modifiers.retain_mut(|record| {
            if !is_control_of(record, NEXT_TURN) {
                return true;
            }
            if record["pending"].as_bool() != Some(true) {
                return false;
            }
            if record["playerId"].as_str() == Some(player_id) {
                record["pending"] = Value::Bool(false);
                extra_turns += usize::from(record["extraTurnAfter"].as_bool() == Some(true));
            }
            true
        });
        // The caller numbers the turn that begins now.
        let turn_number = self.state.turn_number + 1;
        for _ in 0..extra_turns {
            self.state.rule_modifiers.push(json!({
                "kind": "extraTurnForPlayer",
                "playerId": player_id,
                "afterTurn": turn_number,
            }));
        }
    }

    /// The step just changed. A combat phase that begins ends the controls of
    /// the previous one and starts those waiting for the active player's next
    /// one; any step outside combat ends them.
    pub(super) fn update_controlled_combat_phase(&mut self) {
        let begins = match self.state.step {
            GameStep::DeclareAttackers | GameStep::DeclareBlockers | GameStep::CombatDamage => {
                return;
            }
            GameStep::BeginningOfCombat => true,
            _ => false,
        };
        if !self
            .state
            .rule_modifiers
            .iter()
            .any(|record| is_control_of(record, NEXT_COMBAT_PHASE))
        {
            return;
        }
        let active_player_id = self.state.players[self.state.active_player].id.clone();
        self.state.rule_modifiers.retain_mut(|record| {
            if !is_control_of(record, NEXT_COMBAT_PHASE) {
                return true;
            }
            if record["pending"].as_bool() != Some(true) {
                return false;
            }
            if begins && record["playerId"].as_str() == Some(active_player_id.as_str()) {
                record["pending"] = Value::Bool(false);
            }
            true
        });
    }

    /// The instruction about to run is a player's search of their own library:
    /// the controls and the exile that apply while they search begin.
    pub(super) fn begin_controlled_search(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Option<ControlledSearch> {
        if value_kind(effect) != Some("chooseCards")
            || value_kind(&effect["selection"]) == Some("random")
        {
            return None;
        }
        let searched = hidden_visibility::searched_hidden_zone_references(effect)
            .into_iter()
            .filter(|zone| value_kind(zone) == Some("library"))
            .collect::<Vec<_>>();
        if searched.is_empty() {
            return None;
        }
        let searcher_id = self.resolve_player(&effect["player"], stack_object, bindings)?;
        let own_library = searched.into_iter().any(|zone| match zone.get("player") {
            Some(player) => {
                self.resolve_player(player, stack_object, bindings).as_ref() == Some(&searcher_id)
            }
            None => true,
        });
        if !own_library {
            return None;
        }
        let statics = self.shared_battlefield_static_modifiers();
        let applying = |kind: &str| {
            statics
                .iter()
                .filter(|(source, modifier)| {
                    value_kind(modifier) == Some(kind)
                        && self.event_player_reference_matches(
                            &modifier["players"],
                            source,
                            &searcher_id,
                        )
                })
                .cloned()
                .collect::<Vec<_>>()
        };
        let controls = applying("controlSearchingPlayers");
        // Found cards are exiled once; the latest such source keeps them.
        let exiler = applying("exileCardsFoundInLibrary")
            .into_iter()
            .max_by_key(|(source, _)| static_control_order(source));
        if controls.is_empty() && exiler.is_none() {
            return None;
        }
        for (source, _) in controls {
            self.state.rule_modifiers.push(player_control_record(
                &source.controller,
                &searcher_id,
                LIBRARY_SEARCH,
                false,
                static_control_order(&source),
            ));
        }
        Some(ControlledSearch {
            searcher_id,
            exiler,
        })
    }

    /// The search of [`Self::begin_controlled_search`] found its cards: the
    /// control ends and the cards found in the library are exiled, out of
    /// reach of the instructions that would have moved them (CR 400.7).
    pub(super) fn finish_controlled_search(
        &mut self,
        search: Option<ControlledSearch>,
        effect: &Value,
        decisions: &mut BTreeMap<String, Value>,
    ) -> Result<(), EngineError> {
        let Some(search) = search else {
            return Ok(());
        };
        self.state.rule_modifiers.retain(|record| {
            !(is_control_of(record, LIBRARY_SEARCH)
                && record["playerId"].as_str() == Some(search.searcher_id.as_str()))
        });
        let (Some((source, modifier)), Some(found)) = (
            search.exiler,
            effect["id"]
                .as_str()
                .and_then(|id| decisions.get_mut(id))
                .and_then(Value::as_array_mut),
        ) else {
            return Ok(());
        };
        let mut exiled = Vec::new();
        for card in std::mem::take(found) {
            let instance_id = card.as_str().unwrap_or_default().to_string();
            if self.move_card_to_exile(
                &instance_id,
                "library",
                &search.searcher_id,
                "foundWhileSearching",
            )? {
                exiled.push(instance_id);
            } else {
                // Found in another searched zone.
                found.push(card);
            }
        }
        for instance_id in exiled {
            let mut permission = json!({
                "action": "play",
                "cardInstanceId": instance_id,
                "normalCostsApply": true,
                "normalTimingApplies": true,
                "playerId": source.controller,
                "sourceCardInstanceId": source.instance_id,
                "whileInZone": "exile",
                "sourceZone": "exile",
            });
            if let Some(allowance) = modifier.get("spendManaAsThough") {
                permission["spendManaAsThough"] = allowance.clone();
            }
            self.bind_card_permission_to_incarnation(&mut permission);
            self.state.permissions.push(permission.clone());
            self.record_event(
                "permissionGranted",
                Some(source.controller.clone()),
                Some(instance_id),
                permission,
            );
        }
        Ok(())
    }
}
