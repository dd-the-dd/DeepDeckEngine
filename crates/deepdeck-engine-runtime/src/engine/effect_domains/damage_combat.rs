//! Mechanical domain adapter. Existing mutation/validation bodies are preserved.
//! `None`/`Ok(false)` means not handled; `Some(false)` means recognized but invalid.
//! A handled early no-op still returns `Ok(true)`. The root owns transactions.
use super::super::*;

pub(super) fn supports_effect(effect: &Value) -> Option<bool> {
    Some(supports_known_effect(effect))
}

fn supports_known_effect(effect: &Value) -> bool {
    match value_kind(effect) {
        Some("fightPermanents") => {
            (target_reference_supported(&effect["first"])
                || matches!(value_kind(&effect["first"]), Some("self" | "abilitySource")))
                && (target_reference_supported(&effect["second"])
                    || matches!(
                        value_kind(&effect["second"]),
                        Some("self" | "abilitySource")
                    ))
                && effect
                    .get("bindExcessToSecondAs")
                    .is_none_or(Value::is_string)
        }
        Some("tapPermanent") => {
            (target_reference_supported(&effect["permanent"])
                || object_expression_supported(&effect["permanent"])
                || (value_kind(&effect["permanent"]) == Some("chosenTargets")
                    && effect["permanent"]["id"].is_string())
                || (value_kind(&effect["permanent"]) == Some("eachPermanent")
                    && card_filter_supported(&effect["permanent"]["where"])
                    && effect["permanent"]
                        .get("player")
                        .is_none_or(player_reference_supported)
                    && effect["permanent"]
                        .get("excludeSource")
                        .is_none_or(Value::is_boolean)
                    && effect["permanent"]
                        .get("exclude")
                        .is_none_or(object_expression_supported)))
                && effect.get("bind").is_none_or(Value::is_string)
                && (value_kind(effect) != Some("destroyPermanent")
                    || effect.get("cannotRegenerate").is_none_or(Value::is_boolean))
        }
        Some("tapPermanents") => {
            card_filter_supported(&effect["where"])
                && effect
                    .get("excludedController")
                    .is_none_or(player_reference_supported)
        }
        Some("untapPermanent") => {
            entry_observation::observed_object_reference_supported(&effect["permanent"])
                || target_reference_supported(&effect["permanent"])
                || matches!(
                    value_kind(&effect["permanent"]),
                    Some("self" | "abilitySource")
                )
        }
        Some("untapPermanents") => object_expression_supported(&effect["objects"]),
        Some("untapPermanentsMatching") => {
            player_reference_supported(&effect["player"])
                && card_filter_supported(&effect["where"])
                && effect.get("excludeSource").is_none_or(Value::is_boolean)
        }
        Some("untapAttackingPermanents") => true,
        Some("addCombatPhase") => additional_phase::add_combat_phase_supported(effect),
        _ => false,
    }
}

