//! Existing damage mutation/publication, using shared readonly preparation.
use super::*;

/// Damage can fail after the enclosing resolver has popped the stack or run
/// earlier actions. The shared resolution preflight owns the only recursive
/// walk and installs its existing whole-program checkpoint before either.
/// This conservative predicate also covers fallible scalar damage preparation.
pub(super) fn node_requires_checkpoint(effect: &Value) -> bool {
    value_kind(effect) == Some("dealDamage")
}
/// `attackedRecipientOf OBJECT`: the player, planeswalker or battle the
/// object is attacking (CR 506.3, 508.1b), read from the current combat.
pub(super) fn attacked_recipient_reference_supported(reference: &Value) -> bool {
    value_kind(reference) == Some("attackedRecipientOf")
        && (matches!(
            value_kind(&reference["object"]),
            Some("self" | "abilitySource")
        ) || target_reference_supported(&reference["object"]))
}
impl GameEngine {
    /// The type line, commander status and types of a damage source as it
    /// deals damage (CR 603.10a): a source on the battlefield answers with its
    /// effective characteristics (changeling, type-setting effects), a
    /// departed source with its departure snapshot, and a source off the
    /// battlefield with its printed types. `None` when the source cannot be
    /// found, so the record states nothing instead of a guess.
    fn damage_source_record(
        &self,
        source: &str,
        profile: Option<&super::source_lki::ResolvedDamageSource>,
    ) -> Option<(String, bool, Value)> {
        let live = self
            .permanent_position(source)
            .map(|(player, index)| &self.state.players[player].battlefield[index]);
        let card = match (live, profile) {
            (Some(permanent), _) => permanent,
            (None, Some(profile)) => &profile.card,
            (None, None) => self
                .state
                .stack
                .iter()
                .map(|object| &object.card)
                .find(|card| card.instance_id == source)?,
        };
        let characteristics = match live {
            Some(permanent) => self.effective_characteristics(permanent),
            None => self
                .departed_characteristics(card)
                .cloned()
                .unwrap_or_else(|| {
                    super::object_snapshot::EffectiveCharacteristics::printed_types(card)
                }),
        };
        Some((
            card.definition.type_line.clone(),
            card.definition.is_commander,
            super::object_snapshot::type_record(&characteristics),
        ))
    }

