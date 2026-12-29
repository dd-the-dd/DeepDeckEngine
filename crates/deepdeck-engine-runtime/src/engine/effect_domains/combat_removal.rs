//! `remove OBJECT from combat` (CR 506.4): the permanent stops being an
//! attacking or blocking creature. A removed attacker deals and is dealt no
//! combat damage; a creature it was blocked by stays blocking nothing. An
//! attacker whose blocker is removed remains blocked (CR 509.1h).
//! `OBJECT becomes blocked` (CR 509.1h) makes a declared attacker a blocked
//! creature without a blocker: it assigns combat damage to no one unless a
//! rule lets it assign that damage otherwise.
//! A departed combatant's record stays readable as last known information
//! (a ninjutsu entry reads what the returned creature was attacking). It ends
//! when the card enters the battlefield again: that is a new object (CR
//! 400.7), which never attacked, blocked or was attacked.
//! `None`/`Ok(false)` means not handled; `Some(false)` means recognized but invalid.
use super::super::*;

/// The rules-state kind recording a removal until `run_combat` drops the
/// permanent from its declared attacks and blocks.
const REMOVED_FROM_COMBAT: &str = "removedFromCombat";
/// The rules-state kind recording an attacker an effect made blocked.
const BECAME_BLOCKED: &str = "becameBlockedByEffect";

/// Whether a rules-state entry of this module ends with the combat phase.
pub(in crate::engine) fn ends_with_combat(modifier: &Value) -> bool {
    matches!(
        value_kind(modifier),
        Some(REMOVED_FROM_COMBAT | BECAME_BLOCKED)
    )
}

pub(super) fn supports_effect(effect: &Value) -> Option<bool> {
    Some(match value_kind(effect) {
        Some("removeFromCombat" | "becomeBlocked") => {
            target_reference_supported(&effect["permanent"])
                || object_expression_supported(&effect["permanent"])
        }
        _ => false,
    })
}

impl GameEngine {
    pub(super) fn execute_combat_removal_domain(
        &mut self,
        effect: &Value,
        _next_effect: Option<&Value>,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        _provider: &mut dyn DecisionProvider,
    ) -> Result<bool, EngineError> {
        let block = match value_kind(effect) {
            Some("removeFromCombat") => false,
            Some("becomeBlocked") => true,
            _ => {
                return Err(EngineError::new(format!(
                    "unsupported effect reached execution: {}",
                    value_kind(effect).unwrap_or("missingKind")
                )));
            }
        };
        let mut instance_ids = self
            .resolve_runtime_object_ids(&effect["permanent"], stack_object, bindings, decisions)
            .unwrap_or_default();
        if instance_ids.is_empty()
            && let Some(TargetRef::Permanent { instance_id }) =
                self.resolve_target(&effect["permanent"], stack_object, bindings)
        {
            instance_ids.push(instance_id);
        }
        for instance_id in instance_ids {
            if block {
                // CR 702.22i: the whole band becomes blocked.
                for member in self.attacking_band_of(&instance_id) {
                    self.make_attacker_blocked(&member);
                }
            } else {
                self.remove_permanent_from_combat(&instance_id);
            }
        }
        Ok(true)
    }

    /// CR 509.1h: a declared attacker becomes blocked although no creature
    /// blocks it. A permanent that is not attacking is unchanged.
    fn make_attacker_blocked(&mut self, instance_id: &str) {
        let Some((player_index, card_index)) = self.permanent_position(instance_id) else {
            return;
        };
        let attacking = self
            .state
            .combat
            .attackers
            .iter()
            .any(|attacker| attacker.attacker_id == instance_id);
        if !attacking || self.became_blocked_by_effect(instance_id) {
            return;
        }
        self.state.rule_modifiers.push(json!({
            "kind": BECAME_BLOCKED,
            "cardInstanceId": instance_id,
            "turn": self.state.turn_number,
        }));
        let controller = self.state.players[player_index].battlefield[card_index]
            .controller
            .clone();
        self.record_event(
            "attackerBecameBlocked",
            Some(controller),
            Some(instance_id.to_string()),
            json!({}),
        );
    }