impl GameEngine {
    pub(super) fn execute_damage_combat_domain(
        &mut self,
        effect: &Value,
        _next_effect: Option<&Value>,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<bool, EngineError> {
        // `the damage can't be prevented` (CR 615.12): only this action's
        // damage events ignore prevention.
        let unpreventable = matches!(value_kind(effect), Some("dealDamage" | "dealDividedDamage"))
            && effect["cantBePrevented"].as_bool() == Some(true);
        self.with_unpreventable_damage(unpreventable, |engine| {
            engine.execute_damage_combat_domain_known(
                effect,
                stack_object,
                bindings,
                decisions,
                provider,
            )
        })
        .map(|()| true)
    }

    fn execute_damage_combat_domain_known(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        match value_kind(effect) {
            Some("dealDamage") => {
                // `bind`: the permanents this action dealt damage to (CR
                // 120.3, 608.2c `dealt damage this way`), from its events.
                let damage_events_from = self.state.events.len();
                if self.execute_player_set_damage_with(
                    effect,
                    stack_object,
                    bindings,
                    decisions,
                    Some(&mut *provider),
                )? {
                    self.bind_damaged_permanents(effect, damage_events_from, None, bindings);
                    self.bind_damage_dealt(effect, damage_events_from, bindings);
                    return Ok(());
                }
                let amount = self.runtime_numeric_expression(
                    &effect["amount"],
                    stack_object,
                    bindings,
                    decisions,
                );
                // A read of a missing producer is refused, never dealt as 0.
                if amount.is_none()
                    && let Some(read) =
                        crate::engine::cost_paid_card_properties::unresolved_decision_read(
                            self,
                            &effect["amount"],
                            decisions,
                        )
                {
                    return Err(EngineError::new(format!(
                        "damage amount reads `{read}`, which has no value"
                    )));
                }
                let amount = amount.unwrap_or(0);
                // The typed damage source (CR 120.1): an illegal declared or
                // attached object deals nothing (CR 608.2b); a departed event
                // object deals it as it last existed (CR 608.2h).
                let Some(damage_source) = self.resolve_effect_damage_source(
                    effect.get("source"),
                    stack_object,
                    bindings,
                )?
                else {
                    self.bind_damaged_permanents(effect, damage_events_from, None, bindings);
                    self.bind_damage_dealt(effect, damage_events_from, bindings);
                    return Ok(());
                };
                let damage_source_id = damage_source.instance_id;
                let spell_profile = damage_source.profile;
                if value_kind(&effect["recipient"]) == Some("eachPlayer") {
                    let player_ids = self
                        .state
                        .players
                        .iter()
                        .filter(|player| !player.has_lost)
                        .map(|player| player.id.clone())
                        .collect::<Vec<_>>();
                    for player_id in player_ids {
                        self.deal_damage_amount_with_source_profile(
                            TargetRef::Player { player_id },
                            amount,
                            &damage_source_id,
                            false,
                            QuantityOrigin::Effect,
                            Some(provider),
                            spell_profile.as_ref(),
                        )?;
                    }
                } else if value_kind(&effect["recipient"]) == Some("chosenTargets") {
                    // Each chosen target of the slot is dealt the full amount;
                    // an illegal one is skipped (CR 608.2b).
                    let declaration_id = effect["recipient"]["id"].as_str().unwrap_or_default();
                    let target_ids = stack_object
                        .targets
                        .keys()
                        .filter(|target_id| {
                            target_legality::target_belongs_to_declaration(
                                stack_object,
                                declaration_id,
                                target_id,
                            )
                        })
                        .cloned()
                        .collect::<Vec<_>>();
                    for target_id in target_ids {
                        let reference = json!({ "kind": "chosenTarget", "id": target_id });
                        if let Some(target) =
                            self.resolve_target(&reference, stack_object, bindings)
                        {
                            self.deal_damage_amount_with_source_profile(
                                target,
                                amount,
                                &damage_source_id,
                                false,
                                QuantityOrigin::Effect,
                                Some(provider),
                                spell_profile.as_ref(),
                            )?;
                        }
                    }
                } else if value_kind(&effect["recipient"]) == Some("eachPermanent")
                    || super::event_object_set::named_permanent_set_reference(&effect["recipient"])
                {
                    // The shared object query identifies the recipients once,
                    // before any of them is dealt damage; a named set keeps
                    // only its members still on the battlefield.
                    let instance_ids = if super::event_object_set::named_permanent_set_reference(
                        &effect["recipient"],
                    ) {
                        self.live_named_permanent_set(
                            &effect["recipient"],
                            stack_object,
                            bindings,
                            decisions,
                        )?
                    } else {
                        self.resolve_runtime_object_ids_checked(
                            &effect["recipient"],
                            stack_object,
                            bindings,
                            decisions,
                        )?
                    };
                    for instance_id in instance_ids {
                        self.deal_damage_amount_with_source_profile(
                            TargetRef::Permanent { instance_id },
                            amount,
                            &damage_source_id,
                            false,
                            QuantityOrigin::Effect,
                            Some(provider),
                            spell_profile.as_ref(),
                        )?;
                    }
                } else if let Some(target) = if value_kind(&effect["recipient"]) == Some("self") {
                    self.self_damage_recipient(stack_object)
                } else {
                    self.resolve_target(&effect["recipient"], stack_object, bindings)
                } {
                    let lethal_threshold = match &target {
                        TargetRef::Permanent { instance_id } => self
                            .permanent_position(instance_id)
                            .map(|(player_index, card_index)| {
                                let permanent =
                                    &self.state.players[player_index].battlefield[card_index];
                                self.current_toughness(permanent)
                                    .saturating_sub(permanent.damage_marked)
                                    .max(0)
                            }),
                        _ => None,
                    };
                    let recipient_id = match &target {
                        TargetRef::Permanent { instance_id } | TargetRef::Card { instance_id } => {
                            Some(instance_id.clone())
                        }
                        _ => None,
                    };
                    // `Excess damage is dealt to that creature's controller
                    // instead` (CR 120.4a): the permanent is dealt only the
                    // damage up to lethal; the player the rider names (read
                    // before any damage, while the permanent is still there)
                    // is dealt the rest.
                    let excess_player = match (effect.get("excessRecipient"), lethal_threshold) {
                        (Some(reference), Some(_)) => {
                            self.resolve_player(reference, stack_object, bindings)
                        }
                        _ => None,
                    };
                    let (amount, excess) = match (&excess_player, lethal_threshold) {
                        (Some(_), Some(lethal)) => {
                            let direct = amount.min(lethal.max(0));
                            (direct, amount - direct)
                        }
                        _ => (amount, 0),
                    };
                    let dealt = self.deal_damage_amount_with_source_profile(
                        target,
                        amount,
                        &damage_source_id,
                        false,
                        QuantityOrigin::Effect,
                        Some(provider),
                        spell_profile.as_ref(),
                    )?;
                    if let (Some(player_id), true) = (excess_player, excess > 0) {
                        self.deal_damage_amount_with_source_profile(
                            TargetRef::Player { player_id },
                            excess,
                            &damage_source_id,
                            false,
                            QuantityOrigin::Effect,
                            Some(provider),
                            spell_profile.as_ref(),
                        )?;
                    }
                    if let (Some(binding), Some(lethal)) =
                        (effect["bindExcessAs"].as_str(), lethal_threshold)
                    {
                        bindings.insert(
                            binding.to_string(),
                            RuntimeBinding::Integer(dealt.saturating_sub(lethal).max(0)),
                        );
                    }
                    if let (Some(binding), Some(instance_id)) =
                        (effect["bindRecipientAs"].as_str(), recipient_id)
                    {
                        bindings.insert(
                            binding.to_string(),
                            RuntimeBinding::Objects(vec![instance_id]),
                        );
                    }
                } else if let Some(player_id) =
                    self.resolve_player(&effect["recipient"], stack_object, bindings)
                {
                    // A departed source deals the damage with the effective
                    // traits it last had (CR 608.2h).
                    if spell_profile
                        .as_ref()
                        .is_some_and(|profile| profile.last_known)
                    {
                        self.deal_damage_amount_with_source_profile(
                            TargetRef::Player { player_id },
                            amount,
                            &damage_source_id,
                            false,
                            QuantityOrigin::Effect,
                            Some(provider),
                            spell_profile.as_ref(),
                        )?;
                    } else {
                        self.deal_damage_from_effect(
                            TargetRef::Player { player_id },
                            amount,
                            &damage_source_id,
                            provider,
                        )?;
                    }
                }
                self.bind_damaged_permanents(
                    effect,
                    damage_events_from,
                    Some(damage_source_id.as_str()),
                    bindings,
                );
                self.bind_damage_dealt(effect, damage_events_from, bindings);
            }
            Some("dealDividedDamage") => {
                self.deal_divided_damage(effect, stack_object, bindings, decisions, provider)?;
            }

            Some("fightPermanents") => {
                // A fight that does not happen (CR 701.14b) deals no damage.
                if let Some(binding) = effect["bindExcessToSecondAs"].as_str() {
                    bindings.insert(binding.to_string(), RuntimeBinding::Integer(0));
                }
                let Some(TargetRef::Permanent {
                    instance_id: first_id,
                }) = self.resolve_target(&effect["first"], stack_object, bindings)
                else {
                    return Ok(());
                };
                let Some(TargetRef::Permanent {
                    instance_id: second_id,
                }) = self.resolve_target(&effect["second"], stack_object, bindings)
                else {
                    return Ok(());
                };
                let Some((first_player, first_index)) = self.permanent_position(&first_id) else {
                    return Ok(());
                };
                let Some((second_player, second_index)) = self.permanent_position(&second_id)
                else {
                    return Ok(());
                };
                let first_power =
                    self.current_power(&self.state.players[first_player].battlefield[first_index]);
                let second_power = self
                    .current_power(&self.state.players[second_player].battlefield[second_index]);
                // CR 120.4a, 702.2c: any damage from a source with deathtouch
                // is lethal, so all of it beyond 1 is excess.
                let first_has_deathtouch = self.permanent_has_keyword(
                    &self.state.players[first_player].battlefield[first_index],
                    "deathtouch",
                );
                let second_remaining_toughness = self
                    .current_toughness(&self.state.players[second_player].battlefield[second_index])
                    .saturating_sub(
                        self.state.players[second_player].battlefield[second_index].damage_marked,
                    )
                    .max(0);
                let dealt = self.deal_damage_amount_from_effect(
                    TargetRef::Permanent {
                        instance_id: second_id.clone(),
                    },
                    first_power,
                    &first_id,
                    provider,
                )?;
                // Prevented or replaced damage is not dealt (CR 615.1).
                if let Some(binding) = effect["bindExcessToSecondAs"].as_str() {
                    let lethal = if first_has_deathtouch {
                        second_remaining_toughness.min(1)
                    } else {
                        second_remaining_toughness
                    };
                    bindings.insert(
                        binding.to_string(),
                        RuntimeBinding::Integer(dealt.saturating_sub(lethal).max(0)),
                    );
                }
                self.deal_damage_from_effect(
                    TargetRef::Permanent {
                        instance_id: first_id,
                    },
                    second_power,
                    &second_id,
                    provider,
                )?;
            }
            Some("tapPermanent") => {
                // The ability source is not a target reference; `tap this
                // permanent` names the resolving ability's own source.
                let instance_ids = if matches!(
                    value_kind(&effect["permanent"]),
                    Some("self" | "abilitySource")
                ) {
                    vec![stack_object.card.instance_id.clone()]
                } else if matches!(
                    value_kind(&effect["permanent"]),
                    Some("chosenTargets" | "decisionResult" | "boundObjects")
                ) {
                    // Declared targets, or a set chosen on resolution
                    // (`tap any number of untapped creatures you control`).
                    self.resolve_runtime_object_ids(
                        &effect["permanent"],
                        stack_object,
                        bindings,
                        decisions,
                    )
                    .unwrap_or_default()
                } else if value_kind(&effect["permanent"]) == Some("eachPermanent") {
                    // `tap all artifacts`: the shared object query fixes the
                    // affected set on resolution (CR 611.2c).
                    self.resolve_runtime_object_ids_checked(
                        &effect["permanent"],
                        stack_object,
                        bindings,
                        decisions,
                    )?
                } else {
                    self.resolve_target(&effect["permanent"], stack_object, bindings)
                        .and_then(|target| match target {
                            TargetRef::Permanent { instance_id } => Some(vec![instance_id]),
                            _ => None,
                        })
                        .unwrap_or_default()
                };
                let mut tapped_sources = Vec::new();
                for instance_id in instance_ids {
                    if self.permanent_position(&instance_id).is_some()
                        && let Some(source) = self.tap_permanent(&instance_id)?
                    {
                        tapped_sources.push(source);
                    }
                }
                // `for each creature tapped this way` (CR 608.2c): only the
                // permanents this action actually tapped.
                if let Some(binding) = effect["bind"].as_str() {
                    bindings.insert(
                        binding.to_string(),
                        RuntimeBinding::Objects(
                            tapped_sources
                                .iter()
                                .map(|source| source.instance_id.clone())
                                .collect(),
                        ),
                    );
                }
                self.enqueue_permanents_tapped_triggers(&tapped_sources);
            }
            Some("tapPermanents") => {
                let excluded_controller = effect
                    .get("excludedController")
                    .and_then(|player| self.resolve_player(player, stack_object, bindings));
                let instance_ids = self
                    .state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|permanent| {
                        excluded_controller
                            .as_ref()
                            .is_none_or(|player_id| permanent.controller != *player_id)
                            && matches_card_filter(
                                object_predicate::DefinitionView::for_permanent(permanent),
                                &effect["where"],
                            )
                    })
                    .map(|permanent| permanent.instance_id.clone())
                    .collect::<Vec<_>>();
                let mut tapped_sources = Vec::new();
                for instance_id in instance_ids {
                    if let Some(source) = self.tap_permanent(&instance_id)? {
                        tapped_sources.push(source);
                    }
                }
                self.enqueue_permanents_tapped_triggers(&tapped_sources);
            }
            Some("untapPermanent") => {
                let instance_id = match self.prepare_permanent_action_subject(
                    effect,
                    stack_object,
                    bindings,
                    decisions,
                )? {
                    permanent_subject::PermanentSubjectResolution::Unavailable => {
                        return Ok(());
                    }
                    permanent_subject::PermanentSubjectResolution::Resolved(ids) => {
                        ids.into_iter().next()
                    }
                    permanent_subject::PermanentSubjectResolution::Historical => {
                        if value_kind(&effect["permanent"]) == Some("observedEventObject") {
                            self.resolve_observed_event_permanent(
                                &effect["permanent"],
                                stack_object,
                            )?
                        } else if matches!(
                            value_kind(&effect["permanent"]),
                            Some("self" | "abilitySource")
                        ) {
                            Some(stack_object.card.instance_id.clone())
                        } else {
                            self.resolve_target(&effect["permanent"], stack_object, bindings)
                                .and_then(|target| match target {
                                    TargetRef::Permanent { instance_id } => Some(instance_id),
                                    _ => None,
                                })
                        }
                    }
                };
                if let Some(instance_id) = instance_id
                    && self.attempt_untap_permanent(&instance_id)
                        == untap_attempt::UntapAttemptOutcome::Untapped
                {
                    self.record_event(
                        "permanentUntapped",
                        Some(stack_object.controller.clone()),
                        Some(instance_id),
                        json!({ "reason": "effect" }),
                    );
                }
            }
            Some("untapPermanents") => {
                let mut attempted = BTreeSet::new();
                for instance_id in self
                    .resolve_runtime_object_ids(
                        &effect["objects"],
                        stack_object,
                        bindings,
                        decisions,
                    )
                    .unwrap_or_default()
                {
                    if attempted.insert(instance_id.clone())
                        && self.attempt_untap_permanent(&instance_id)
                            == untap_attempt::UntapAttemptOutcome::Untapped
                    {
                        self.record_event(
                            "permanentUntapped",
                            Some(stack_object.controller.clone()),
                            Some(instance_id),
                            json!({ "reason": "effect" }),
                        );
                    }
                }
            }
            Some("untapPermanentsMatching") => {
                let Some(player_id) =
                    self.resolve_player(&effect["player"], stack_object, bindings)
                else {
                    return Ok(());
                };
                let player_index = self.player_index(&player_id)?;
                let instance_ids = self.state.players[player_index]
                    .battlefield
                    .iter()
                    .filter(|permanent| {
                        (!effect["excludeSource"].as_bool().unwrap_or(false)
                            || permanent.instance_id != stack_object.card.instance_id)
                            && matches_card_filter(
                                object_predicate::DefinitionView::for_permanent(permanent),
                                &effect["where"],
                            )
                    })
                    .map(|permanent| permanent.instance_id.clone())
                    .collect::<Vec<_>>();
                for instance_id in instance_ids {
                    if self.attempt_untap_permanent(&instance_id)
                        == untap_attempt::UntapAttemptOutcome::Untapped
                    {
                        self.record_event(
                            "permanentUntapped",
                            Some(player_id.clone()),
                            Some(instance_id),
                            json!({ "reason": "effect" }),
                        );
                    }
                }
            }
            Some("untapAttackingPermanents") => {
                let instance_ids = self
                    .state
                    .combat
                    .attackers
                    .iter()
                    .map(|attacker| attacker.attacker_id.clone())
                    .collect::<Vec<_>>();
                // The shared untap attempt (prohibitions, stun counters and
                // untap observers), like every other untap effect.
                for instance_id in instance_ids {
                    if self.attempt_untap_permanent(&instance_id)
                        == untap_attempt::UntapAttemptOutcome::Untapped
                    {
                        self.record_event(
                            "permanentUntapped",
                            Some(stack_object.controller.clone()),
                            Some(instance_id),
                            json!({ "reason": "effect" }),
                        );
                    }
                }
            }
            // A written anchor names the phase the added phases follow.
            Some("addCombatPhase") if effect.get("after").is_some() => {
                self.schedule_added_combat_phase(effect);
            }
            Some("addCombatPhase") => {
                self.state.rule_modifiers.push(json!({
                    "kind": "additionalCombat",
                    "playerId": stack_object.controller,
                    "landCreaturesOnly": false,
                    "turn": self.state.turn_number,
                }));
            }
            Some("chosenPermanentsDealPowerDamage") => {
                let source_ids = self
                    .resolve_runtime_object_ids(
                        &effect["sources"],
                        stack_object,
                        bindings,
                        decisions,
                    )
                    .unwrap_or_default();
                let Some(TargetRef::Permanent {
                    instance_id: recipient_id,
                }) = self.resolve_target(&effect["recipient"], stack_object, bindings)
                else {
                    return Ok(());
                };
                for source_id in source_ids {
                    let Some((player_index, card_index)) = self.permanent_position(&source_id)
                    else {
                        continue;
                    };
                    let power = self
                        .current_power(&self.state.players[player_index].battlefield[card_index]);
                    self.deal_damage_from_effect(
                        TargetRef::Permanent {
                            instance_id: recipient_id.clone(),
                        },
                        power,
                        &source_id,
                        provider,
                    )?;
                }
            }
            _ => {
                return Err(EngineError::new(format!(
                    "unsupported effect reached execution: {}",
                    value_kind(effect).unwrap_or("missingKind")
                )));
            }
        }
        Ok(())
    }

