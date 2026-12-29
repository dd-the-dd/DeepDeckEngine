//! Legal casts from hand by an alternative keyword cost.

use super::super::super::*;

impl GameEngine {
    /// Casts a prototype card prototyped.
    pub(super) fn push_prototype_cast_actions(
        &self,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        player: &EnginePlayer,
        active_main: bool,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
        for card in &player.hand {
            let Some(prototype) = prototype_ability(&card.definition) else {
                continue;
            };
            let instant_timing = has_keyword(&card.definition, "flash")
                || self.player_casts_with_flash(&player.id)
                || self.card_casts_with_static_flash(&player.id, &card.definition, "hand");
            if !instant_timing && !(active_main && self.state.stack.is_empty()) {
                continue;
            }
            let prototype_cost = prototype["cost"]["manaCost"].as_str().unwrap_or_default();
            let prototype_power = integer_value(&prototype["power"]).unwrap_or(0);
            let prototype_toughness = integer_value(&prototype["toughness"]).unwrap_or(0);
            let mut prototype_definition = card.definition.clone();
            prototype_definition.mana_cost = prototype_cost.to_string();
            prototype_definition.power = Some(prototype_power.to_string());
            prototype_definition.toughness = Some(prototype_toughness.to_string());
            let mut prototype_card = card.clone();
            prototype_card.definition = prototype_definition.clone();
            if !self.spell_cast_legality_allows(&player.id, &prototype_card, "hand") {
                continue;
            }
            let Some(declarations) = session.declarations_for_card_source(
                &prototype_definition,
                &player.id,
                Some(card),
            )?
            else {
                continue;
            };
            for (declaration_index, declaration) in declarations.into_iter().enumerate() {
                let mut decisions = declaration.decisions;
                decisions.insert("usePrototype".to_string(), Value::Bool(true));
                decisions.insert(
                    "prototypeManaCost".to_string(),
                    Value::String(prototype_cost.to_string()),
                );
                decisions.insert("prototypePower".to_string(), Value::from(prototype_power));
                decisions.insert(
                    "prototypeToughness".to_string(),
                    Value::from(prototype_toughness),
                );
                decisions.insert(
                    "castSourceZone".to_string(),
                    Value::String("hand".to_string()),
                );
                let costs = self.checked_casting_mana_costs_for_base_components(
                    &prototype_definition,
                    &player.id,
                    &decisions,
                    Some(card),
                    vec![prototype_cost.to_string()],
                    Vec::new(),
                    0,
                )?;
                let reserved = self.casting_reservations(
                    &prototype_definition,
                    &player.id,
                    &decisions,
                    &declaration.targets,
                );
                let Some(payment) = session.payment_for_mana_costs(
                    player_index,
                    &costs,
                    &reserved,
                    Some(&prototype_definition),
                )?
                else {
                    continue;
                };
                decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
                if !payment.pool_indices.is_empty() {
                    decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                }
                actions.push(LegalAction {
                    id: format!("cast:prototype:{}:{declaration_index}", card.instance_id),
                    kind: ActionKind::CastSpell,
                    player_id: player.id.clone(),
                    label: format!(
                        "Prototype {} ({prototype_cost}, {prototype_power}/{prototype_toughness})",
                        card.definition.name
                    ),
                    card_instance_id: Some(card.instance_id.clone()),
                    payment_sources: payment
                        .activations
                        .iter()
                        .map(|activation| activation.source_id.clone())
                        .collect(),
                    decisions,
                    targets: declaration.targets,
                    target_order: declaration.target_order,
                    attacker_id: None,
                    blocker_id: None,
                });
            }
        }
        Ok(())
    }

    /// Casts a morph or disguise card face down.
    pub(super) fn push_face_down_cast_actions(
        &self,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        player: &EnginePlayer,
        active_main: bool,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
        if active_main && self.state.stack.is_empty() {
            for card in &player.hand {
                if morph_ability(&card.definition).is_none() {
                    continue;
                }
                let face_down_definition = face_down_creature_definition(&card.definition);
                if self.card_casting_prohibited(&player.id, &face_down_definition) {
                    continue;
                }
                let mut decisions = BTreeMap::from([
                    ("castFaceDown".to_string(), Value::Bool(true)),
                    (
                        "castSourceZone".to_string(),
                        Value::String("hand".to_string()),
                    ),
                ]);
                let costs = self.checked_casting_mana_costs_for_base_components(
                    &face_down_definition,
                    &player.id,
                    &decisions,
                    Some(card),
                    vec!["{3}".to_string()],
                    Vec::new(),
                    0,
                )?;
                let Some(payment) = session.payment_for_mana_costs(
                    player_index,
                    &costs,
                    &CostReservations::new(),
                    Some(&face_down_definition),
                )?
                else {
                    continue;
                };
                decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
                if !payment.pool_indices.is_empty() {
                    decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                }
                actions.push(LegalAction {
                    id: format!("cast:morph:{}", card.instance_id),
                    kind: ActionKind::CastSpell,
                    player_id: player.id.clone(),
                    label: "Cast a creature face down ({3})".to_string(),
                    card_instance_id: Some(card.instance_id.clone()),
                    payment_sources: payment
                        .activations
                        .iter()
                        .map(|activation| activation.source_id.clone())
                        .collect(),
                    decisions,
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                });
            }
        }
        Ok(())
    }