    /// Whether an effect made this attacker blocked during this turn's
    /// combat (CR 509.1h); it stays blocked for the rest of the combat.
    pub(in crate::engine) fn became_blocked_by_effect(&self, instance_id: &str) -> bool {
        let turn = u64::from(self.state.turn_number);
        self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some(BECAME_BLOCKED)
                && modifier["turn"].as_u64() == Some(turn)
                && modifier["cardInstanceId"].as_str() == Some(instance_id)
        })
    }

    /// CR 506.4: the permanent is no longer an attacking, blocking or
    /// attacked permanent. A permanent not in combat is unchanged.
    pub(in crate::engine) fn remove_permanent_from_combat(&mut self, instance_id: &str) {
        let Some((player_index, card_index)) = self.permanent_position(instance_id) else {
            return;
        };
        let permanent = &mut self.state.players[player_index].battlefield[card_index];
        let controller = permanent.controller.clone();
        let attacking = permanent.flags.remove("attacking").unwrap_or(false);
        let blocking = permanent.flags.remove("blocking").unwrap_or(false);
        let recorded = self.end_combat_records(instance_id);
        if !(attacking || blocking || recorded) {
            return;
        }
        self.record_event(
            "removedFromCombat",
            Some(controller),
            Some(instance_id.to_string()),
            json!({}),
        );
    }

    /// Ends the attack and block records of one object id, and reports
    /// whether it had any. A creature it was blocking stays blocked (CR
    /// 509.1h); a creature attacking it stays an attacking creature that
    /// attacks nothing (CR 506.4c). Every entry to the battlefield calls it,
    /// for the records of the object the card was before.
    pub(in crate::engine) fn end_combat_records(&mut self, instance_id: &str) -> bool {
        let combat = &mut self.state.combat;
        let mut attacked = false;
        for attack in &mut combat.attackers {
            if let TargetRef::Permanent {
                instance_id: defender,
            } = &mut attack.defender
                && defender == instance_id
            {
                // No object has this id, so nothing reads the attack as one
                // on the permanent, or on its next incarnation.
                *defender = format!("removedFromCombat:{instance_id}");
                attacked = true;
            }
        }
        let was_blocking = combat
            .blockers
            .iter()
            .filter(|block| block.blocker_id == instance_id)
            .map(|block| block.attacker_id.clone())
            .collect::<Vec<_>>();
        let was_attacking = combat
            .attackers
            .iter()
            .any(|attack| attack.attacker_id == instance_id);
        if !was_attacking && was_blocking.is_empty() {
            return attacked;
        }
        combat
            .attackers
            .retain(|attack| attack.attacker_id != instance_id);
        // CR 702.22f: it also leaves its band.
        for band in &mut combat.bands {
            band.retain(|member| member != instance_id);
        }
        combat.bands.retain(|band| band.len() > 1);
        combat
            .blockers
            .retain(|block| block.blocker_id != instance_id && block.attacker_id != instance_id);
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some(BECAME_BLOCKED)
                || modifier["cardInstanceId"].as_str() != Some(instance_id)
        });
        let turn = self.state.turn_number;
        self.state.rule_modifiers.push(json!({
            "kind": REMOVED_FROM_COMBAT,
            "cardInstanceId": instance_id,
            "turn": turn,
        }));
        for attacker_id in was_blocking {
            // A block no event declared (a configured position, a token put
            // onto the battlefield blocking) leaves no other trace.
            let still_blocked =
                self.permanent_position(&attacker_id)
                    .is_none_or(|(player_index, card_index)| {
                        self.permanent_is_blocked(
                            &self.state.players[player_index].battlefield[card_index],
                        )
                    });
            if !still_blocked {
                self.state.rule_modifiers.push(json!({
                    "kind": BECAME_BLOCKED,
                    "cardInstanceId": attacker_id,
                    "turn": turn,
                }));
            }
        }
        true
    }

    /// CR 506.4: an attacking or blocking permanent that stopped being a
    /// creature, and an attacked permanent that stopped being a planeswalker
    /// or battle, leave combat.
    pub(in crate::engine) fn remove_ineligible_permanents_from_combat(&mut self) {
        if self.state.combat.attackers.is_empty() {
            return;
        }
        let combat = &self.state.combat;
        let lacks_types = |instance_id: &str, card_types: &[&str]| {
            self.permanent_position(instance_id)
                .is_some_and(|(player_index, card_index)| {
                    let permanent = &self.state.players[player_index].battlefield[card_index];
                    !card_types
                        .iter()
                        .any(|card_type| self.permanent_has_card_type(permanent, card_type))
                })
        };
        let combatants = combat
            .attackers
            .iter()
            .map(|attack| attack.attacker_id.as_str())
            .chain(
                combat
                    .blockers
                    .iter()
                    .map(|block| block.blocker_id.as_str()),
            )
            .filter(|instance_id| lacks_types(instance_id, &["Creature"]));
        let attacked = combat
            .attackers
            .iter()
            .filter_map(|attack| match &attack.defender {
                TargetRef::Permanent { instance_id } => Some(instance_id.as_str()),
                _ => None,
            })
            .filter(|instance_id| lacks_types(instance_id, &["Planeswalker", "Battle"]));
        let removed = combatants
            .chain(attacked)
            .map(ToOwned::to_owned)
            .collect::<BTreeSet<_>>();
        for instance_id in removed {
            self.remove_permanent_from_combat(&instance_id);
        }
    }

    /// Brings the attacks and blocks `run_combat` holds up to date with the
    /// combat state. A removed attacker leaves the attacks and its blocks; a
    /// removed blocker leaves the blocks of its attacker, which stays
    /// blocked. An attacker an effect made blocked enters the blocks with no
    /// blocker. A permanent put onto the battlefield attacking (CR 508.4)
    /// enters the attacks, also when an earlier object of the same card left
    /// them.
    pub(in crate::engine) fn prune_removed_from_combat(
        &mut self,
        attacks: &mut BTreeMap<String, AttackAssignment>,
        blocks: &mut BTreeMap<String, Vec<String>>,
    ) {
        let turn = u64::from(self.state.turn_number);
        let mut removed = BTreeSet::new();
        // Each removal is applied once: the same card may enter attacking
        // later in this combat.
        self.state.rule_modifiers.retain(|modifier| {
            if value_kind(modifier) != Some(REMOVED_FROM_COMBAT) {
                return true;
            }
            if modifier["turn"].as_u64() == Some(turn)
                && let Some(instance_id) = modifier["cardInstanceId"].as_str()
            {
                removed.insert(instance_id.to_string());
            }
            false
        });
        if !removed.is_empty() {
            attacks.retain(|attacker_id, _| !removed.contains(attacker_id));
            blocks.retain(|attacker_id, _| !removed.contains(attacker_id));
            for blockers in blocks.values_mut() {
                blockers.retain(|blocker_id| !removed.contains(blocker_id));
            }
        }
        for attack in &self.state.combat.attackers {
            attacks.insert(
                attack.attacker_id.clone(),
                AttackAssignment {
                    defender: attack.defender.clone(),
                    defending_player_id: attack.defending_player_id.clone(),
                },
            );
        }
        for attacker_id in attacks.keys() {
            if self.became_blocked_by_effect(attacker_id) {
                blocks.entry(attacker_id.clone()).or_default();
            }
        }
    }
}