    /// Records under the action's `bind` the permanents its damage events
    /// since `from` show it actually dealt damage to (prevented damage is
    /// not dealt, CR 615.1), each once, in event order. Without a source
    /// (nothing could deal the damage) the set is empty.
    fn bind_damaged_permanents(
        &self,
        effect: &Value,
        from: usize,
        source_id: Option<&str>,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
    ) {
        let Some(binding) = effect["bind"].as_str() else {
            return;
        };
        let mut damaged = Vec::<String>::new();
        if let Some(source_id) = source_id {
            for event in self.state.events.iter().skip(from) {
                if event.kind == "damageDealt"
                    && event.detail["source"].as_str() == Some(source_id)
                    && event.detail["amount"]
                        .as_i64()
                        .is_some_and(|amount| amount > 0)
                    && let Some(instance_id) = event.card_instance_id.as_ref()
                    && !damaged.contains(instance_id)
                {
                    damaged.push(instance_id.clone());
                }
            }
        }
        bindings.insert(binding.to_string(), RuntimeBinding::Objects(damaged));
    }

    /// `bindDealtAs`: the total damage this action actually dealt to all
    /// its recipients after prevention (CR 120.3, 608.2c `the damage dealt
    /// this way`), summed from the damage events it recorded; zero when it
    /// dealt none.
    fn bind_damage_dealt(
        &self,
        effect: &Value,
        from: usize,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
    ) {
        self.bind_damaged_players(effect, from, bindings);
        let Some(binding) = effect["bindDealtAs"].as_str() else {
            return;
        };
        let dealt = self
            .state
            .events
            .iter()
            .skip(from)
            .filter(|event| event.kind == "damageDealt")
            .filter_map(|event| event.detail["amount"].as_i64())
            .filter(|amount| *amount > 0)
            .sum::<i64>();
        bindings.insert(
            binding.to_string(),
            RuntimeBinding::Integer(i32::try_from(dealt).unwrap_or(i32::MAX)),
        );
    }