    /// Casts a card for its blitz cost.
    pub(super) fn push_blitz_cast_actions(
        &self,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        player: &EnginePlayer,
        active_main: bool,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
        for card in &player.hand {
            let Some(blitz_cost) = blitz_cost(&card.definition) else {
                continue;
            };
            if !(active_main && self.state.stack.is_empty()) {
                continue;
            }
            let Some(declarations) =
                session.declarations_for_card_source(&card.definition, &player.id, Some(card))?
            else {
                continue;
            };
            for (declaration_index, declaration) in declarations.into_iter().enumerate() {
                let life_cost = self.casting_additional_life_cost(
                    &card.definition,
                    &player.id,
                    &declaration.decisions,
                );
                if !self.can_pay_life_for(&player.id, life_cost, life::LifePaymentUse::CastSpell) {
                    continue;
                }
                let mut decisions = declaration.decisions;
                decisions.insert("useBlitz".to_string(), Value::Bool(true));
                decisions.insert(
                    "castSourceZone".to_string(),
                    Value::String("hand".to_string()),
                );
                let costs = self.checked_casting_mana_costs_for_base_components(
                    &card.definition,
                    &player.id,
                    &decisions,
                    Some(card),
                    vec![blitz_cost.to_string()],
                    Vec::new(),
                    0,
                )?;
                let reserved = self.casting_reservations(
                    &card.definition,
                    &player.id,
                    &decisions,
                    &declaration.targets,
                );
                let Some(payment) = session.payment_for_mana_costs(
                    player_index,
                    &costs,
                    &reserved,
                    Some(&card.definition),
                )?
                else {
                    continue;
                };
                decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
                if !payment.pool_indices.is_empty() {
                    decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                }
                if life_cost > 0 {
                    decisions.insert("castingLifePayment".to_string(), Value::from(life_cost));
                }
                actions.push(LegalAction {
                    id: format!("cast:blitz:{}:{declaration_index}", card.instance_id),
                    kind: ActionKind::CastSpell,
                    player_id: player.id.clone(),
                    label: format!("Blitz {} ({blitz_cost})", card.definition.name),
                    card_instance_id: Some(card.instance_id.clone()),
                    payment_sources: payment
                        .activations
                        .iter()
                        .map(|activation| activation.source_id.clone())
                        .collect(),
                    decisions,
                    targets: declaration.targets,
                    target_order: declaration.target_order,
                    attacker_id: None,
                    blocker_id: None,
                });
            }
        }
        Ok(())
    }

