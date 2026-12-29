//! Legal special actions.

use super::super::super::*;

impl GameEngine {
    /// Puts an eligible companion into hand.
    pub(super) fn push_companion_actions(
        &self,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        player: &EnginePlayer,
        active_main: bool,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
        if active_main
            && self.state.stack.is_empty()
            && !self.state.events.iter().any(|event| {
                event.kind == "companionMovedToHand"
                    && event.player_id.as_deref() == Some(player.id.as_str())
            })
        {
            for card in player.sideboard.iter().filter(|card| {
                card.flags
                    .get("companionEligible")
                    .copied()
                    .unwrap_or(false)
            }) {
                let Some(ability) = companion_ability(&card.definition) else {
                    continue;
                };
                let Some(mana_cost) = ability["acquisitionCost"]["manaCost"].as_str() else {
                    continue;
                };
                let Some(payment) = session.payment_for_mana_costs(
                    player_index,
                    &[mana_cost.to_string()],
                    &CostReservations::new(),
                    None,
                )?
                else {
                    continue;
                };
                let mut decisions = BTreeMap::from([
                    ("companionToHand".to_string(), Value::Bool(true)),
                    ("manaPayment".to_string(), mana_payment_decision(&payment)),
                ]);
                if !payment.pool_indices.is_empty() {
                    decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                }
                actions.push(LegalAction {
                    id: format!("companionToHand:{}", card.instance_id),
                    kind: ActionKind::ActivateAbility,
                    player_id: player.id.clone(),
                    label: format!("Put {} into your hand", card.definition.name),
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

    /// Plays a land.
    pub(super) fn push_land_play_actions(
        &self,
        player: &EnginePlayer,
        active_main: bool,
        card_sources: &[(&CardInstance, &str)],
        was_discarded_this_turn: &dyn Fn(&CardInstance) -> bool,
        has_mayhem: &dyn Fn(&CardInstance) -> bool,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
        let land_plays_used = i32::try_from(
            self.state
                .events
                .iter()
                .filter(|event| {
                    event.turn_number == self.state.turn_number
                        && event.kind == "landPlayed"
                        && event.player_id.as_deref() == Some(player.id.as_str())
                })
                .count(),
        )
        .unwrap_or(i32::MAX);
        let land_play_limit = 1_i32.saturating_add(self.additional_land_play_count(&player.id));
        if active_main
            && self.state.stack.is_empty()
            && land_plays_used < land_play_limit
            && !self.player_action_prohibited(&player.id, "playLand")
        {
            let land_sources = card_sources.iter().flat_map(|(card, source_zone)| {
                let faces = split_face_definitions(&card.definition);
                if faces.is_empty() {
                    return is_land(&card.definition)
                        .then(|| vec![((*card).clone(), *source_zone, None)])
                        .unwrap_or_default();
                }
                faces
                    .into_iter()
                    .enumerate()
                    .filter(|(_, definition)| is_land(definition))
                    .map(|(face_index, definition)| {
                        let mut land_card = (*card).clone();
                        land_card.definition = definition.into();
                        (land_card, *source_zone, Some(face_index))
                    })
                    .collect::<Vec<_>>()
            });
            for (card, source_zone, face_index) in land_sources {
                // CR 400.1: a prohibition of land plays from this zone.
                if self.land_play_from_zone_prohibited(&player.id, source_zone) {
                    continue;
                }
                // A land play is not a cast, but its entry can still be
                // prohibited for a creature card in its original source zone.
                if self
                    .battlefield_entry_admission_for_id(&card.instance_id, source_zone)
                    .is_prohibited()
                {
                    continue;
                }
                let mut decisions = BTreeMap::new();
                decisions.insert(
                    "castSourceZone".to_string(),
                    Value::String(source_zone.to_string()),
                );
                if source_zone == "graveyard" && has_mayhem(&card) && was_discarded_this_turn(&card)
                {
                    decisions.insert("useMayhem".to_string(), Value::Bool(true));
                }
                if let Some(face_index) = face_index {
                    decisions.insert("splitFaceIndex".to_string(), Value::from(face_index));
                }
                let action_id = face_index.map_or_else(
                    || format!("play:{source_zone}:{}", card.instance_id),
                    |index| format!("play:{source_zone}:{}:{index}", card.instance_id),
                );
                actions.push(LegalAction {
                    id: action_id,
                    kind: ActionKind::PlayLand,
                    player_id: player.id.clone(),
                    label: format!("Play {} as land", card.definition.name),
                    card_instance_id: Some(card.instance_id.clone()),
                    payment_sources: Vec::new(),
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

    /// Foretells a card from hand.
    pub(super) fn push_foretell_actions(
        &self,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        player: &EnginePlayer,
        card: &CardInstance,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
        if player_index == self.state.active_player {
            for (rule_index, rule) in card.definition.printed_rules().iter().enumerate() {
                if value_kind(rule) != Some("keywordAbility")
                    || !foretell_ability_supported(&rule["ability"])
                {
                    continue;
                }
                let Some(payment) = session.payment_for_mana_costs(
                    player_index,
                    &["{2}".to_string()],
                    &CostReservations::new(),
                    None,
                )?
                else {
                    continue;
                };
                let mut decisions = BTreeMap::from([
                    ("foretell".to_string(), Value::Bool(true)),
                    (
                        "abilityRuleIndex".to_string(),
                        Value::from(rule_index as u64),
                    ),
                    ("manaPayment".to_string(), mana_payment_decision(&payment)),
                ]);
                if !payment.pool_indices.is_empty() {
                    decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                }
                actions.push(LegalAction {
                    id: format!("foretell:{}:{rule_index}", card.instance_id),
                    kind: ActionKind::ActivateAbility,
                    player_id: player.id.clone(),
                    label: format!("Foretell {} ({{2}})", card.definition.name),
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

    /// Suspends a card from hand.
    pub(super) fn push_suspend_actions(
        &self,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        player: &EnginePlayer,
        active_main: bool,
        card: &CardInstance,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
        for (rule_index, rule) in card.definition.printed_rules().iter().enumerate() {
            if value_kind(rule) != Some("keywordAbility")
                || !suspend_ability_supported(&rule["ability"])
            {
                continue;
            }
            let instant_timing = is_instant(&card.definition)
                || has_keyword(&card.definition, "flash")
                || self.player_casts_with_flash(&player.id)
                || self.card_casts_with_static_flash(&player.id, &card.definition, "hand");
            if !instant_timing && !(active_main && self.state.stack.is_empty()) {
                continue;
            }
            let mana_cost = rule["ability"]["cost"]["manaCost"]
                .as_str()
                .expect("supported suspend has a mana cost");
            let Some(payment) = session.payment_for_mana_costs(
                player_index,
                &[mana_cost.to_string()],
                &CostReservations::new(),
                None,
            )?
            else {
                continue;
            };
            let mut decisions = BTreeMap::from([
                ("suspend".to_string(), Value::Bool(true)),
                (
                    "abilityRuleIndex".to_string(),
                    Value::from(rule_index as u64),
                ),
                ("manaPayment".to_string(), mana_payment_decision(&payment)),
            ]);
            if !payment.pool_indices.is_empty() {
                decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
            }
            actions.push(LegalAction {
                id: format!("suspend:{}:{rule_index}", card.instance_id),
                kind: ActionKind::ActivateAbility,
                player_id: player.id.clone(),
                label: format!("Suspend {} ({mana_cost})", card.definition.name),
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
        Ok(())
    }

    /// Plots a card from hand.
    pub(super) fn push_plot_actions(
        &self,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        player: &EnginePlayer,
        active_main: bool,
        card: &CardInstance,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
        if active_main && self.state.stack.is_empty() {
            for (rule_index, rule) in card.definition.printed_rules().iter().enumerate() {
                if value_kind(rule) != Some("keywordAbility")
                    || !plot_ability_supported(&rule["ability"])
                {
                    continue;
                }
                let mana_cost = rule["ability"]["cost"]["manaCost"]
                    .as_str()
                    .expect("supported plot has a mana cost");
                let Some(payment) = session.payment_for_mana_costs(
                    player_index,
                    &[mana_cost.to_string()],
                    &CostReservations::new(),
                    None,
                )?
                else {
                    continue;
                };
                let mut decisions = BTreeMap::from([
                    ("plot".to_string(), Value::Bool(true)),
                    (
                        "abilityRuleIndex".to_string(),
                        Value::from(rule_index as u64),
                    ),
                    ("manaPayment".to_string(), mana_payment_decision(&payment)),
                ]);
                if !payment.pool_indices.is_empty() {
                    decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                }
                actions.push(LegalAction {
                    id: format!("plot:{}:{rule_index}", card.instance_id),
                    kind: ActionKind::ActivateAbility,
                    player_id: player.id.clone(),
                    label: format!("Plot {} ({mana_cost})", card.definition.name),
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

    /// Unlocks a door of a Room.
    pub(super) fn push_room_unlock_actions(
        &self,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        player: &EnginePlayer,
        active_main: bool,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
        if active_main && self.state.stack.is_empty() {
            for permanent in player
                .battlefield
                .iter()
                .filter(|permanent| is_room_definition(&permanent.definition))
            {
                for (door_index, mana_cost) in room_mana_costs(&permanent.definition)
                    .into_iter()
                    .enumerate()
                {
                    if permanent
                        .flags
                        .get(&format!("roomDoor{door_index}Unlocked"))
                        .copied()
                        .unwrap_or(false)
                    {
                        continue;
                    }
                    let Some(payment) = session.payment_for_mana_costs(
                        player_index,
                        std::slice::from_ref(&mana_cost),
                        &CostReservations::new(),
                        None,
                    )?
                    else {
                        continue;
                    };
                    let mut decisions = BTreeMap::from([
                        ("roomUnlockDoor".to_string(), Value::from(door_index)),
                        ("manaPayment".to_string(), mana_payment_decision(&payment)),
                    ]);
                    if !payment.pool_indices.is_empty() {
                        decisions
                            .insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                    }
                    actions.push(LegalAction {
                        id: format!("unlockRoom:{}:{door_index}", permanent.instance_id),
                        kind: ActionKind::ActivateAbility,
                        player_id: player.id.clone(),
                        label: format!(
                            "Unlock door {} of {} ({mana_cost})",
                            door_index + 1,
                            permanent.definition.name
                        ),
                        card_instance_id: Some(permanent.instance_id.clone()),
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
        }
        Ok(())
    }

    /// Turns a face-down permanent face up.
    pub(super) fn push_turn_face_up_actions(
        &self,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        player: &EnginePlayer,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
        for permanent in player.battlefield.iter().filter(|permanent| {
            permanent.flags.get("faceDown") == Some(&true)
                && !self.face_up_prohibited(permanent)
                && permanent
                    .printed_definition
                    .as_deref()
                    .is_some_and(is_creature)
                // An instruction's face-down permanent turns up only by morph
                // or disguise (CR 702.37e, 702.168d; `face_status.rs`).
                && (permanent.flags.get(effect_domains::TURNED_FACE_DOWN_BY_EFFECT) != Some(&true)
                    || permanent
                        .printed_definition
                        .as_ref()
                        .is_some_and(|printed| morph_ability(printed).is_some()))
        }) {
            let printed = permanent
                .printed_definition
                .as_ref()
                .expect("face-down creature has printed characteristics");
            // CR 702.37e: a nonmana morph cost is paid by the special action.
            if let Some(cost) = Self::face_up_cost_program(printed) {
                if self.face_up_cost_program_payable(permanent, &cost)? {
                    actions.push(LegalAction {
                        id: format!("turnFaceUp:{}", permanent.instance_id),
                        kind: ActionKind::ActivateAbility,
                        player_id: player.id.clone(),
                        label: "Turn face up (pay its morph cost)".to_string(),
                        card_instance_id: Some(permanent.instance_id.clone()),
                        payment_sources: Vec::new(),
                        decisions: BTreeMap::from([("turnFaceUp".to_string(), Value::Bool(true))]),
                        targets: BTreeMap::new(),
                        target_order: Vec::new(),
                        attacker_id: None,
                        blocker_id: None,
                    });
                }
                continue;
            }
            let mana_cost = morph_ability(printed)
                .and_then(|ability| ability["cost"]["manaCost"].as_str())
                .unwrap_or(&printed.mana_cost)
                .to_string();
            let Some(payment) = session.payment_for_mana_costs(
                player_index,
                std::slice::from_ref(&mana_cost),
                &CostReservations::new(),
                None,
            )?
            else {
                continue;
            };
            let mut decisions = BTreeMap::from([
                ("turnFaceUp".to_string(), Value::Bool(true)),
                ("manaPayment".to_string(), mana_payment_decision(&payment)),
            ]);
            if !payment.pool_indices.is_empty() {
                decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
            }
            actions.push(LegalAction {
                id: format!("turnFaceUp:{}", permanent.instance_id),
                kind: ActionKind::ActivateAbility,
                player_id: player.id.clone(),
                label: format!("Turn face up ({mana_cost})"),
                card_instance_id: Some(permanent.instance_id.clone()),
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
        Ok(())
    }

    /// Pays life for mana under a life-for-mana permission.
    pub(super) fn push_life_for_mana_actions(
        &self,
        player: &EnginePlayer,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
        for (permission_index, permission) in
            self.state
                .rule_modifiers
                .iter()
                .enumerate()
                .filter(|(_, modifier)| {
                    value_kind(modifier) == Some("lifeForManaPermission")
                        && modifier["playerId"].as_str() == Some(player.id.as_str())
                        && modifier["expiresAfterTurn"].as_u64()
                            == Some(u64::from(self.state.turn_number))
                })
        {
            let life = integer_value(&permission["life"]).unwrap_or(1).max(1);
            let symbol = permission["symbol"].as_str().unwrap_or("C");
            if player.life >= life {
                actions.push(LegalAction {
                    id: format!(
                        "lifeMana:{}:{permission_index}:{}",
                        player.id,
                        self.state.events.len()
                    ),
                    kind: ActionKind::ActivateAbility,
                    player_id: player.id.clone(),
                    label: format!("Pay {life} life: Add {{{symbol}}}"),
                    card_instance_id: None,
                    payment_sources: Vec::new(),
                    decisions: BTreeMap::from([
                        ("manaAbility".to_string(), Value::Bool(true)),
                        ("lifeForMana".to_string(), Value::Bool(true)),
                        ("lifePaid".to_string(), Value::from(life)),
                        ("manaProduced".to_string(), json!([symbol])),
                    ]),
                    targets: BTreeMap::new(),
                    target_order: Vec::new(),
                    attacker_id: None,
                    blocker_id: None,
                });
            }
        }
        Ok(())
    }
}