    /// `bindDamagedPlayersAs`: how many distinct players this action
    /// actually dealt damage to after prevention (CR 120.3, 615.1, 608.2c
    /// `a player is dealt damage this way`), from the player damage events
    /// it recorded; zero when it dealt none to a player.
    fn bind_damaged_players(
        &self,
        effect: &Value,
        from: usize,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
    ) {
        let Some(binding) = effect["bindDamagedPlayersAs"].as_str() else {
            return;
        };
        let mut damaged = Vec::<&str>::new();
        for event in self.state.events.iter().skip(from) {
            if event.kind == "damageDealt"
                && event.card_instance_id.is_none()
                && event.detail["amount"]
                    .as_i64()
                    .is_some_and(|amount| amount > 0)
                && let Some(player_id) = event.player_id.as_deref()
                && !damaged.contains(&player_id)
            {
                damaged.push(player_id);
            }
        }
        bindings.insert(
            binding.to_string(),
            RuntimeBinding::Integer(i32::try_from(damaged.len()).unwrap_or(i32::MAX)),
        );
    }
}

/// The share of each declared target of a divided damage (CR 601.2d),
/// in declaration order: the shares announced with the targets, or the
/// amount divided evenly by the number of declared targets, rounded down.
/// The division is fixed on declaration; a target that became illegal is
/// skipped without redistributing its share (CR 608.2b).
fn divided_damage_shares(
    division: DividedDamageShares<'_>,
    declared_targets: usize,
) -> Result<Vec<i32>, EngineError> {
    match division {
        DividedDamageShares::Announced(shares) => {
            if shares.len() != declared_targets || shares.iter().any(|share| *share <= 0) {
                return Err(EngineError::new(
                    "divided damage needs one positive share per declared target",
                ));
            }
            Ok(shares.to_vec())
        }
        DividedDamageShares::EvenlyRoundedDown(amount) => {
            let count = i32::try_from(declared_targets).unwrap_or(i32::MAX).max(1);
            Ok(vec![amount.max(0) / count; declared_targets])
        }
    }
}