    /// Casts a card for its dash cost.
    pub(super) fn push_dash_cast_actions(
        &self,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        player: &EnginePlayer,
        active_main: bool,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
        for card in &player.hand {
            let Some(dash_cost) = dash_cost(&card.definition) else {
                continue;
            };
            if !(active_main && self.state.stack.is_empty()) {
                continue;
            }
            let Some(declarations) =
                session.declarations_for_card_source(&card.definition, &player.id, Some(card))?
            else {
                continue;
            };
            for (declaration_index, declaration) in declarations.into_iter().enumerate() {
                let life_cost = self.casting_additional_life_cost(
                    &card.definition,
                    &player.id,
                    &declaration.decisions,
                );
                if !self.can_pay_life_for(&player.id, life_cost, life::LifePaymentUse::CastSpell) {
                    continue;
                }
                let mut decisions = declaration.decisions;
                decisions.insert("useDash".to_string(), Value::Bool(true));
                decisions.insert(
                    "castSourceZone".to_string(),
                    Value::String("hand".to_string()),
                );
                let costs = self.checked_casting_mana_costs_for_base_components(
                    &card.definition,
                    &player.id,
                    &decisions,
                    Some(card),
                    vec![dash_cost.to_string()],
                    Vec::new(),
                    0,
                )?;
                let reserved = self.casting_reservations(
                    &card.definition,
                    &player.id,
                    &decisions,
                    &declaration.targets,
                );
                let Some(payment) = session.payment_for_mana_costs(
                    player_index,
                    &costs,
                    &reserved,
                    Some(&card.definition),
                )?
                else {
                    continue;
                };
                decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
                if !payment.pool_indices.is_empty() {
                    decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                }
                if life_cost > 0 {
                    decisions.insert("castingLifePayment".to_string(), Value::from(life_cost));
                }
                actions.push(LegalAction {
                    id: format!("cast:dash:{}:{declaration_index}", card.instance_id),
                    kind: ActionKind::CastSpell,
                    player_id: player.id.clone(),
                    label: format!("Dash {} ({dash_cost})", card.definition.name),
                    card_instance_id: Some(card.instance_id.clone()),
                    payment_sources: payment
                        .activations
                        .iter()
                        .map(|activation| activation.source_id.clone())
                        .collect(),
                    decisions,
                    targets: declaration.targets,
                    target_order: declaration.target_order,
                    attacker_id: None,
                    blocker_id: None,
                });
            }
        }
        Ok(())
    }

    /// Casts a card for its warp cost.
    pub(super) fn push_warp_cast_actions(
        &self,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        player: &EnginePlayer,
        active_main: bool,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
        for card in &player.hand {
            let warp_cost = card.definition.printed_rules().iter().find_map(|rule| {
                (value_kind(rule) == Some("keywordAbility")
                    && paid_hand_keyword_supported(&rule["ability"], "warp"))
                .then(|| rule["ability"]["cost"]["manaCost"].as_str())
                .flatten()
            });
            let Some(warp_cost) = warp_cost else {
                continue;
            };
            let instant_timing = is_instant(&card.definition)
                || has_keyword(&card.definition, "flash")
                || self.player_casts_with_flash(&player.id)
                || self.card_casts_with_static_flash(&player.id, &card.definition, "hand");
            if !instant_timing && !(active_main && self.state.stack.is_empty()) {
                continue;
            }
            let Some(declarations) =
                session.declarations_for_card_source(&card.definition, &player.id, Some(card))?
            else {
                continue;
            };
            for (declaration_index, declaration) in declarations.into_iter().enumerate() {
                let life_cost = self.casting_additional_life_cost(
                    &card.definition,
                    &player.id,
                    &declaration.decisions,
                );
                if !self.can_pay_life_for(&player.id, life_cost, life::LifePaymentUse::CastSpell) {
                    continue;
                }
                let x_value = declaration
                    .decisions
                    .get("xValue")
                    .and_then(Value::as_i64)
                    .unwrap_or(0)
                    .max(0);
                let resolved_warp_cost = warp_cost.replace("{X}", &format!("{{{x_value}}}"));
                let mut decisions = declaration.decisions;
                decisions.insert("useWarp".to_string(), Value::Bool(true));
                decisions.insert(
                    "castSourceZone".to_string(),
                    Value::String("hand".to_string()),
                );
                let costs = self.checked_casting_mana_costs_for_base_components(
                    &card.definition,
                    &player.id,
                    &decisions,
                    Some(card),
                    vec![resolved_warp_cost.clone()],
                    Vec::new(),
                    0,
                )?;
                let reserved = self.casting_reservations(
                    &card.definition,
                    &player.id,
                    &decisions,
                    &declaration.targets,
                );
                let Some(payment) = session.payment_for_mana_costs(
                    player_index,
                    &costs,
                    &reserved,
                    Some(&card.definition),
                )?
                else {
                    continue;
                };
                decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
                if !payment.pool_indices.is_empty() {
                    decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                }
                if life_cost > 0 {
                    decisions.insert("castingLifePayment".to_string(), Value::from(life_cost));
                }
                actions.push(LegalAction {
                    id: format!("cast:warp:{}:{declaration_index}", card.instance_id),
                    kind: ActionKind::CastSpell,
                    player_id: player.id.clone(),
                    label: format!("Warp {} ({resolved_warp_cost})", card.definition.name),
                    card_instance_id: Some(card.instance_id.clone()),
                    payment_sources: payment
                        .activations
                        .iter()
                        .map(|activation| activation.source_id.clone())
                        .collect(),
                    decisions,
                    targets: declaration.targets,
                    target_order: declaration.target_order,
                    attacker_id: None,
                    blocker_id: None,
                });
            }
        }
        Ok(())
    }
}
