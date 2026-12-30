//! Declare-attackers step: legal attacker actions and attack declarations.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn clear_combat_state(&mut self) {
        self.state.combat = CombatState::default();
        self.state.rule_modifiers.retain(|modifier| {
            value_kind(modifier) != Some("delayedCombatDamageTrigger")
                && !combat_requirements::ends_with_combat(modifier)
                && !effect_domains::combat_removal_ends_with_combat(modifier)
        });
        for player in &mut self.state.players {
            for permanent in &mut player.battlefield {
                permanent.flags.remove("attacking");
                permanent.flags.remove("blocking");
            }
        }
    }

    pub(in crate::engine) fn attack_defending_player_id(
        &self,
        active_player_id: &str,
        defender: &TargetRef,
    ) -> Option<String> {
        let live_player = |player_id: &str| {
            self.state
                .players
                .iter()
                .any(|player| player.id == player_id && !player.has_lost)
        };
        match defender {
            TargetRef::Player { player_id }
                if player_id != active_player_id && live_player(player_id) =>
            {
                Some(player_id.clone())
            }
            TargetRef::Permanent { instance_id } => {
                let (player_index, card_index) = self.permanent_position(instance_id)?;
                let permanent = &self.state.players[player_index].battlefield[card_index];
                if has_card_type(&permanent.definition, "planeswalker") {
                    return (permanent.controller != active_player_id
                        && live_player(&permanent.controller))
                    .then(|| permanent.controller.clone());
                }
                if has_card_type(&permanent.definition, "battle") {
                    let protector = permanent
                        .battle_protector
                        .as_deref()
                        .unwrap_or(permanent.controller.as_str());
                    return (protector != active_player_id && live_player(protector))
                        .then(|| protector.to_string());
                }
                None
            }
            _ => None,
        }
    }

    #[cfg(test)]
    pub(in crate::engine) fn legal_attacker_actions(
        &self,
        selected: &BTreeSet<String>,
    ) -> Vec<LegalAction> {
        self.legal_attacker_actions_with_revisions(selected, false)
            .expect("checked attacker declaration dependencies")
    }

    pub(in crate::engine) fn legal_attacker_actions_with_revisions(
        &self,
        selected: &BTreeSet<String>,
        allow_revisions: bool,
    ) -> Result<Vec<LegalAction>, EngineError> {
        // One unchanged board for every attacker's checks (see
        // `statics::StaticModifierFrame`).
        let _static_modifier_frame = statics::StaticModifierFrame::enter(self);
        let session = mana_discovery_session::ManaDiscoverySession::new(self);
        let active = &self.state.players[self.state.active_player];
        let active_id = active.id.clone();
        let land_creatures_only = self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("additionalCombat")
                && modifier["playerId"].as_str() == Some(active_id.as_str())
                && modifier["turn"].as_u64() == Some(u64::from(self.state.turn_number))
                && modifier["landCreaturesOnly"].as_bool() == Some(true)
        });
        let mut defenders = self
            .state
            .players
            .iter()
            .filter(|player| !player.has_lost && player.id != active_id)
            .filter(|player| {
                !self.state.rule_modifiers.iter().any(|modifier| {
                    value_kind(modifier) == Some("creaturesCantAttackPlayer")
                        && modifier["playerId"].as_str() == Some(player.id.as_str())
                        && modifier["restrictedAttackerId"]
                            .as_str()
                            .is_none_or(|attacker_id| attacker_id == active_id)
                        && modifier["expiresAfterTurn"]
                            .as_u64()
                            .is_none_or(|turn| turn >= u64::from(self.state.turn_number))
                })
            })
            .map(|player| {
                (
                    TargetRef::Player {
                        player_id: player.id.clone(),
                    },
                    format!("player:{}", player.id),
                )
            })
            .collect::<Vec<_>>();
        defenders.extend(
            self.state
                .players
                .iter()
                .filter(|player| !player.has_lost)
                .flat_map(|player| player.battlefield.iter())
                .filter(|card| {
                    has_card_type(&card.definition, "planeswalker")
                        || has_card_type(&card.definition, "battle")
                })
                .filter_map(|card| {
                    let target = TargetRef::Permanent {
                        instance_id: card.instance_id.clone(),
                    };
                    self.attack_defending_player_id(&active_id, &target)
                        .map(|_| (target, format!("permanent:{}", card.instance_id)))
                }),
        );

        let attacks_alone = |card: &CardInstance| {
            self.shared_battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    value_kind(modifier) == Some("attackAlone")
                        && Self::static_selector_matches(source, &modifier["object"], card)
                })
        };
        let selected_has_attack_alone = selected.iter().any(|instance_id| {
            active
                .battlefield
                .iter()
                .find(|card| card.instance_id == *instance_id)
                .is_some_and(|card| attacks_alone(card))
        });
        let mut actions = Vec::new();
        for card in active.battlefield.iter().filter(|card| {
            self.permanent_is_creature(card)
                && (!land_creatures_only || is_land(&card.definition))
                && self.combat_phase_allows_attacker(card)
                && !card.tapped
                && (!card.summoning_sick || self.permanent_has_keyword(card, "haste"))
                && (!self.permanent_has_keyword(card, "defender")
                    || self.permanent_has_keyword(card, "canAttackAsThoughNoDefender")
                    || self.shared_battlefield_static_modifiers().iter().any(
                        |(source, modifier)| {
                            value_kind(modifier) == Some("allowAttackWithDefender")
                                && Self::static_selector_matches(source, &modifier["objects"], card)
                                && modifier.get("condition").is_none_or(|condition| {
                                    self.condition_value_with_source(
                                        condition,
                                        &card.controller,
                                        &BTreeMap::new(),
                                        Some(source),
                                    )
                                })
                        },
                    ))
                && !self.permanent_has_keyword(card, "cantAttack")
                && !(card.counters.values().any(|count| *count > 0)
                    && self.shared_battlefield_static_modifiers().iter().any(
                        |(source, modifier)| {
                            source.controller != card.controller
                                && value_kind(modifier) == Some("eccStaticAbility")
                                && modifier["ability"].as_str()
                                    == Some("kulrathCounteredCreaturesCantAttackOrBlock")
                        },
                    ))
                && !selected.contains(&card.instance_id)
                && selected.len() < self.combat_participant_limit("attack")
                && !selected_has_attack_alone
                && (selected.is_empty() || !attacks_alone(card))
        }) {
            for (defender, defender_id) in &defenders {
                let defending_player_id = self
                    .attack_defending_player_id(&active_id, defender)
                    .unwrap_or_default();
                let planeswalker_attack_limit_reached = match defender {
                    TargetRef::Permanent { instance_id } => self
                        .permanent_position(instance_id)
                        .map(|(player_index, card_index)| {
                            let defended =
                                &self.state.players[player_index].battlefield[card_index];
                            if !has_card_type(&defended.definition, "Planeswalker") {
                                return false;
                            }
                            let maximum = self
                                .shared_battlefield_static_modifiers()
                                .iter()
                                .filter(|(source, modifier)| {
                                    source.controller == defended.controller
                                        && value_kind(modifier)
                                            == Some("limitAttackersAtControlledPlaneswalkers")
                                })
                                .filter_map(|(_, modifier)| integer_value(&modifier["maximum"]))
                                .min();
                            maximum.is_some_and(|maximum| {
                                self.state
                                    .combat
                                    .attackers
                                    .iter()
                                    .filter(|attacker| attacker.defender == *defender)
                                    .count()
                                    >= maximum as usize
                            })
                        })
                        .unwrap_or(false),
                    _ => false,
                };
                let jace_attack_prevented = match defender {
                    TargetRef::Permanent { instance_id } => self
                        .permanent_position(instance_id)
                        .is_some_and(|(player_index, card_index)| {
                            let defended =
                                &self.state.players[player_index].battlefield[card_index];
                            type_line_contains(&defended.definition.type_line, "Jace")
                                && self.state.rule_modifiers.iter().any(|modifier| {
                                    value_kind(modifier) == Some("cantAttackControlledJaces")
                                        && modifier["attackingPlayerId"].as_str()
                                            == Some(active_id.as_str())
                                        && modifier["jaceControllerId"].as_str()
                                            == Some(defended.controller.as_str())
                                        && modifier["expiresAfterTurn"].as_u64()
                                            == Some(u64::from(self.state.turn_number))
                                })
                        }),
                    _ => false,
                };
                if defending_player_id.is_empty()
                    || planeswalker_attack_limit_reached
                    || jace_attack_prevented
                    || self.attack_requirement_excludes_defender(
                        card, defender, &defenders, &active_id,
                    )?
                    || (self.permanent_has_self_static_modifier(card, "cantAttackOwner")
                        && defending_player_id == card.owner)
                    || self.defending_player_forbids_attack(card, &defending_player_id)?
                    || self.shared_battlefield_static_modifiers().iter().any(
                        |(source, modifier)| {
                            value_kind(modifier) == Some("cantAttackSourceController")
                                && self.attack_defender_protected_by(source, modifier, defender)
                                && self.combat_restriction_selector_matches(
                                    source,
                                    &modifier["objects"],
                                    card,
                                )
                        },
                    )
                    || self.goad_source_for(card).is_some_and(|goading_player| {
                        defending_player_id == goading_player
                            && defenders.iter().any(|(alternative, _)| {
                                self.attack_defending_player_id(&active_id, alternative)
                                    .is_some_and(|player_id| player_id != goading_player)
                            })
                    })
                {
                    continue;
                }
                let attack_tax = self.attack_tax_for(defender, card);
                let excluded_sources = CostReservations::from([card.instance_id.clone()]);
                let Some(payment) = session.payment_for_mana_costs(
                    self.state.active_player,
                    &[format!("{{{attack_tax}}}")],
                    &excluded_sources,
                    None,
                )?
                else {
                    continue;
                };
                let mut targets = BTreeMap::new();
                targets.insert("defender".to_string(), defender.clone());
                let mut decisions = BTreeMap::new();
                if attack_tax > 0 {
                    decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
                }
                if !payment.pool_indices.is_empty() {
                    decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                }
                actions.push(LegalAction {
                    id: format!("attack:{}:{defender_id}", card.instance_id),
                    kind: ActionKind::DeclareAttacker,
                    player_id: active_id.clone(),
                    label: format!("Attack with {}", card.definition.name),
                    card_instance_id: Some(card.instance_id.clone()),
                    payment_sources: payment
                        .activations
                        .iter()
                        .map(|activation| activation.source_id.clone())
                        .collect(),
                    decisions,
                    targets,
                    target_order: vec!["defender".to_string()],
                    attacker_id: Some(card.instance_id.clone()),
                    blocker_id: None,
                });
            }
        }
        self.add_exert_attack_options(&mut actions);
        self.retain_lone_attack_partners(selected, &active.battlefield, &mut actions)?;
        let required_attackers = actions
            .iter()
            .filter(|action| {
                action
                    .attacker_id
                    .as_deref()
                    .and_then(|attacker_id| {
                        active
                            .battlefield
                            .iter()
                            .find(|card| card.instance_id == attacker_id)
                    })
                    .is_some_and(|card| {
                        // The self requirement modifier and the granted marker
                        // are the same effective requirement (CR 508.1d).
                        self.permanent_has_keyword(card, "attackEachCombatIfAble")
                            || self.goad_source_for(card).is_some()
                            || self.installed_attack_requirement_obeyed_by(card, action)
                    })
            })
            .filter_map(|action| action.attacker_id.clone())
            .collect::<BTreeSet<_>>();
        let required_attack_available = !required_attackers.is_empty();
        self.add_enlist_attack_options(selected, &required_attackers, &mut actions);
        self.add_band_attack_options(&mut actions);
        if allow_revisions {
            for attacker_id in selected {
                let Some(attacker) = active
                    .battlefield
                    .iter()
                    .find(|card| card.instance_id == *attacker_id)
                else {
                    continue;
                };
                actions.push(LegalAction {
                    id: format!("cancelAttack:{}:{}", self.state.turn_number, attacker_id),
                    kind: ActionKind::CancelAttacker,
                    player_id: active_id.clone(),
                    label: format!("Cancel attack with {}", attacker.definition.name),
                    card_instance_id: Some(attacker_id.clone()),
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::new(),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: Some(attacker_id.clone()),
                    blocker_id: None,
                });
            }
        }
        if !required_attack_available
            && !self.lone_attacker_pending(
                selected,
                &active.battlefield,
                &actions,
                allow_revisions,
            )?
        {
            actions.push(LegalAction {
                id: format!("finishAttackers:{}", self.state.turn_number),
                kind: ActionKind::FinishAttackers,
                player_id: active_id,
                label: "Finish declaring attackers".to_string(),
                card_instance_id: None,
                payment_sources: Vec::new(),
                decisions: BTreeMap::new(),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            });
        }
        Ok(actions)
    }

    pub(in crate::engine) fn apply_attacker_declaration(
        &mut self,
        action: &LegalAction,
        selected: &mut BTreeSet<String>,
        attacks: &mut BTreeMap<String, AttackAssignment>,
        tapped_attackers: &mut Vec<CardInstance>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let mana_sources =
            self.apply_payment(self.state.active_player, action, Some(&mut *provider))?;
        for source in mana_sources {
            self.enqueue_permanent_tapped_triggers(&source);
        }
        let attacker_id = action
            .attacker_id
            .clone()
            .ok_or_else(|| EngineError::new("attacker action has no attacker"))?;
        let defender = action
            .targets
            .get("defender")
            .cloned()
            .ok_or_else(|| EngineError::new("attacker action has no defender"))?;
        let active_player_id = self.state.players[self.state.active_player].id.clone();
        let defending_player_id = self
            .attack_defending_player_id(&active_player_id, &defender)
            .ok_or_else(|| EngineError::new("attacker action has an illegal defender"))?;
        let should_tap =
            self.permanent_position(&attacker_id)
                .is_some_and(|(player_index, card_index)| {
                    !self.permanent_has_keyword(
                        &self.state.players[player_index].battlefield[card_index],
                        "vigilance",
                    )
                });
        if should_tap && let Some(source) = self.tap_permanent(&attacker_id)? {
            tapped_attackers.push(source);
        }
        if let Some((player_index, card_index)) = self.permanent_position(&attacker_id) {
            self.state.players[player_index].battlefield[card_index]
                .flags
                .insert("attacking".to_string(), true);
        }
        self.apply_exert_attack_option(action, &attacker_id)?;
        if let Some(enlisted) = self.apply_enlist_attack_option(action, &attacker_id)? {
            tapped_attackers.push(enlisted);
        }
        let attacking_power = self
            .permanent_position(&attacker_id)
            .map(|(player_index, card_index)| {
                self.current_power(&self.state.players[player_index].battlefield[card_index])
            })
            .unwrap_or_default()
            .max(0);
        let attacking_type_line = self
            .permanent_position(&attacker_id)
            .map(|(player_index, card_index)| {
                self.state.players[player_index].battlefield[card_index]
                    .definition
                    .type_line
                    .clone()
            })
            .unwrap_or_default();
        selected.insert(attacker_id.clone());
        self.state.combat.attackers.push(DeclaredAttacker {
            attacker_id: attacker_id.clone(),
            defender: defender.clone(),
            defending_player_id: defending_player_id.clone(),
        });
        self.join_attacking_band(action, &attacker_id);
        let raging_ravine_triggered = self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("ragingRavineAttackCounter")
                && modifier["cardInstanceId"].as_str() == Some(attacker_id.as_str())
                && modifier["expiresAfterTurn"].as_u64() == Some(u64::from(self.state.turn_number))
        });
        if raging_ravine_triggered {
            self.place_counters(
                &attacker_id,
                "+1/+1",
                1,
                QuantityOrigin::Effect,
                None,
                provider,
            )?;
        }
        self.record_event(
            "attackerDeclared",
            Some(active_player_id),
            Some(attacker_id.clone()),
            json!({
                "defender": defender,
                "defendingPlayerId": defending_player_id,
                "power": attacking_power,
                "typeLine": attacking_type_line,
                "objectIdentity": self.object_identity_value(&attacker_id),
            }),
        );
        attacks.insert(
            attacker_id,
            AttackAssignment {
                defender,
                defending_player_id,
            },
        );
        Ok(())
    }
}
