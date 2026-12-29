//! Declare-blockers step: blocking legality and legal blocker actions.

use super::super::*;

impl GameEngine {
    pub fn can_block(&self, blocker: &CardInstance, attacker: &CardInstance) -> bool {
        // A creature that can't block blocks no attacker (CR 509.1b).
        if self.permanent_has_keyword(blocker, "cantBlock")
            || self.permanent_has_keyword(attacker, "cantBeBlocked")
        {
            return false;
        }
        // An evaluation error keeps the restriction in force (fail closed).
        if self
            .defending_player_forbids_block(blocker, attacker)
            .unwrap_or(true)
        {
            return false;
        }
        let evades_flying = self.permanent_has_keyword(attacker, "flying")
            && !self.permanent_has_keyword(blocker, "flying")
            && !self.permanent_has_keyword(blocker, "reach");
        let shadow_mismatch = self.permanent_has_keyword(attacker, "shadow")
            != self.permanent_has_keyword(blocker, "shadow");
        let defending_player_index = self
            .state
            .combat
            .attackers
            .iter()
            .find(|assignment| assignment.attacker_id == attacker.instance_id)
            .and_then(|assignment| self.player_index(&assignment.defending_player_id).ok());
        let landwalk_evasion = landwalk::landwalk_keywords()
            .iter()
            .any(|(keyword, subtype)| {
                self.permanent_has_keyword(attacker, keyword)
                    && !self.block_evasion_ignored(attacker, keyword)
                    && defending_player_index.is_some_and(|player_index| {
                        self.state.players[player_index]
                            .battlefield
                            .iter()
                            .any(|permanent| {
                                self.permanent_matches_effective_filter(
                                    permanent,
                                    &json!({ "kind": "subtypeContains", "value": subtype }),
                                )
                            })
                    })
            });
        // CR 702.14c: landwalk over a typed land predicate.
        let landwalk_evasion =
            landwalk_evasion || self.qualified_landwalk_evasion(attacker, defending_player_index);
        let fear_evasion = self.permanent_has_keyword(attacker, "fear")
            && !has_card_type(&blocker.definition, "Artifact")
            && !card_color_symbols(&blocker.definition).contains("B");
        let horsemanship_evasion = self.permanent_has_keyword(attacker, "horsemanship")
            && !self.permanent_has_keyword(blocker, "horsemanship");
        let attacker_colors = card_color_symbols(&attacker.definition);
        let blocker_colors = card_color_symbols(&blocker.definition);
        let intimidate_evasion = self.permanent_has_keyword(attacker, "intimidate")
            && !has_card_type(&blocker.definition, "Artifact")
            && attacker_colors.is_disjoint(&blocker_colors);
        let skulk_evasion = self.permanent_has_keyword(attacker, "skulk")
            && self.current_power(blocker) > self.current_power(attacker);
        let ring_evasion = self.ring_bearer_level(attacker) >= 1
            && self.current_power(blocker) > self.current_power(attacker);
        let protected_from_blocker = self
            .permanent_is_protected_from_card(attacker, &blocker.definition)
            || self.permanent_is_protected_from_player(attacker, &blocker.controller)
            || (attacker.controller != blocker.controller
                && self.permanent_has_keyword(attacker, "protectionFromOpponents"));
        let lower_power_restricted =
            self.shared_battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    value_kind(modifier) == Some("blockByLowerPowerRestriction")
                        && source.instance_id == attacker.instance_id
                        && self.current_power(blocker) < self.current_power(attacker)
                });
        let prohibited_by_static =
            self.shared_battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    value_kind(modifier) == Some("blockRestriction")
                        && self.block_restriction_selector_matches(
                            source,
                            &modifier["attackers"],
                            attacker,
                        )
                        && self.block_restriction_selector_matches(
                            source,
                            &modifier["blockers"],
                            blocker,
                        )
                });
        let prohibited_by_quasit = self.goad_source_for(blocker).is_some()
            && self
                .shared_battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    value_kind(modifier) == Some("goadedOpponentsCantBlock")
                        && source.controller != blocker.controller
                });
        let prohibited_by_monocolored =
            self.shared_battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    value_kind(modifier) == Some("cantBeBlockedByMonocolored")
                        && source.controller == attacker.controller
                        && self.permanent_matches_effective_filter(attacker, &modifier["where"])
                        && self.permanent_color_symbols(blocker).len() == 1
                });
        let prohibited_by_kulrath = blocker.counters.values().any(|count| *count > 0)
            && self
                .shared_battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    source.controller != blocker.controller
                        && value_kind(modifier) == Some("eccStaticAbility")
                        && modifier["ability"].as_str()
                            == Some("kulrathCounteredCreaturesCantAttackOrBlock")
                });
        !evades_flying
            && !shadow_mismatch
            && !landwalk_evasion
            && !fear_evasion
            && !horsemanship_evasion
            && !intimidate_evasion
            && !skulk_evasion
            && !ring_evasion
            && !protected_from_blocker
            && !lower_power_restricted
            && !prohibited_by_static
            && !prohibited_by_quasit
            && !prohibited_by_monocolored
            && !prohibited_by_kulrath
    }

    pub(in crate::engine) fn deals_combat_damage_in_step(
        &self,
        card: &CardInstance,
        step: CombatDamageStep,
    ) -> bool {
        if self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("assignsNoCombatDamage")
                && modifier["cardInstanceId"].as_str() == Some(card.instance_id.as_str())
        }) || self.permanent_has_keyword(card, "assignsNoCombatDamage")
        {
            return false;
        }
        match step {
            CombatDamageStep::All => true,
            CombatDamageStep::FirstStrike => {
                self.permanent_has_keyword(card, "firstStrike")
                    || self.permanent_has_keyword(card, "doubleStrike")
            }
            CombatDamageStep::Normal => {
                !self.permanent_has_keyword(card, "firstStrike")
                    || self.permanent_has_keyword(card, "doubleStrike")
            }
        }
    }

    pub(in crate::engine) fn combat_has_first_strike(
        &self,
        attacks: &BTreeMap<String, AttackAssignment>,
        blocks: &BTreeMap<String, Vec<String>>,
    ) -> bool {
        attacks
            .keys()
            .chain(blocks.values().flatten())
            .filter_map(|instance_id| {
                self.permanent_position(instance_id)
                    .map(|(player_index, card_index)| {
                        &self.state.players[player_index].battlefield[card_index]
                    })
            })
            .any(|card| {
                self.permanent_has_keyword(card, "firstStrike")
                    || self.permanent_has_keyword(card, "doubleStrike")
            })
    }

    pub(in crate::engine) fn legal_blocker_actions(
        &self,
        defending_index: usize,
        attackers: &[String],
        used_blockers: &BTreeSet<String>,
        blocks: &BTreeMap<String, Vec<String>>,
    ) -> Vec<LegalAction> {
        // One unchanged board for every blocker's checks (see
        // `statics::StaticModifierFrame`).
        let _static_modifier_frame = statics::StaticModifierFrame::enter(self);
        let defender = &self.state.players[defending_index];
        let active = &self.state.players[self.state.active_player];
        // CR 509.1b: an attacker blocked by fewer creatures than its minimum
        // (two with menace) must receive more blockers before anything else.
        let incomplete_menace_attackers = blocks
            .iter()
            .filter(|(attacker_id, blockers)| {
                !blockers.is_empty()
                    && active
                        .battlefield
                        .iter()
                        .find(|card| card.instance_id.as_str() == attacker_id.as_str())
                        .is_some_and(|attacker| blockers.len() < self.minimum_blockers(attacker))
            })
            .map(|(attacker_id, _)| attacker_id.as_str())
            .collect::<BTreeSet<_>>();
        let mut actions = Vec::new();
        for blocker in defender.battlefield.iter().filter(|card| {
            self.permanent_is_creature(card)
                && !card.tapped
                && !self.permanent_has_keyword(card, "cantBlock")
                && self.blocker_has_capacity(card, blocks)
                && (used_blockers.contains(&card.instance_id)
                    || used_blockers.len() < self.combat_participant_limit("block"))
        }) {
            for attacker_id in attackers {
                if !incomplete_menace_attackers.is_empty()
                    && !incomplete_menace_attackers.contains(attacker_id.as_str())
                {
                    continue;
                }
                let Some(attacker) = active
                    .battlefield
                    .iter()
                    .find(|card| card.instance_id == *attacker_id)
                else {
                    continue;
                };
                if !self.can_block(blocker, attacker)
                    || self.block_pair_excluded(blocker, attacker_id, attackers, blocks)
                {
                    continue;
                }
                let existing_blocker_count = blocks.get(attacker_id).map_or(0, Vec::len);
                let minimum_blockers = self.minimum_blockers(attacker);
                // CR 509.1b-c: no block is offered once the attacker has its
                // most blockers, nor when its fewest exceeds its most (menace
                // with "can't be blocked by more than one creature"): no
                // complete declaration could contain that block.
                if self.maximum_blockers(attacker).is_some_and(|maximum| {
                    existing_blocker_count >= maximum || minimum_blockers > maximum
                }) {
                    continue;
                }
                // The attacker still short of its fewest blockers after this
                // one needs enough other creatures able to join it, within
                // the declaration's participant limit (CR 509.1c).
                let still_needed = minimum_blockers.saturating_sub(existing_blocker_count + 1);
                if still_needed > 0 {
                    let (declared_partners, new_partners) = defender
                        .battlefield
                        .iter()
                        .filter(|other| {
                            other.instance_id != blocker.instance_id
                                && self.permanent_is_creature(other)
                                && !other.tapped
                                && !self.permanent_has_keyword(other, "cantBlock")
                                && !blocks
                                    .get(attacker_id)
                                    .is_some_and(|blockers| blockers.contains(&other.instance_id))
                                && self.blocker_has_capacity(other, blocks)
                                && self.can_block(other, attacker)
                        })
                        .fold((0_usize, 0_usize), |(declared, new), other| {
                            if used_blockers.contains(&other.instance_id) {
                                (declared + 1, new)
                            } else {
                                (declared, new + 1)
                            }
                        });
                    let participants_after = used_blockers.len()
                        + usize::from(!used_blockers.contains(&blocker.instance_id));
                    let free_slots = self
                        .combat_participant_limit("block")
                        .saturating_sub(participants_after);
                    if declared_partners + new_partners.min(free_slots) < still_needed {
                        continue;
                    }
                }
                let mut targets = BTreeMap::new();
                targets.insert(
                    "attacker".to_string(),
                    TargetRef::Permanent {
                        instance_id: attacker.instance_id.clone(),
                    },
                );
                actions.push(LegalAction {
                    id: format!("block:{}:{}", blocker.instance_id, attacker.instance_id),
                    kind: ActionKind::DeclareBlocker,
                    player_id: defender.id.clone(),
                    label: format!(
                        "Block {} with {}",
                        attacker.definition.name, blocker.definition.name
                    ),
                    card_instance_id: Some(blocker.instance_id.clone()),
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::new(),
                    targets,
                    target_order: vec!["attacker".to_string()],
                    attacker_id: Some(attacker.instance_id.clone()),
                    blocker_id: Some(blocker.instance_id.clone()),
                });
            }
        }
        self.retain_lone_block_partners(
            defending_index,
            attackers,
            used_blockers,
            blocks,
            &mut actions,
        );
        let must_block_available = attackers.iter().any(|attacker_id| {
            active
                .battlefield
                .iter()
                .find(|attacker| attacker.instance_id == *attacker_id)
                .is_some_and(|attacker| {
                    let needs_one = self.permanent_has_keyword(attacker, "mustBeBlockedIfAble")
                        && blocks.get(attacker_id).is_none_or(Vec::is_empty);
                    let needs_every = self.permanent_has_keyword(attacker, "allMustBlockIfAble");
                    (needs_one || needs_every)
                        && defender.battlefield.iter().any(|blocker| {
                            self.permanent_is_creature(blocker)
                                && !blocker.tapped
                                && !self.permanent_has_keyword(blocker, "cantBlock")
                                && !used_blockers.contains(&blocker.instance_id)
                                && self.can_block(blocker, attacker)
                        })
                })
        });
        // CR 509.1c: a creature that blocks each combat if able must block
        // while any declaration this step still offers it a legal block.
        let required_blocker_available = actions.iter().any(|action| {
            action.blocker_id.as_deref().is_some_and(|blocker_id| {
                defender
                    .battlefield
                    .iter()
                    .find(|card| card.instance_id == blocker_id)
                    .is_some_and(|card| self.permanent_has_keyword(card, "blockEachCombatIfAble"))
                    && !used_blockers.contains(blocker_id)
            })
        });
        if incomplete_menace_attackers.is_empty()
            && !must_block_available
            && !required_blocker_available
            && !self.block_requirement_pending(defending_index, attackers, blocks, &actions)
            && !self.lone_blocker_pending(used_blockers, &defender.battlefield)
        {
            actions.push(LegalAction {
                id: format!("finishBlockers:{}:{}", self.state.turn_number, defender.id),
                kind: ActionKind::FinishBlockers,
                player_id: defender.id.clone(),
                label: "Finish declaring blockers".to_string(),
                card_instance_id: None,
                payment_sources: Vec::new(),
                decisions: BTreeMap::new(),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            });
        }
        actions
    }
}