/// How a divided damage states its shares.
enum DividedDamageShares<'a> {
    Announced(&'a [i32]),
    EvenlyRoundedDown(i32),
}

impl GameEngine {
    /// `dealDividedDamage` (CR 601.2d): the typed source deals each declared
    /// target of `targetsDecisionId` its share; a target removed as illegal
    /// on resolution is dealt nothing (CR 608.2b).
    fn deal_divided_damage(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let targets_id = effect["targetsDecisionId"]
            .as_str()
            .ok_or_else(|| EngineError::new("divided damage names no target declaration"))?;
        let declared = decisions
            .get(targets_id)
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let announced;
        let division = match effect["divisionDecisionId"].as_str() {
            Some(division_id) => {
                announced = decisions
                    .get(division_id)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|share| {
                        share
                            .as_i64()
                            .and_then(|share| i32::try_from(share).ok())
                            .ok_or_else(|| {
                                EngineError::new("a divided damage share is not an integer")
                            })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                DividedDamageShares::Announced(&announced)
            }
            None => {
                let amount = self
                    .runtime_numeric_expression(
                        &effect["amount"],
                        stack_object,
                        bindings,
                        decisions,
                    )
                    .ok_or_else(|| EngineError::new("divided damage amount has no value"))?;
                DividedDamageShares::EvenlyRoundedDown(amount)
            }
        };
        let shares = divided_damage_shares(division, declared)?;
        let Some(damage_source) =
            self.resolve_effect_damage_source(effect.get("source"), stack_object, bindings)?
        else {
            return Ok(());
        };
        for (index, share) in shares.into_iter().enumerate() {
            let key = if declared == 1 {
                targets_id.to_string()
            } else {
                format!("{targets_id}:{index}")
            };
            if share <= 0 {
                continue;
            }
            let Some(target) = stack_object
                .targets
                .get(&key)
                .filter(|target| self.target_is_legal_for_stack_object(&key, target, stack_object))
                .cloned()
            else {
                continue;
            };
            self.deal_damage_amount_with_source_profile(
                target,
                share,
                &damage_source.instance_id,
                false,
                QuantityOrigin::Effect,
                Some(&mut *provider),
                damage_source.profile.as_ref(),
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "damage_division_tests.rs"]
mod damage_division_tests;