    /// What the referenced object attacks, while it is an attacking creature
    /// of the current combat and that player or permanent is still in the
    /// game. An object that is not attacking names no recipient.
    pub(super) fn resolve_attacked_recipient(
        &self,
        reference: &Value,
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Option<TargetRef> {
        let attacker = if matches!(
            value_kind(&reference["object"]),
            Some("self" | "abilitySource")
        ) {
            stack_object.card.instance_id.clone()
        } else {
            match self.resolve_target(&reference["object"], stack_object, bindings)? {
                TargetRef::Permanent { instance_id } => instance_id,
                _ => return None,
            }
        };
        self.permanent_position(&attacker)?;
        let defender = self
            .state
            .combat
            .attackers
            .iter()
            .find(|declared| declared.attacker_id == attacker)?
            .defender
            .clone();
        let present = match &defender {
            TargetRef::Player { player_id } => self
                .state
                .players
                .iter()
                .any(|player| player.id == *player_id && !player.has_lost),
            TargetRef::Permanent { instance_id } => self.permanent_position(instance_id).is_some(),
            TargetRef::Card { .. } | TargetRef::StackObject { .. } => false,
        };
        present.then_some(defender)
    }
    pub(super) fn deal_damage_amount_with_kind_and_origin(
        &mut self,
        target: TargetRef,
        amount: i32,
        source: &str,
        combat: bool,
        origin: QuantityOrigin,
        provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<i32, EngineError> {
        self.deal_damage_amount_with_source_profile(
            target, amount, source, combat, origin, provider, None,
        )
    }
    /// As above, with the effective characteristics of a source the engine
    /// can no longer find in a zone (a resolving spell, CR 120.3).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn deal_damage_amount_with_source_profile(
        &mut self,
        target: TargetRef,
        amount: i32,
        source: &str,
        combat: bool,
        origin: QuantityOrigin,
        mut provider: Option<&mut dyn DecisionProvider>,
        source_profile: Option<&super::source_lki::ResolvedDamageSource>,
    ) -> Result<i32, EngineError> {
        let mut applied = Vec::new();
        let result = self.deal_damage_through_redirections(
            target,
            amount,
            source,
            combat,
            origin,
            match provider.as_mut() {
                Some(p) => Some(&mut **p),
                None => None,
            },
            source_profile,
            &mut applied,
        );
        // Damage outside any instruction or combat damage step is its own
        // event (CR 615.5, `prevention_rider.rs`).
        if self.event_batches.current_damage_batch().is_none() {
            self.finish_prevention_riders(None, result.is_ok(), provider)?;
        }
        result
    }
    /// CR 614.9: a redirection shield replaces the recipient of the part of
    /// the event it covers; the rest is still dealt to the original
    /// recipient. Each shield applies at most once to one event (CR 614.5).
    #[allow(clippy::too_many_arguments)]
    fn deal_damage_through_redirections(
        &mut self,
        target: TargetRef,
        amount: i32,
        source: &str,
        combat: bool,
        origin: QuantityOrigin,
        mut provider: Option<&mut dyn DecisionProvider>,
        source_profile: Option<&super::source_lki::ResolvedDamageSource>,
        applied: &mut Vec<u64>,
    ) -> Result<i32, EngineError> {
        if amount <= 0 {
            return Ok(0);
        }
        let Some(split) = self.select_damage_redirection(
            &target,
            amount,
            source,
            source_profile,
            combat,
            applied,
        ) else {
            return self.deal_unredirected_damage(
                target,
                amount,
                source,
                combat,
                origin,
                provider,
                source_profile,
            );
        };
        applied.push(split.shield_id);
        self.consume_damage_redirection_shield(split.shield_id, split.amount);
        let (from_player, from_card) = match &target {
            TargetRef::Player { player_id } => (Some(player_id.clone()), None),
            TargetRef::Permanent { instance_id } | TargetRef::Card { instance_id } => {
                (None, Some(instance_id.clone()))
            }
            TargetRef::StackObject { .. } => (None, None),
        };
        let to = match &split.target {
            TargetRef::Player { player_id } => json!({ "playerId": player_id }),
            TargetRef::Permanent { instance_id } | TargetRef::Card { instance_id } => {
                json!({ "permanentId": instance_id })
            }
            TargetRef::StackObject { stack_id } => json!({ "stackId": stack_id }),
        };
        self.record_event(
            "damageRedirected",
            from_player,
            from_card,
            json!({
                "amount": split.amount,
                "source": source,
                "reason": "redirectionShield",
                "shieldId": split.shield_id,
                "to": to,
            }),
        );
        let redirected = self.deal_damage_through_redirections(
            split.target,
            split.amount,
            source,
            combat,
            origin,
            match provider.as_mut() {
                Some(p) => Some(&mut **p),
                None => None,
            },
            source_profile,
            applied,
        )?;
        let kept = self.deal_damage_through_redirections(
            target,
            amount - split.amount,
            source,
            combat,
            origin,
            provider,
            source_profile,
            applied,
        )?;
        redirected
            .checked_add(kept)
            .ok_or_else(|| EngineError::new("redirected damage sum overflow"))
    }
    #[allow(clippy::too_many_arguments)]
    fn deal_unredirected_damage(
        &mut self,
        target: TargetRef,
        amount: i32,
        source: &str,
        combat: bool,
        origin: QuantityOrigin,
        provider: Option<&mut dyn DecisionProvider>,
        source_profile: Option<&super::source_lki::ResolvedDamageSource>,
    ) -> Result<i32, EngineError> {
        if amount <= 0 {
            return Ok(0);
        }
        let mut quantity_provider = quantity_replacement::OptionalQuantityProvider(provider);
        let (target, events) = self.prepare_damage_redirection(target, amount, source);
        let frame = match self.prepare_damage_to_redirected_target(
            target,
            amount,
            source,
            combat,
            source_profile,
            events,
            &mut quantity_provider,
        )? {
            super::damage_preparation::PreparedDamage::Prevented {
                events,
                draws,
                counter_removals,
            } => {
                self.commit_prevented_damage(
                    events,
                    draws,
                    counter_removals,
                    None,
                    match quantity_provider.0.as_mut() {
                        Some(provider) => Some(&mut **provider),
                        None => None,
                    },
                )?;
                return Ok(0);
            }
            super::damage_preparation::PreparedDamage::Ready(frame) => frame,
        };
        let super::damage_preparation::PreparedDamageFrame {
            target,
            amount,
            source_characteristics,
            events,
            counter_removals,
        } = frame;
        for removal in &counter_removals {
            if !self.commit_prepared_counter_removal(removal) {
                return Err(EngineError::new("prepared shield counter context changed"));
            }
        }
        self.publish_prepared_damage_events(events, None);
        let mut dealt_amount = 0;
        match target {
            TargetRef::Player { player_id } => {
                let player_index = self.player_index(&player_id)?;
                let infect = self
                    .state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .chain(self.state.stack.iter().map(|object| &object.card))
                    .find(|card| card.instance_id == source)
                    .is_some_and(|card| self.permanent_has_keyword(card, "infect"));
                let toxic = if combat && amount > 0 {
                    self.state
                        .players
                        .iter()
                        .flat_map(|player| player.battlefield.iter())
                        .find(|card| card.instance_id == source)
                        .map(|card| self.permanent_keyword_count(card, "toxic", "count"))
                        .unwrap_or(0)
                } else {
                    0
                };
                let life_total_cannot_change = self.state.rule_modifiers.iter().any(|modifier| {
                    value_kind(modifier) == Some("lifeTotalCannotChange")
                        && modifier["playerId"].as_str() == Some(player_id.as_str())
                });
                let source_controller =
                    source_characteristics.as_ref().map(|value| value.0.clone());
                let infect_poison = if infect {
                    self.damage_poison_quantity(
                        &player_id,
                        amount.max(0),
                        source_controller.as_deref(),
                        &mut quantity_provider,
                    )?
                } else {
                    0
                };
                let toxic_poison = if toxic > 0 {
                    self.damage_poison_quantity(
                        &player_id,
                        toxic,
                        source_controller.as_deref(),
                        &mut quantity_provider,
                    )?
                } else {
                    0
                };
                let mut life_lost = 0;
                if infect {
                    *self.state.players[player_index]
                        .counters
                        .entry("poison".to_string())
                        .or_default() += infect_poison;
                } else if !life_total_cannot_change {
                    // CR 614.1a: an active life-total floor bounds the loss.
                    let life_before = self.state.players[player_index].life;
                    let life_after = self.life_after_damage(&player_id, life_before, amount)?;
                    self.state.players[player_index].life = life_after;
                    life_lost = life_before - life_after;
                } else {
                    self.record_event(
                        "lifeChangePrevented",
                        Some(player_id.clone()),
                        Some(source.to_string()),
                        json!({ "amount": -amount, "reason": "lifeTotalCannotChange" }),
                    );
                }
                if toxic_poison > 0 {
                    *self.state.players[player_index]
                        .counters
                        .entry("poison".to_string())
                        .or_default() += toxic_poison;
                }
                dealt_amount = amount;
                let mut dealt_detail = json!({
                    "amount": amount,
                    "combat": combat,
                    "source": source,
                    "infect": infect,
                    "lifeLost": life_lost,
                    "toxic": toxic,
                    "sourceControllerId": source_characteristics.as_ref().map(|value| &value.0),
                });
                // CR 603.10a: the characteristics the source had as it dealt
                // the damage, for a later history condition (CR 702.76a).
                if let Some((type_line, commander, types)) =
                    self.damage_source_record(source, source_profile)
                {
                    dealt_detail["typeLine"] = Value::String(type_line);
                    dealt_detail["sourceIsCommander"] = Value::Bool(commander);
                    dealt_detail["sourceTypes"] = types;
                }
                let damage_record = self.state.events.len();
                self.record_event("damageDealt", Some(player_id.clone()), None, dealt_detail);
                self.enqueue_source_damage_observers(
                    source,
                    source_characteristics
                        .as_ref()
                        .map(|value| value.0.as_str()),
                    source_damage_observation::DamageRecipientRef::Player(&player_id),
                    amount,
                    combat,
                );
                self.observe_life_lost_to_damage(&player_id, life_lost, damage_record);
                if let Some((source_controller, _, _, _)) = &source_characteristics {
                    self.enqueue_damage_to_opponent_triggers(
                        &source_controller.clone(),
                        &player_id,
                        amount,
                        source,
                        combat,
                    );
                    self.enqueue_player_damage_extra_observers(
                        source_controller,
                        &player_id,
                        source,
                    );
                }
            }
            TargetRef::Permanent { instance_id } => {
                if let Some((player_index, card_index)) = self.permanent_position(&instance_id) {
                    let retaliates = self.state.rule_modifiers.iter().any(|modifier| {
                        value_kind(modifier) == Some("destroyCreatureDamagingPermanent")
                            && modifier["permanentId"].as_str() == Some(instance_id.as_str())
                    });
                    let damaged_is_creature = self.permanent_is_creature(
                        &self.state.players[player_index].battlefield[card_index],
                    );
                    let damaged_is_planeswalker = has_card_type(
                        &self.state.players[player_index].battlefield[card_index].definition,
                        "Planeswalker",
                    );
                    let lethal_deathtouch = amount > 0
                        && source_characteristics
                            .as_ref()
                            .is_some_and(|(_, deathtouch, _, _)| *deathtouch);
                    let deals_with_wither = amount > 0
                        && damaged_is_creature
                        && source_characteristics
                            .as_ref()
                            .is_some_and(|(_, _, _, wither)| *wither);
                    if damaged_is_planeswalker {
                        self.remove_counters_from_permanent(
                            &instance_id,
                            "loyalty",
                            amount,
                            "damage",
                        );
                    }
                    if self.permanent_has_card_type(
                        &self.state.players[player_index].battlefield[card_index],
                        "Battle",
                    ) {
                        self.remove_counters_from_permanent(
                            &instance_id,
                            "defense",
                            amount,
                            "damage",
                        );
                    }
                    if deals_with_wither {
                        self.place_counters(
                            &instance_id,
                            "-1/-1",
                            amount,
                            origin,
                            source_characteristics.as_ref().map(|v| v.0.as_str()),
                            &mut quantity_provider,
                        )?;
                        if lethal_deathtouch
                            && let Some((player_index, card_index)) =
                                self.permanent_position(&instance_id)
                        {
                            let toughness = self.current_toughness(
                                &self.state.players[player_index].battlefield[card_index],
                            );
                            self.state.players[player_index].battlefield[card_index]
                                .damage_marked = toughness;
                        }
                    } else if damaged_is_creature && lethal_deathtouch {
                        let toughness = self.current_toughness(
                            &self.state.players[player_index].battlefield[card_index],
                        );
                        let permanent =
                            &mut self.state.players[player_index].battlefield[card_index];
                        permanent.damage_marked = permanent.damage_marked.max(toughness);
                    } else if damaged_is_creature {
                        self.state.players[player_index].battlefield[card_index].damage_marked +=
                            amount;
                    }
                    dealt_amount = amount;
                    self.record_event(
                        "damageDealt",
                        None,
                        Some(instance_id.clone()),
                        json!({
                            "amount": amount,
                            "combat": combat,
                            "source": source,
                            "sourceControllerId": source_characteristics.as_ref().map(|value| &value.0),
                        }),
                    );
                    if amount > 0
                        && let Some((damaged_player, damaged_index)) =
                            self.permanent_position(&instance_id)
                    {
                        let damaged =
                            self.state.players[damaged_player].battlefield[damaged_index].clone();
                        // One typed record of the damage family (damage_events).
                        let record = damage_events::DamageEventRecord {
                            source: source.to_string(),
                            source_controller: source_characteristics
                                .as_ref()
                                .map(|value| value.0.clone()),
                            recipient: damage_events::DamageRecipientRecord::Permanent(
                                instance_id.clone(),
                            ),
                            amount,
                            combat,
                            batch: self.current_damage_batch(),
                        };
                        self.enqueue_source_damage_observers(
                            source,
                            source_characteristics
                                .as_ref()
                                .map(|value| value.0.as_str()),
                            source_damage_observation::DamageRecipientRef::Permanent(&damaged),
                            amount,
                            combat,
                        );
                        self.check_quantity_failure()?;
                        let trigger_sources = self
                            .state
                            .players
                            .iter()
                            .flat_map(|player| player.battlefield.iter().cloned())
                            .collect::<Vec<_>>();
                        let decisions = BTreeMap::from([
                            ("damageAmount".to_string(), Value::from(amount)),
                            (
                                "triggeringPermanentId".to_string(),
                                Value::String(instance_id.clone()),
                            ),
                            (
                                "triggeringPermanentController".to_string(),
                                Value::String(damaged.controller.clone()),
                            ),
                        ]);
                        for ability_source in trigger_sources {
                            let rules = self
                                .effective_rules(&ability_source)
                                .iter()
                                .filter(|rule| {
                                    triggered_rule_supported(rule)
                                        && self.rule_active_for_source(&ability_source, rule)
                                        && self
                                            .rule_matches_damage_record(
                                                rule,
                                                damage_events::DamageGroup::ControlledRecipient,
                                                &record,
                                                &ability_source,
                                            )
                                            .is_some()
                                })
                                .cloned()
                                .collect::<Vec<_>>();
                            for rule in rules {
                                self.put_triggered_ability_on_stack_with_decisions(
                                    &ability_source,
                                    rule,
                                    decisions.clone(),
                                );
                                self.check_quantity_failure()?;
                            }
                        }
                    }
                    let decisions = BTreeMap::from([
                        (
                            "triggeringPermanentId".to_string(),
                            Value::String(instance_id.clone()),
                        ),
                        ("damageAmount".to_string(), Value::from(amount)),
                    ]);
                    if let Some((damaged_player, damaged_index)) =
                        self.permanent_position(&instance_id)
                    {
                        let damaged =
                            self.state.players[damaged_player].battlefield[damaged_index].clone();
                        let rules = self
                            .effective_rules(&damaged)
                            .iter()
                            .filter(|rule| {
                                triggered_rule_supported(rule)
                                    && self
                                        .rule_matches_damage_record(
                                            rule,
                                            damage_events::DamageGroup::RecipientSelf,
                                            &damage_events::DamageEventRecord {
                                                source: source.to_string(),
                                                source_controller: None,
                                                recipient:
                                                    damage_events::DamageRecipientRecord::Permanent(
                                                        instance_id.clone(),
                                                    ),
                                                amount,
                                                combat,
                                                batch: None,
                                            },
                                            &damaged,
                                        )
                                        .is_some()
                            })
                            .cloned()
                            .collect::<Vec<_>>();
                        for rule in rules {
                            self.put_triggered_ability_on_stack_with_decisions(
                                &damaged,
                                rule,
                                decisions.clone(),
                            );
                            self.check_quantity_failure()?;
                        }
                        // A created trigger over this permanent (`whenever
                        // that creature is dealt damage`, CR 603.7c).
                        self.publish_created_damage_triggers(
                            damage_events::DamageGroup::RecipientSelf,
                            &damage_events::DamageEventRecord {
                                source: source.to_string(),
                                source_controller: None,
                                recipient: damage_events::DamageRecipientRecord::Permanent(
                                    instance_id.clone(),
                                ),
                                amount,
                                combat,
                                batch: None,
                            },
                            &decisions,
                        );
                        self.check_quantity_failure()?;
                    }
                    if combat
                        && amount > 0
                        && self.permanent_position(&instance_id).is_some_and(
                            |(damaged_player, damaged_index)| {
                                self.permanent_is_creature(
                                    &self.state.players[damaged_player].battlefield[damaged_index],
                                )
                            },
                        )
                    {
                        let exile_attachments = self
                            .battlefield_static_modifiers()
                            .into_iter()
                            .filter(|(attachment, modifier)| {
                                attachment.attached_to.as_deref() == Some(source)
                                    && value_kind(modifier)
                                        == Some("attachedCombatDamageExileDamagedCreature")
                            })
                            .map(|(attachment, _)| attachment)
                            .collect::<Vec<_>>();
                        for attachment in exile_attachments {
                            self.put_triggered_ability_on_stack_with_origin(
                                &attachment,
                                json!({
                                    "kind": "triggeredAbility",
                                    "source": { "kind": "self" },
                                    "effects": [{
                                        "kind": "exilePermanent",
                                        "permanent": { "kind": "triggeringPermanent" },
                                    }],
                                }),
                                decisions.clone(),
                                trigger_multiplicity::TriggerOrigin::Unproven,
                            );
                            self.check_quantity_failure()?;
                        }
                    }
                    if retaliates
                        && self.permanent_position(source).is_some_and(
                            |(source_player, source_index)| {
                                self.permanent_is_creature(
                                    &self.state.players[source_player].battlefield[source_index],
                                )
                            },
                        )
                    {
                        self.move_permanent_to_graveyard_with(
                            source,
                            "destroyed",
                            replacement_pipeline::reborrow_chooser(&mut quantity_provider.0),
                        )?;
                    }
                }
            }
            TargetRef::Card { .. } => {}
            TargetRef::StackObject { .. } => {}
        }
        if dealt_amount > 0
            && let Some((controller, _, true, _)) = source_characteristics
        {
            self.gain_life(
                &controller,
                dealt_amount,
                replacement_pipeline::reborrow_chooser(&mut quantity_provider.0),
            )?;
        }
        Ok(dealt_amount)
    }
}
