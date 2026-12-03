//! Legal priority actions.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn try_legal_priority_actions(
        &self,
        player_index: usize,
    ) -> Result<Vec<LegalAction>, EngineError> {
        self.state
            .players
            .get(player_index)
            .ok_or_else(|| EngineError::new("invalid legal-action player index"))?;
        let session = mana_discovery_session::ManaDiscoverySession::new(self);
        let started = Instant::now();
        let player = &self.state.players[player_index];
        let mut actions = Vec::new();
        let mut card_sources = player
            .hand
            .iter()
            .map(|card| (card, "hand"))
            .collect::<Vec<_>>();
        let mut seen_sources = player
            .hand
            .iter()
            .map(|card| card.instance_id.clone())
            .collect::<BTreeSet<_>>();
        let was_discarded_this_turn = |card: &CardInstance| {
            self.state.events.iter().any(|event| {
                event.turn_number == self.state.turn_number
                    && event.kind == "cardDiscarded"
                    && event.player_id.as_deref() == Some(player.id.as_str())
                    && event.card_instance_id.as_deref() == Some(card.instance_id.as_str())
            })
        };
        let has_mayhem = |card: &CardInstance| mayhem_ability(&card.definition).is_some();
        // One enumeration of casting sources (casting_permission_modes.rs):
        // each candidate is admitted by its route, from the zone it is in.
        let permission_named = self
            .state
            .permissions
            .iter()
            .filter_map(|permission| permission["cardInstanceId"].as_str())
            .filter_map(|instance_id| {
                let zone = self.card_outside_battlefield_zone(instance_id)?;
                Some((self.card_outside_battlefield(instance_id)?, zone))
            });
        let candidates = player
            .command_zone
            .iter()
            .map(|card| (card, "commandZone"))
            .chain(player.graveyard.iter().map(|card| (card, "graveyard")))
            .chain(player.exile.iter().map(|card| (card, "exile")))
            .chain(player.library.last().map(|card| (card, "library")))
            .chain(permission_named)
            .collect::<Vec<_>>();
        for (card, zone) in candidates {
            if !seen_sources.contains(&card.instance_id)
                && self.casting_route(player, card, zone, false).is_some()
            {
                seen_sources.insert(card.instance_id.clone());
                card_sources.push((card, zone));
            }
        }
        let active_main = player_index == self.state.active_player
            && matches!(
                self.state.step,
                GameStep::PrecombatMain | GameStep::PostcombatMain
            );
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
                    &BTreeSet::new(),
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
                        land_card.definition = definition;
                        (land_card, *source_zone, Some(face_index))
                    })
                    .collect::<Vec<_>>()
            });
            for (card, source_zone, face_index) in land_sources {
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

        let casting_sources = card_sources
            .iter()
            .flat_map(|(card, source_zone)| {
                let split_faces = split_face_definitions(&card.definition);
                if split_faces.is_empty() {
                    let casting_card = (*card).clone();
                    return vec![(casting_card, *source_zone, None, false)];
                }
                let mut sources = split_faces
                    .into_iter()
                    .enumerate()
                    .map(|(face_index, definition)| {
                        let mut casting_card = (*card).clone();
                        casting_card.definition = definition;
                        (casting_card, *source_zone, Some(face_index), false)
                    })
                    .collect::<Vec<_>>();
                if *source_zone == "hand"
                    && let Some(definition) = fused_split_definition(&card.definition)
                {
                    let mut casting_card = (*card).clone();
                    casting_card.definition = definition;
                    sources.push((casting_card, *source_zone, None, true));
                }
                sources
            })
            // CR 716.3a, 601.3e: an Adventure is admitted on its own characteristics.
            .chain(
                self.adventure_casting_sources(player)
                    .into_iter()
                    .map(|(card, source_zone)| (card, source_zone, None, false)),
            )
            // CR 702.146a, 712.8c: a disturb card on its back face.
            .chain(
                self.disturb_casting_sources(player)
                    .into_iter()
                    .map(|(card, source_zone)| (card, source_zone, None, false)),
            )
            .collect::<Vec<_>>();

        for (card, source_zone, split_face_index, fused) in casting_sources
            .iter()
            .filter(|(card, _, _, _)| !is_land(&card.definition))
        {
            if !self.spell_cast_legality_allows(&player.id, card, source_zone) {
                continue;
            }
            // The permission behind this cast, evaluated on the characteristics
            // being cast. An Adventure never uses its own exile permission
            // (CR 716.3d), which admits only the creature.
            let permission = self.state.permissions.iter().find(|permission| {
                permission["cardInstanceId"].as_str() == Some(card.instance_id.as_str())
                    && !(adventure::casting_as_adventure(card)
                        && value_kind(permission) == Some("adventureCastPermission"))
                    && self.card_permission_in_scope(permission, &player.id, Some(&card.definition))
            });
            let plotted_permission = permission
                .filter(|permission| value_kind(permission) == Some("plottedCardPermission"));
            let foretold_permission = permission
                .filter(|permission| value_kind(permission) == Some("foretoldCardPermission"));
            let miracle_permission =
                permission.filter(|permission| value_kind(permission) == Some("miraclePermission"));
            if plotted_permission
                .or(foretold_permission)
                .is_some_and(|permission| {
                    permission["exiledTurn"]
                        .as_u64()
                        .or_else(|| permission["plottedTurn"].as_u64())
                        .is_some_and(|turn| turn >= u64::from(self.state.turn_number))
                })
            {
                continue;
            }
            let unconditional_instant_timing = plotted_permission.is_none()
                && (is_instant(&card.definition)
                    || has_keyword(&card.definition, "flash")
                    || self.player_casts_with_flash(&player.id)
                    || self.card_casts_with_static_flash(
                        &player.id,
                        &card.definition,
                        source_zone,
                    ));
            let commander_conditional_flash = plotted_permission.is_none()
                && has_keyword(&card.definition, "flashIfTargetsCommander");
            let timing_cost = (plotted_permission.is_none() && !unconditional_instant_timing)
                .then(|| self.printed_self_flash_cost(&player.id, &card.definition, source_zone))
                .flatten();
            let instant_timing = unconditional_instant_timing
                || commander_conditional_flash
                || timing_cost.is_some();
            let sorcery_timing = active_main && self.state.stack.is_empty();
            if !instant_timing && !sorcery_timing && miracle_permission.is_none() {
                continue;
            }
            if (is_instant(&card.definition) || is_sorcery(&card.definition))
                && !self.card_is_executable_spell(&card.definition)
            {
                continue;
            }
            let Some(mut declarations) =
                session.declarations_for_card_source(&card.definition, &player.id, Some(card))?
            else {
                continue;
            };
            if *source_zone == "graveyard"
                && let Some(cost) = self.effective_flashback_cost(card)
            {
                let Some(expanded) = self.declarations_for_keyword_cost(
                    declarations,
                    &cost,
                    &player.id,
                    "flashbackCost",
                ) else {
                    continue;
                };
                declarations = expanded;
            }
            if *source_zone == "graveyard" && escape_ability(&card.definition).is_some() {
                let Some(expanded) =
                    self.expand_escape_declarations(declarations, card, &player.id)
                else {
                    continue;
                };
                declarations = expanded;
            }
            if *source_zone == "graveyard" && graveyard_discard_cast_ability(&card.definition) {
                let discard_candidates = player
                    .hand
                    .iter()
                    .filter(|candidate| {
                        keyword_programs::graveyard_discard_candidate(
                            &card.definition,
                            &candidate.definition,
                        )
                    })
                    .map(|candidate| candidate.instance_id.clone())
                    .collect::<Vec<_>>();
                declarations = declarations
                    .into_iter()
                    .flat_map(|declaration| {
                        discard_candidates.iter().map(move |instance_id| {
                            let mut expanded = declaration.clone();
                            expanded.decisions.insert(
                                "graveyardCastDiscard".to_string(),
                                Value::String(instance_id.clone()),
                            );
                            expanded
                        })
                    })
                    .take(MAX_DECLARATION_OPTIONS)
                    .collect();
                keyword_programs::mark_graveyard_discard_cast_exile(
                    &card.definition,
                    &mut declarations,
                );
                if declarations.is_empty() {
                    continue;
                }
            }
            let routes = self.prepare_casting_routes(
                card,
                &player.id,
                source_zone,
                declarations,
                permission,
                sorcery_timing
                    || unconditional_instant_timing
                    || commander_conditional_flash
                    || timing_cost.is_some(),
            )?;
            let mut prepared_declarations = Vec::new();
            for route in routes {
                let Some(expanded) =
                    session.expand_splice_declarations(route.declarations, card, &player.id)?
                else {
                    continue;
                };
                prepared_declarations.extend(
                    expanded.into_iter().map(|declaration| {
                        (declaration, route.permission.clone(), route.is_miracle)
                    }),
                );
            }
            for (declaration_index, (mut declaration, route_permission, is_miracle)) in
                prepared_declarations.into_iter().enumerate()
            {
                let permission = route_permission.as_ref();
                let unconditional_instant_timing = unconditional_instant_timing || is_miracle;
                if *source_zone == "hand"
                    && (declaration.targets.values().any(|target| {
                        matches!(
                            target,
                            TargetRef::Card { instance_id }
                                if instance_id == &card.instance_id
                        )
                    }) || declaration
                        .decisions
                        .get("alternativeExileCard")
                        .and_then(Value::as_str)
                        == Some(card.instance_id.as_str()))
                {
                    continue;
                }
                if !sorcery_timing
                    && !unconditional_instant_timing
                    && commander_conditional_flash
                    && !declaration.targets.values().any(|target| {
                        let TargetRef::Permanent { instance_id } = target else {
                            return false;
                        };
                        self.permanent_position(instance_id).is_some_and(
                            |(player_index, card_index)| {
                                is_commander_definition(
                                    &self.state.players[player_index].battlefield[card_index]
                                        .definition,
                                )
                            },
                        )
                    })
                {
                    continue;
                }
                if !sorcery_timing
                    && !unconditional_instant_timing
                    && let Some(cost) = &timing_cost
                {
                    declaration.decisions.insert(
                        static_player_permissions::FLASH_TIMING_MANA_COST.to_string(),
                        Value::String(cost.clone()),
                    );
                }
                declaration.decisions.insert(
                    "castSourceZone".to_string(),
                    Value::String((*source_zone).to_string()),
                );
                if *source_zone == "graveyard" && has_mayhem(card) && was_discarded_this_turn(card)
                {
                    declaration
                        .decisions
                        .insert("useMayhem".to_string(), Value::Bool(true));
                } else if *source_zone == "graveyard"
                    && let Some(cost) = self.effective_flashback_cost(card)
                {
                    declaration
                        .decisions
                        .insert("useFlashback".to_string(), Value::Bool(true));
                    declaration
                        .decisions
                        .insert("effectiveFlashbackCost".to_string(), cost);
                    declaration
                        .decisions
                        .insert("exileOnLeaveStack".to_string(), Value::Bool(true));
                }
                if !self.prepare_priority_cast_declaration(
                    card,
                    source_zone,
                    &mut declaration.decisions,
                ) {
                    continue;
                }
                if *source_zone == "graveyard"
                    && let Some(source_id) = self.arcade_gannon_source_for_card(&player.id, card)
                {
                    declaration
                        .decisions
                        .insert("arcadeGannonSource".to_string(), Value::String(source_id));
                }
                if plotted_permission.is_some() {
                    declaration
                        .decisions
                        .insert("withoutPayingManaCost".to_string(), Value::Bool(true));
                    declaration
                        .decisions
                        .insert("castPlottedCard".to_string(), Value::Bool(true));
                }
                if let Some(permission) = foretold_permission {
                    declaration
                        .decisions
                        .insert("useForetell".to_string(), Value::Bool(true));
                    declaration.decisions.insert(
                        "foretellManaCost".to_string(),
                        permission["foretellManaCost"].clone(),
                    );
                    declaration
                        .decisions
                        .insert("castForetoldCard".to_string(), Value::Bool(true));
                }
                if permission.is_some_and(|permission| {
                    permission["normalCostsApply"].as_bool() == Some(false)
                }) {
                    declaration
                        .decisions
                        .insert("withoutPayingManaCost".to_string(), Value::Bool(true));
                    declaration
                        .decisions
                        .insert("xValue".to_string(), Value::from(0));
                }
                if let Some(permission) = permission
                    && value_kind(permission) == Some("maralenPermission")
                    && let Some(source_id) = permission["sourceCardInstanceId"].as_str()
                {
                    declaration.decisions.insert(
                        "maralenPermissionSource".to_string(),
                        Value::String(source_id.to_string()),
                    );
                }
                let dragon_smile_zero = *source_zone == "exile"
                    && self.state.players[self.state.active_player].id == player.id
                    && self.player_has_battlefield_static_modifier(
                        &player.id,
                        "dragonSmileZeroFromExile",
                    )
                    && !self.state.events.iter().any(|event| {
                        event.turn_number == self.state.turn_number
                            && event.kind == "dragonSmileZeroCast"
                            && event.player_id.as_deref() == Some(player.id.as_str())
                    });
                if dragon_smile_zero {
                    declaration
                        .decisions
                        .insert("withoutPayingManaCost".to_string(), Value::Bool(true));
                    declaration
                        .decisions
                        .insert("xValue".to_string(), Value::from(0));
                    declaration
                        .decisions
                        .insert("dragonSmileZeroCost".to_string(), Value::Bool(true));
                }
                let spend_mana_as_any_type = permission.is_some_and(|permission| {
                    permission["spendManaAsAnyType"].as_bool() == Some(true)
                });
                let top_library_window = (*source_zone == "library")
                    .then(|| self.top_library_casting_window(&player.id))
                    .flatten();
                let top_library_cast = top_library_window.is_some();
                let top_library_life_cost = top_library_window
                    .map(|window| {
                        casting_permission_modes::casting_permission_life_cost(
                            window,
                            &card.definition,
                        )
                    })
                    .unwrap_or(0);
                let life_cost = self
                    .casting_additional_life_cost(
                        &card.definition,
                        &player.id,
                        &declaration.decisions,
                    )
                    .saturating_add(
                        permission
                            .map(|permission| {
                                casting_permission_modes::casting_permission_life_cost(
                                    permission,
                                    &card.definition,
                                )
                            })
                            .unwrap_or(0),
                    )
                    .saturating_add(top_library_life_cost);
                if player.life < life_cost {
                    continue;
                }
                let own_targeting_reduction = self.own_targeting_casting_cost_reduction(
                    &card.definition,
                    &player.id,
                    &declaration.targets,
                );
                let aura_targeting_reduction =
                    type_line_contains(&card.definition.type_line, "Aura")
                        .then(|| {
                            self.targeting_cost_reduction(
                                &player.id,
                                "reduceAuraTargetingCasting",
                                &declaration.targets,
                                None,
                            )
                        })
                        .unwrap_or(0);
                let (static_targeting_reduction, static_targeting_increases) = self
                    .spell_targeting_cost_adjustment(
                        &player.id,
                        &card.definition,
                        &declaration.targets,
                    );
                let targeting_reduction = own_targeting_reduction
                    .saturating_add(aura_targeting_reduction)
                    .saturating_add(static_targeting_reduction)
                    .max(0);
                let commander_tax = if *source_zone == "commandZone" {
                    self.state
                        .commanders
                        .iter()
                        .find(|commander| commander.card_instance_id == card.instance_id)
                        .map(|commander| commander.casts_from_command_zone.saturating_mul(2))
                        .unwrap_or(0)
                } else {
                    0
                };
                let mut commander_increases = (commander_tax > 0)
                    .then(|| format!("{{{commander_tax}}}"))
                    .into_iter()
                    .collect::<Vec<_>>();
                commander_increases.extend(static_targeting_increases);
                commander_increases.extend(casting_cost::own_target_count_increases(
                    &card.definition,
                    &declaration.targets,
                ));
                let mut mana_costs = self.checked_casting_mana_costs_with_adjustments(
                    &card.definition,
                    &player.id,
                    &declaration.decisions,
                    Some(card),
                    commander_increases.clone(),
                    targeting_reduction,
                )?;
                if top_library_cast {
                    declaration
                        .decisions
                        .insert("withoutPayingManaCost".to_string(), Value::Bool(true));
                    declaration.decisions.insert(
                        "topLibraryLifeCost".to_string(),
                        Value::from(top_library_life_cost),
                    );
                    mana_costs = self.checked_casting_mana_costs_for_base_components(
                        &card.definition,
                        &player.id,
                        &declaration.decisions,
                        Some(card),
                        Vec::new(),
                        commander_increases.clone(),
                        targeting_reduction,
                    )?;
                }
                if permission
                    .is_some_and(|permission| value_kind(permission) == Some("hamaPermission"))
                {
                    declaration.decisions.insert(
                        "hamaWaterbendAmount".to_string(),
                        Value::from(mana_value(&card.definition)),
                    );
                    declaration
                        .decisions
                        .insert("withoutPayingManaCost".to_string(), Value::Bool(true));
                    mana_costs = self.checked_casting_mana_costs_for_base_components(
                        &card.definition,
                        &player.id,
                        &declaration.decisions,
                        Some(card),
                        Vec::new(),
                        commander_increases.clone(),
                        targeting_reduction,
                    )?;
                }
                if let Some(alternative_cost) = permission
                    .filter(|permission| value_kind(permission) != Some("miraclePermission"))
                    .and_then(|permission| permission["alternativeManaCost"].as_str())
                {
                    declaration.decisions.insert(
                        "alternativeManaCost".to_string(),
                        Value::String(alternative_cost.to_string()),
                    );
                    mana_costs = self.checked_casting_mana_costs_for_base_components(
                        &card.definition,
                        &player.id,
                        &declaration.decisions,
                        Some(card),
                        vec![alternative_cost.to_string()],
                        commander_increases.clone(),
                        targeting_reduction,
                    )?;
                }
                let conditional_alternative_cost =
                    card.definition.printed_rules().iter().find_map(|rule| {
                        let alternative = &rule["conditionalAlternativeCost"];
                        (value_kind(rule) == Some("rulesMarker")
                            && alternative["manaCost"].is_string()
                            && alternative["opponentCastColor"].is_string())
                        .then_some(alternative)
                    });
                if let Some(alternative) = conditional_alternative_cost
                    && casting_cost::CastingMode::of(&declaration.decisions).uses_ordinary_base()
                    && alternative["opponentCastColor"]
                        .as_str()
                        .and_then(color_name_to_symbol)
                        .is_some_and(|required_symbol| {
                            self.state.events.iter().any(|event| {
                                event.turn_number == self.state.turn_number
                                    && event.kind == "spellCast"
                                    && event.player_id.as_deref() != Some(player.id.as_str())
                                    && event.detail["manaCost"].as_str().is_some_and(|cost| {
                                        parse_mana_symbols(cost)
                                            .iter()
                                            .any(|symbol| symbol == required_symbol)
                                    })
                            })
                        })
                    && let Some(alternative_mana_cost) = alternative["manaCost"].as_str()
                {
                    declaration.decisions.insert(
                        "alternativeManaCost".to_string(),
                        Value::String(alternative_mana_cost.to_string()),
                    );
                    mana_costs = self.checked_casting_mana_costs_for_base_components(
                        &card.definition,
                        &player.id,
                        &declaration.decisions,
                        Some(card),
                        vec![alternative_mana_cost.to_string()],
                        commander_increases,
                        targeting_reduction,
                    )?;
                }
                if spend_mana_as_any_type {
                    mana_costs = mana_costs
                        .iter()
                        .map(|cost| mana_cost_as_generic(cost))
                        .collect();
                }
                let mut reserved = Self::casting_reserved_permanents(&declaration.decisions);
                let splice_cost_permanents = declaration
                    .decisions
                    .get("splicedCards")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .filter_map(|instance_id| {
                        declaration
                            .targets
                            .get(&format!("spliceCost:{instance_id}"))
                    })
                    .filter_map(|target| match target {
                        TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                if splice_cost_permanents.iter().collect::<BTreeSet<_>>().len()
                    != splice_cost_permanents.len()
                {
                    continue;
                }
                reserved.extend(splice_cost_permanents);
                let waterbend_amount = self
                    .casting_waterbend_amount(&card.definition, &declaration.decisions)
                    .max(0) as usize;
                let waterbend_sources = player
                    .battlefield
                    .iter()
                    .filter(|permanent| {
                        !permanent.tapped
                            && !reserved.contains(&permanent.instance_id)
                            && (has_card_type(&permanent.definition, "Artifact")
                                || has_card_type(&permanent.definition, "Creature"))
                    })
                    .take(waterbend_amount)
                    .map(|permanent| permanent.instance_id.clone())
                    .collect::<Vec<_>>();
                reserved.extend(waterbend_sources.iter().cloned());
                let remaining_waterbend = waterbend_amount.saturating_sub(waterbend_sources.len());
                if remaining_waterbend > 0 {
                    mana_costs.push(format!("{{{remaining_waterbend}}}"));
                }
                let improvise_count = declaration
                    .decisions
                    .get("improviseCount")
                    .and_then(Value::as_u64)
                    .and_then(|count| usize::try_from(count).ok())
                    .unwrap_or(0);
                let Some((mana_costs, improvise_sources)) = session
                    .improvise_reduction_for_mana_costs(
                        player_index,
                        &mana_costs,
                        &reserved,
                        Some(&card.definition),
                        improvise_count,
                    )?
                else {
                    continue;
                };
                reserved.extend(improvise_sources.iter().cloned());
                let convoke_count = declaration
                    .decisions
                    .get("convokeCount")
                    .and_then(Value::as_u64)
                    .and_then(|count| usize::try_from(count).ok())
                    .unwrap_or(0);
                let Some((payment, convoke_sources)) = session.convoke_payment_for_mana_costs(
                    player_index,
                    &mana_costs,
                    &reserved,
                    Some(&card.definition),
                    Some(source_zone),
                    convoke_count,
                )?
                else {
                    continue;
                };
                let selected_modes = declaration
                    .decisions
                    .values()
                    .filter_map(Value::as_array)
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>();
                let kicked = declaration
                    .decisions
                    .get("kicked")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                    || declaration.decisions.iter().any(|(id, value)| {
                        id.starts_with("kickerPaid:") && value.as_bool() == Some(true)
                    });
                let kicker_costs_paid = card
                    .definition
                    .printed_rules()
                    .iter()
                    .filter(|rule| {
                        value_kind(rule) == Some("keywordAbility")
                            && kicker_ability_supported(&rule["ability"])
                    })
                    .flat_map(|rule| kicker_costs(&rule["ability"]))
                    .filter(|cost| {
                        if card
                            .definition
                            .printed_rules()
                            .iter()
                            .any(|rule| rule["ability"]["costs"].is_array())
                        {
                            kicker_cost_decision_id(cost).is_some_and(|decision_id| {
                                declaration
                                    .decisions
                                    .get(&decision_id)
                                    .and_then(Value::as_bool)
                                    == Some(true)
                            })
                        } else {
                            kicked
                        }
                    })
                    .filter_map(|cost| cost["manaCost"].as_str())
                    .collect::<Vec<_>>();
                let offspring_costs = card
                    .definition
                    .printed_rules()
                    .iter()
                    .enumerate()
                    .filter(|(rule_index, rule)| {
                        value_kind(rule) == Some("keywordAbility")
                            && offspring_ability_supported(&rule["ability"])
                            && declaration
                                .decisions
                                .get(&offspring_decision_id(*rule_index))
                                .and_then(Value::as_bool)
                                .unwrap_or(false)
                    })
                    .filter_map(|(_, rule)| rule["ability"]["cost"]["manaCost"].as_str())
                    .collect::<Vec<_>>();
                let replicate_count = declaration
                    .decisions
                    .iter()
                    .filter(|(decision_id, _)| decision_id.starts_with("replicateCount:"))
                    .filter_map(|(_, count)| count.as_u64())
                    .sum::<u64>();
                let label = if kicked
                    || !offspring_costs.is_empty()
                    || replicate_count > 0
                    || convoke_count > 0
                    || improvise_count > 0
                {
                    let mut additional_costs = Vec::new();
                    if kicked {
                        additional_costs.push(format!("kicker {}", kicker_costs_paid.join(" + ")));
                    }
                    additional_costs.extend(
                        offspring_costs
                            .iter()
                            .map(|cost| format!("offspring {cost}")),
                    );
                    if replicate_count > 0 {
                        additional_costs.push(format!("replicate {replicate_count} time(s)"));
                    }
                    if convoke_count > 0 {
                        additional_costs.push(format!("convoke {convoke_count} creature(s)"));
                    }
                    if improvise_count > 0 {
                        additional_costs.push(format!("improvise {improvise_count} artifact(s)"));
                    }
                    format!(
                        "Cast {} with {} from {source_zone}",
                        card.definition.name,
                        additional_costs.join(" and ")
                    )
                } else if selected_modes.is_empty() {
                    if commander_tax > 0 {
                        format!(
                            "Cast {} from {source_zone} (commander tax {{{commander_tax}}})",
                            card.definition.name
                        )
                    } else {
                        format!("Cast {} from {source_zone}", card.definition.name)
                    }
                } else {
                    format!(
                        "Cast {}: {}",
                        card.definition.name,
                        selected_modes.join(", ")
                    )
                };
                let label = declaration
                    .decisions
                    .get("xValue")
                    .and_then(Value::as_i64)
                    .map_or(label.clone(), |x_value| format!("{label} (X = {x_value})"));
                let label = self
                    .casting_cost_choice_detail(
                        &card.definition,
                        &declaration.decisions,
                        &mana_costs,
                    )
                    .map_or(label.clone(), |detail| format!("{label} — {detail}"));
                let mut decisions = declaration.decisions;
                decisions.insert(
                    "castSourceZone".to_string(),
                    Value::String((*source_zone).to_string()),
                );
                if let Some(face_index) = split_face_index {
                    decisions.insert("splitFaceIndex".to_string(), Value::from(*face_index));
                }
                if *fused {
                    decisions.insert("fused".to_string(), Value::Bool(true));
                }
                if adventure::has_adventure(&card.definition)
                    || adventure::casting_as_adventure(card)
                {
                    decisions.insert(
                        adventure::CAST_AS_ADVENTURE.to_string(),
                        Value::Bool(adventure::casting_as_adventure(card)),
                    );
                }
                decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
                if !convoke_sources.is_empty() {
                    decisions.insert("convokeSources".to_string(), json!(convoke_sources));
                }
                if !improvise_sources.is_empty() {
                    decisions.insert("improviseSources".to_string(), json!(improvise_sources));
                }
                if !payment.pool_indices.is_empty() {
                    decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                }
                if life_cost > 0 {
                    decisions.insert("castingLifePayment".to_string(), Value::from(life_cost));
                }
                if spend_mana_as_any_type {
                    decisions.insert("spendManaAsAnyType".to_string(), Value::Bool(true));
                }
                if let Some(permission) = permission {
                    Self::carry_permission_graveyard_exile(permission, &mut decisions);
                    decisions.insert(
                        "exileOnLeaveStack".to_string(),
                        Value::Bool(permission["exileOnLeaveStack"].as_bool().unwrap_or(false)),
                    );
                    if value_kind(permission) == Some("preparedSpellPermission")
                        && let Some(source_id) = permission["sourceCardInstanceId"].as_str()
                    {
                        decisions.insert(
                            "preparedSourceInstanceId".to_string(),
                            Value::String(source_id.to_string()),
                        );
                    }
                }
                let mut payment_sources = payment
                    .activations
                    .iter()
                    .map(|activation| activation.source_id.clone())
                    .collect::<Vec<_>>();
                payment_sources.extend(waterbend_sources);
                payment_sources.extend(improvise_sources);
                payment_sources.extend(convoke_sources);
                actions.push(LegalAction {
                    id: format!(
                        "cast:{source_zone}:{}:{}:{declaration_index}",
                        card.instance_id,
                        if *fused {
                            "fused".to_string()
                        } else if adventure::casting_as_adventure(card) {
                            "adventure".to_string()
                        } else {
                            split_face_index.unwrap_or(0).to_string()
                        },
                    ),
                    kind: ActionKind::CastSpell,
                    player_id: player.id.clone(),
                    label,
                    card_instance_id: Some(card.instance_id.clone()),
                    payment_sources,
                    decisions,
                    targets: declaration.targets,
                    target_order: declaration.target_order,
                    attacker_id: None,
                    blocker_id: None,
                });
            }
        }
        if !self.spell_casting_prohibited(&player.id) {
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
                    let reserved = Self::casting_reserved_permanents(&decisions);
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
                        decisions
                            .insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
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
                        &BTreeSet::new(),
                        Some(&face_down_definition),
                    )?
                    else {
                        continue;
                    };
                    decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
                    if !payment.pool_indices.is_empty() {
                        decisions
                            .insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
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
            for card in &player.hand {
                let Some(blitz_cost) = blitz_cost(&card.definition) else {
                    continue;
                };
                if !(active_main && self.state.stack.is_empty()) {
                    continue;
                }
                let Some(declarations) = session.declarations_for_card_source(
                    &card.definition,
                    &player.id,
                    Some(card),
                )?
                else {
                    continue;
                };
                for (declaration_index, declaration) in declarations.into_iter().enumerate() {
                    let life_cost = self.casting_additional_life_cost(
                        &card.definition,
                        &player.id,
                        &declaration.decisions,
                    );
                    if player.life < life_cost {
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
                    let reserved = Self::casting_reserved_permanents(&decisions);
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
                        decisions
                            .insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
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
            for card in &player.hand {
                let Some(dash_cost) = dash_cost(&card.definition) else {
                    continue;
                };
                if !(active_main && self.state.stack.is_empty()) {
                    continue;
                }
                let Some(declarations) = session.declarations_for_card_source(
                    &card.definition,
                    &player.id,
                    Some(card),
                )?
                else {
                    continue;
                };
                for (declaration_index, declaration) in declarations.into_iter().enumerate() {
                    let life_cost = self.casting_additional_life_cost(
                        &card.definition,
                        &player.id,
                        &declaration.decisions,
                    );
                    if player.life < life_cost {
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
                    let reserved = Self::casting_reserved_permanents(&decisions);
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
                        decisions
                            .insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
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
                let Some(declarations) = session.declarations_for_card_source(
                    &card.definition,
                    &player.id,
                    Some(card),
                )?
                else {
                    continue;
                };
                for (declaration_index, declaration) in declarations.into_iter().enumerate() {
                    let life_cost = self.casting_additional_life_cost(
                        &card.definition,
                        &player.id,
                        &declaration.decisions,
                    );
                    if player.life < life_cost {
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
                    let reserved = Self::casting_reserved_permanents(&decisions);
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
                        decisions
                            .insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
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
        }
        for card in &player.hand {
            if self.player_activations_prohibited(&player.id) {
                continue;
            }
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
                        &BTreeSet::new(),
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
                        decisions
                            .insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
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
                    &BTreeSet::new(),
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
                        &BTreeSet::new(),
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
                        decisions
                            .insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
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
            for (rule_index, rule) in card.definition.printed_rules().iter().enumerate() {
                if value_kind(rule) != Some("keywordAbility")
                    || !cycling_ability_supported(&rule["ability"])
                {
                    continue;
                }
                let mana_cost = rule["ability"]["cost"]["manaCost"]
                    .as_str()
                    .expect("supported cycling has a mana cost");
                let Some(payment) = session.payment_for_mana_costs(
                    player_index,
                    &self.cycling_activation_mana_costs(&player.id, card, mana_cost),
                    &BTreeSet::new(),
                    None,
                )?
                else {
                    continue;
                };
                let mut decisions = BTreeMap::new();
                decisions.insert("cycling".to_string(), Value::Bool(true));
                decisions.insert(
                    "abilityRuleIndex".to_string(),
                    Value::from(rule_index as u64),
                );
                decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
                if !payment.pool_indices.is_empty() {
                    decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                }
                actions.push(LegalAction {
                    id: format!("cycle:{}:{rule_index}", card.instance_id),
                    kind: ActionKind::ActivateAbility,
                    player_id: player.id.clone(),
                    label: format!("Cycle {} ({mana_cost})", card.definition.name),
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
            for (rule_index, rule) in card.definition.printed_rules().iter().enumerate() {
                if value_kind(rule) != Some("keywordAbility") {
                    continue;
                }
                let cycling_kind =
                    if paid_hand_keyword_supported(&rule["ability"], "basicLandcycling") {
                        "basicLandcycling"
                    } else if typecycling_ability_supported(&rule["ability"]) {
                        "typecycling"
                    } else {
                        continue;
                    };
                let mana_cost = rule["ability"]["cost"]["manaCost"]
                    .as_str()
                    .expect("supported typed cycling has a mana cost");
                let Some(payment) = session.payment_for_mana_costs(
                    player_index,
                    &self.cycling_activation_mana_costs(&player.id, card, mana_cost),
                    &BTreeSet::new(),
                    None,
                )?
                else {
                    continue;
                };
                let mut decisions = BTreeMap::from([
                    (cycling_kind.to_string(), Value::Bool(true)),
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
                    id: format!("{cycling_kind}:{}:{rule_index}", card.instance_id),
                    kind: ActionKind::ActivateAbility,
                    player_id: player.id.clone(),
                    label: format!("Cycle {} by type ({mana_cost})", card.definition.name),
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
        for (zone_name, cards) in [("hand", &player.hand), ("graveyard", &player.graveyard)] {
            if self.player_activations_prohibited(&player.id) {
                continue;
            }
            for card in cards {
                for (rule_index, rule) in card.definition.printed_rules().iter().enumerate() {
                    let is_mana_ability = mana_rule_supported(rule);
                    if !(activated_rule_supported(rule) || is_mana_ability)
                        || !activated_rule_usable_from_zone(rule, zone_name)
                        || self.activation_limit_reached(card, rule, rule_index)
                        || rule.get("activationCondition").is_some_and(|condition| {
                            !self.condition_value_with_source(
                                condition,
                                &player.id,
                                &BTreeMap::new(),
                                Some(card),
                            )
                        })
                    {
                        continue;
                    }
                    if is_mana_ability
                        && rule["effects"]
                            .as_array()
                            .is_none_or(|effects| effects.len() != 1)
                    {
                        return Err(EngineError::new(
                            "unsupported checked mana discovery: state=mana.discovery.off-battlefield-followup off-battlefield executor requires one direct production instruction",
                        ));
                    }
                    let Some(declarations) = session.declarations_for_activated_rule(
                        rule,
                        &player.id,
                        &card.instance_id,
                    )?
                    else {
                        continue;
                    };
                    let mut mana_costs = rule["costs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|cost| value_kind(cost) == Some("payMana"))
                        .filter_map(|cost| cost["manaCost"].as_str().map(ToOwned::to_owned))
                        .collect::<Vec<_>>();
                    mana_costs.extend(self.additional_activation_mana_costs(
                        card,
                        &player.id,
                        is_mana_ability,
                    ));
                    let Some(life_cost) = self.activated_life_cost_total(rule, &player.id, card)
                    else {
                        continue;
                    };
                    if !self.player_can_pay_life_cost(&player.id, life_cost) {
                        continue;
                    }
                    let mana_outputs = if is_mana_ability {
                        session
                            .mana_choices_for_permanent(card, None, true, true)?
                            .into_iter()
                            .filter(|choice| choice.native_rule_index() == Some(rule_index))
                            .map(|choice| (Some(choice.symbols), choice.spend_restriction))
                            .collect::<Vec<_>>()
                    } else {
                        vec![(None, None)]
                    };
                    if mana_outputs.is_empty() {
                        continue;
                    }
                    for (declaration_index, declaration) in declarations.into_iter().enumerate() {
                        if !self.activated_nonmana_costs_are_payable(
                            rule,
                            &player.id,
                            &card.instance_id,
                            &declaration.targets,
                        ) {
                            continue;
                        }
                        let x_value = declaration.decisions.get("xValue").and_then(Value::as_i64);
                        let Some(mut payable_mana_costs) = mana_costs
                            .iter()
                            .map(|mana_cost| mana::bind_mana_cost_x(mana_cost, x_value))
                            .collect::<Option<Vec<_>>>()
                        else {
                            continue;
                        };
                        if let Some(reduction) = rule
                            .get("manaCostReduction")
                            .and_then(|expression| self.numeric_expression(expression, &player.id))
                            .filter(|reduction| *reduction > 0)
                            && let Some(first_cost) = payable_mana_costs.first_mut()
                        {
                            *first_cost = reduce_generic_mana_cost(first_cost, reduction);
                        }
                        if !is_mana_ability {
                            self.adjust_activation_mana_costs(
                                &mut payable_mana_costs,
                                &casting_cost::ActivationCostSubject {
                                    activator: &player.id,
                                    source: card,
                                    on_battlefield: false,
                                    class: casting_cost::activation_rule_class(rule, false),
                                    targets: &declaration.targets,
                                },
                            );
                        }
                        let excluded_sources = Self::activated_cost_target_ids(rule)
                            .iter()
                            .filter_map(|id| declaration.targets.get(id))
                            .filter_map(|object| match object {
                                TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                                _ => None,
                            })
                            .collect::<BTreeSet<_>>();
                        for (mana_output_index, (mana_symbols, spend_restriction)) in
                            mana_outputs.iter().enumerate()
                        {
                            let Some(payment) = session.payment_for_activation_mana_costs(
                                player_index,
                                &payable_mana_costs,
                                &excluded_sources,
                                &card.definition,
                            )?
                            else {
                                continue;
                            };
                            let mut decisions = declaration.decisions.clone();
                            decisions
                                .insert("activatedLifePayment".to_string(), Value::from(life_cost));
                            decisions
                                .insert("offBattlefieldActivation".to_string(), Value::Bool(true));
                            decisions.insert(
                                "activationSourceZone".to_string(),
                                Value::String(zone_name.to_string()),
                            );
                            decisions.insert(
                                "abilityRuleIndex".to_string(),
                                Value::from(rule_index as u64),
                            );
                            decisions
                                .insert("manaPayment".to_string(), mana_payment_decision(&payment));
                            if !payment.pool_indices.is_empty() {
                                decisions.insert(
                                    "manaPoolPayment".to_string(),
                                    json!(payment.pool_indices),
                                );
                            }
                            if let Some(mana_symbols) = mana_symbols {
                                decisions.insert(
                                    "offBattlefieldManaProduced".to_string(),
                                    json!(mana_symbols),
                                );
                            }
                            if let Some(spend_restriction) = spend_restriction {
                                decisions.insert(
                                    "offBattlefieldManaSpendRestriction".to_string(),
                                    spend_restriction.clone(),
                                );
                            }
                            actions.push(LegalAction {
                                id: format!(
                                    "activate:{zone_name}:{}:{rule_index}:{declaration_index}:{mana_output_index}",
                                    card.instance_id
                                ),
                                kind: ActionKind::ActivateAbility,
                                player_id: player.id.clone(),
                                label: format!(
                                    "Activate {} from {zone_name}",
                                    card.definition.name
                                ),
                                card_instance_id: Some(card.instance_id.clone()),
                                payment_sources: payment
                                    .activations
                                    .iter()
                                    .map(|activation| activation.source_id.clone())
                                    .collect(),
                                decisions,
                                targets: declaration.targets.clone(),
                                target_order: declaration.target_order.clone(),
                                attacker_id: None,
                                blocker_id: None,
                            });
                        }
                    }
                }
            }
        }
        if active_main && self.state.stack.is_empty() {
            for permanent in &player.battlefield {
                if self.player_activations_prohibited(&player.id)
                    || self.activation_prohibited(permanent, false)
                {
                    continue;
                }
                for (rule_index, rule) in self.effective_rules(permanent).printed() {
                    if value_kind(rule) != Some("keywordAbility")
                        || !equip_ability_supported(&rule["ability"])
                    {
                        continue;
                    }
                    let ability = &rule["ability"];
                    let equip_targets = player
                        .battlefield
                        .iter()
                        .filter(|candidate| self.permanent_is_creature(candidate))
                        .filter(|candidate| {
                            self.permanent_is_legal_target_for_source(
                                candidate,
                                &player.id,
                                &permanent.definition,
                            ) && !self.static_targeting_prohibited(
                                candidate,
                                &player.id,
                                &permanent.definition,
                                false,
                            )
                        })
                        .filter(|candidate| {
                            ability.get("where").is_none_or(|filter| {
                                self.permanent_state_matches(candidate, filter)
                            })
                        })
                        .map(|candidate| candidate.instance_id.clone())
                        .collect::<Vec<_>>();
                    let cost = &ability["costs"][0];
                    for target_id in &equip_targets {
                        let sacrifice_options = if value_kind(cost) == Some("sacrificePermanent") {
                            player
                                .battlefield
                                .iter()
                                .filter(|candidate| candidate.instance_id != *target_id)
                                .filter(|candidate| {
                                    self.permanent_state_matches(candidate, &cost["where"])
                                })
                                .map(|candidate| Some(candidate.instance_id.clone()))
                                .collect::<Vec<_>>()
                        } else {
                            vec![None]
                        };
                        let base_mana_costs = cost["manaCost"]
                            .as_str()
                            .map(|mana_cost| {
                                let targets = BTreeMap::from([(
                                    "equipTarget".to_string(),
                                    TargetRef::Permanent {
                                        instance_id: target_id.clone(),
                                    },
                                )]);
                                let reduction = self.targeting_cost_reduction(
                                    &player.id,
                                    "reduceEquipmentTargetingActivation",
                                    &targets,
                                    Some("equip"),
                                );
                                let counter_reduction = ability
                                    .get("targetCounterCostReduction")
                                    .and_then(|reduction| {
                                        let counter = reduction["counter"].as_str()?;
                                        let amount = integer_value(&reduction["amountPerCounter"])?;
                                        let (target_player, target_card) =
                                            self.permanent_position(target_id)?;
                                        Some(
                                            self.state.players[target_player].battlefield
                                                [target_card]
                                                .counters
                                                .get(counter)
                                                .copied()
                                                .unwrap_or(0)
                                                .saturating_mul(amount),
                                        )
                                    })
                                    .unwrap_or(0);
                                let mut costs = vec![reduce_generic_mana_cost(
                                    mana_cost,
                                    reduction.saturating_add(counter_reduction),
                                )];
                                self.adjust_activation_mana_costs(
                                    &mut costs,
                                    &casting_cost::ActivationCostSubject {
                                        activator: &player.id,
                                        source: permanent,
                                        on_battlefield: true,
                                        class: Some("equip"),
                                        targets: &targets,
                                    },
                                );
                                costs
                            })
                            .unwrap_or_default();
                        let cost_options = sacrifice_options
                            .into_iter()
                            .map(|sacrifice_id| (sacrifice_id, base_mana_costs.clone()))
                            .collect::<Vec<_>>();
                        for (sacrifice_id, mana_costs) in cost_options {
                            let excluded = sacrifice_id.iter().cloned().collect::<BTreeSet<_>>();
                            let Some(payment) = session.payment_for_mana_costs(
                                player_index,
                                &mana_costs,
                                &excluded,
                                None,
                            )?
                            else {
                                continue;
                            };
                            let mut decisions = BTreeMap::from([
                                ("equip".to_string(), Value::Bool(true)),
                                (
                                    "abilityRuleIndex".to_string(),
                                    Value::from(rule_index as u64),
                                ),
                                ("manaPayment".to_string(), mana_payment_decision(&payment)),
                            ]);
                            if !payment.pool_indices.is_empty() {
                                decisions.insert(
                                    "manaPoolPayment".to_string(),
                                    json!(payment.pool_indices),
                                );
                            }
                            if let Some(sacrifice_id) = sacrifice_id {
                                decisions.insert(
                                    "equipSacrifice".to_string(),
                                    Value::String(sacrifice_id),
                                );
                            }
                            // The legal action commits a target designation before
                            // any payment. Equip's public stack producer preserves
                            // these decisions; resolution must never mint identity.
                            self.capture_target_incarnation(
                                &mut decisions,
                                "equipTarget",
                                &TargetRef::Permanent {
                                    instance_id: target_id.clone(),
                                },
                            )?;
                            actions.push(LegalAction {
                                id: format!(
                                    "equip:{}:{rule_index}:{target_id}",
                                    permanent.instance_id,
                                ),
                                kind: ActionKind::ActivateAbility,
                                player_id: player.id.clone(),
                                label: format!(
                                    "Equip {} to {}",
                                    permanent.definition.name,
                                    self.card_name_for_instance(target_id),
                                ),
                                card_instance_id: Some(permanent.instance_id.clone()),
                                payment_sources: payment
                                    .activations
                                    .iter()
                                    .map(|activation| activation.source_id.clone())
                                    .collect(),
                                decisions,
                                targets: BTreeMap::from([(
                                    "equipTarget".to_string(),
                                    TargetRef::Permanent {
                                        instance_id: target_id.clone(),
                                    },
                                )]),
                                target_order: vec!["equipTarget".to_string()],
                                attacker_id: None,
                                blocker_id: None,
                            });
                        }
                    }
                }
            }
        }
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
                        &BTreeSet::new(),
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
        for (aura, modifier) in self
            .battlefield_static_modifiers()
            .into_iter()
            .filter(|(_, modifier)| value_kind(modifier) == Some("grantSplinterTwinAbility"))
        {
            let Some(creature_id) = aura.attached_to.as_deref() else {
                continue;
            };
            let Some((creature_player, creature_index)) = self.permanent_position(creature_id)
            else {
                continue;
            };
            let creature = &self.state.players[creature_player].battlefield[creature_index];
            if creature.controller != player.id
                || creature.tapped
                || creature.summoning_sick
                || !self.permanent_is_creature(creature)
            {
                continue;
            }
            let _ = modifier;
            actions.push(LegalAction {
                id: format!("splinterTwin:{creature_id}"),
                kind: ActionKind::ActivateAbility,
                player_id: player.id.clone(),
                label: format!("Create a token copy of {}", creature.definition.name),
                card_instance_id: Some(creature_id.to_string()),
                payment_sources: Vec::new(),
                decisions: BTreeMap::from([("splinterTwin".to_string(), Value::Bool(true))]),
                targets: BTreeMap::new(),
                target_order: Vec::new(),
                attacker_id: None,
                blocker_id: None,
            });
        }
        for (equipment, _) in self
            .battlefield_static_modifiers()
            .into_iter()
            .filter(|(_, modifier)| value_kind(modifier) == Some("grantDragonThroneAbility"))
        {
            let Some(creature_id) = equipment.attached_to.as_deref() else {
                continue;
            };
            let Some((creature_player, creature_index)) = self.permanent_position(creature_id)
            else {
                continue;
            };
            let creature = &self.state.players[creature_player].battlefield[creature_index];
            if creature.controller != player.id
                || creature.tapped
                || creature.summoning_sick
                || !self.permanent_is_creature(creature)
            {
                continue;
            }
            let excluded = BTreeSet::from([creature_id.to_string()]);
            let Some(payment) = session.payment_for_mana_costs(
                player_index,
                &["{2}".to_string()],
                &excluded,
                None,
            )?
            else {
                continue;
            };
            let mut decisions = BTreeMap::from([
                ("dragonThroneAbility".to_string(), Value::Bool(true)),
                (
                    "dragonThroneEquipment".to_string(),
                    Value::String(equipment.instance_id.clone()),
                ),
                ("manaPayment".to_string(), mana_payment_decision(&payment)),
            ]);
            if !payment.pool_indices.is_empty() {
                decisions.insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
            }
            actions.push(LegalAction {
                id: format!("dragonThrone:{creature_id}"),
                kind: ActionKind::ActivateAbility,
                player_id: player.id.clone(),
                label: format!("Activate Dragon Throne with {}", creature.definition.name),
                card_instance_id: Some(creature_id.to_string()),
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
        for permanent in player.battlefield.iter().filter(|permanent| {
            permanent.flags.get("faceDown") == Some(&true)
                && permanent
                    .printed_definition
                    .as_ref()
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
            let mana_cost = morph_ability(printed)
                .and_then(|ability| ability["cost"]["manaCost"].as_str())
                .unwrap_or(&printed.mana_cost)
                .to_string();
            let Some(payment) = session.payment_for_mana_costs(
                player_index,
                std::slice::from_ref(&mana_cost),
                &BTreeSet::new(),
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
        actions.extend(session.mana_activation_actions(player_index)?);
        let activatable_permanents = self
            .state
            .players
            .iter()
            .flat_map(|candidate_player| candidate_player.battlefield.iter())
            .filter(|permanent| !permanent.flags.get("phasedOut").copied().unwrap_or(false))
            .filter(|permanent| {
                permanent.controller == player.id
                    || self.effective_rules(permanent).iter().any(|rule| {
                        value_kind(rule) == Some("activatedAbility")
                            && rule["anyPlayerMayActivate"].as_bool() == Some(true)
                    })
            })
            .cloned()
            .collect::<Vec<_>>();
        for permanent in &activatable_permanents {
            if self.player_activations_prohibited(&player.id) {
                continue;
            }
            if self.activation_prohibited(permanent, false) {
                continue;
            }
            let printed_rule_count = permanent.definition.printed_rules().len();
            // Printed indices address the printed layer; granted abilities
            // follow it in grant order (see `granted_activated_abilities`).
            let ability_rules = self
                .effective_rules(permanent)
                .printed()
                .map(|(index, rule)| (index, rule.clone(), false))
                .chain(
                    self.granted_activated_abilities(permanent)
                        .into_iter()
                        .enumerate()
                        .map(|(index, rule)| (printed_rule_count + index, rule, true)),
                )
                .collect::<Vec<_>>();
            for (rule_index, rule, granted) in ability_rules {
                if !activated_rule_supported(&rule)
                    || !activated_rule_usable_from_zone(&rule, "battlefield")
                    || !self.rule_active_for_source(permanent, &rule)
                    || self.activation_limit_reached(permanent, &rule, rule_index)
                    || self.ability_class_activation_prohibited(&rule)
                    || rule.get("activationCondition").is_some_and(|condition| {
                        value_kind(condition) != Some("targetsShareCreatureType")
                            && !self.condition_value_with_source(
                                condition,
                                &player.id,
                                &BTreeMap::new(),
                                Some(permanent),
                            )
                    })
                {
                    continue;
                }
                let Some(mut declarations) = session.declarations_for_activated_rule(
                    &rule,
                    &player.id,
                    &permanent.instance_id,
                )?
                else {
                    continue;
                };
                if let Some(cost) =
                    rule["costs"].as_array().into_iter().flatten().find(|cost| {
                        value_kind(cost) == Some("removeCountersFromControlledPermanents")
                    })
                {
                    let required = integer_value(&cost["count"])
                        .and_then(|count| usize::try_from(count).ok())
                        .unwrap_or(0);
                    // One unit per removable counter: holder, kind, ordinal.
                    let only_source = value_kind(&cost["permanent"]) == Some("self");
                    let mut counter_units = Vec::new();
                    for candidate in player.battlefield.iter().filter(|candidate| {
                        candidate.controller == player.id
                            && if only_source {
                                candidate.instance_id == permanent.instance_id
                            } else {
                                self.permanent_matches_effective_filter(candidate, &cost["where"])
                            }
                    }) {
                        for (kind, available) in &candidate.counters {
                            if cost["counter"]
                                .as_str()
                                .is_some_and(|counter| counter != kind)
                            {
                                continue;
                            }
                            for ordinal in 0..*available {
                                counter_units.push(format!(
                                    "{}\u{1f}{kind}\u{1f}{ordinal}",
                                    candidate.instance_id
                                ));
                            }
                        }
                    }
                    // Units of one holder and kind are interchangeable: keep
                    // each distinct distribution once.
                    let mut distributions = BTreeSet::new();
                    for selection in Self::resolution_selections(
                        &counter_units,
                        required,
                        MAX_DECLARATION_OPTIONS,
                    ) {
                        let mut counts = BTreeMap::<(String, String), i32>::new();
                        for unit in selection {
                            let mut parts = unit.split('\u{1f}');
                            let instance_id = parts.next().unwrap_or_default().to_string();
                            let kind = parts.next().unwrap_or_default().to_string();
                            *counts.entry((instance_id, kind)).or_default() += 1;
                        }
                        distributions.insert(counts);
                    }
                    declarations = declarations
                        .into_iter()
                        .flat_map(|declaration| {
                            distributions.iter().map(move |counts| {
                                let mut expanded = declaration.clone();
                                expanded.decisions.insert(
                                    "activatedCounterRemoval".to_string(),
                                    Value::Array(
                                        counts
                                            .iter()
                                            .map(|((card_instance_id, counter), count)| {
                                                json!({
                                                    "cardInstanceId": card_instance_id,
                                                    "count": count,
                                                    "counter": counter,
                                                })
                                            })
                                            .collect(),
                                    ),
                                );
                                expanded
                            })
                        })
                        .take(MAX_DECLARATION_OPTIONS)
                        .collect();
                    if declarations.is_empty() {
                        continue;
                    }
                }
                if rule["costs"].as_array().into_iter().flatten().any(|cost| {
                    value_kind(cost) == Some("payLoyalty")
                        && value_kind(&cost["amount"]) == Some("negate")
                        && value_kind(&cost["amount"]["operand"]) == Some("decisionResult")
                        && cost["amount"]["operand"]["decisionId"].as_str() == Some("xValue")
                }) {
                    let maximum = permanent
                        .counters
                        .get("loyalty")
                        .copied()
                        .unwrap_or(0)
                        .max(0);
                    declarations = declarations
                        .into_iter()
                        .flat_map(|declaration| {
                            (0..=maximum).map(move |x_value| {
                                let mut expanded = declaration.clone();
                                expanded
                                    .decisions
                                    .insert("xValue".to_string(), Value::from(x_value));
                                expanded
                            })
                        })
                        .take(MAX_DECLARATION_OPTIONS)
                        .collect();
                }
                if let Some(minimum) = rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|cost| value_kind(cost) == Some("exileHistoricManaValue"))
                    .and_then(|cost| integer_value(&cost["minimum"]))
                {
                    let historic_ids = player
                        .graveyard
                        .iter()
                        .filter(|card| {
                            matches_card_filter(&card.definition, &json!({ "kind": "historic" }))
                        })
                        .map(|card| card.instance_id.clone())
                        .collect::<Vec<_>>();
                    let mut selections = Vec::new();
                    for count in 1..=historic_ids.len() {
                        for selection in Self::resolution_selections(&historic_ids, count, 4096) {
                            let total = selection
                                .iter()
                                .filter_map(|instance_id| {
                                    player
                                        .graveyard
                                        .iter()
                                        .find(|card| card.instance_id == *instance_id)
                                })
                                .map(|card| mana_value(&card.definition))
                                .sum::<i32>();
                            if total >= minimum {
                                selections.push(selection);
                                if selections.len() >= MAX_DECLARATION_OPTIONS {
                                    break;
                                }
                            }
                        }
                        if selections.len() >= MAX_DECLARATION_OPTIONS {
                            break;
                        }
                    }
                    declarations = declarations
                        .into_iter()
                        .flat_map(|declaration| {
                            selections.iter().map(move |selection| {
                                let mut expanded = declaration.clone();
                                expanded.decisions.insert(
                                    "historicExileCost".to_string(),
                                    Value::Array(
                                        selection.iter().cloned().map(Value::String).collect(),
                                    ),
                                );
                                expanded
                            })
                        })
                        .collect();
                    if declarations.is_empty() {
                        continue;
                    }
                }
                if let Some(cost) = rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|cost| value_kind(cost) == Some("exileTopMatchingGraveyardCard"))
                    && !player
                        .graveyard
                        .iter()
                        .rev()
                        .any(|card| matches_card_filter(&card.definition, &cost["where"]))
                {
                    continue;
                }
                let has_tap_cost = rule["costs"].as_array().into_iter().flatten().any(|cost| {
                    value_kind(cost) == Some("tap")
                        && matches!(value_kind(&cost["object"]), Some("self" | "abilitySource"))
                });
                if has_tap_cost && self.permanent_cannot_pay_tap_symbol(permanent) {
                    continue;
                }
                let life_cost = rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|cost| value_kind(cost) == Some("payLife"))
                    .filter_map(|cost| {
                        self.numeric_expression_with_source(
                            &cost["amount"],
                            &player.id,
                            Some(permanent),
                        )
                    })
                    .sum::<i32>();
                if player.life < life_cost {
                    continue;
                }
                let loyalty_change = rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|cost| value_kind(cost) == Some("payLoyalty"))
                    .filter_map(|cost| integer_value(&cost["amount"]))
                    .sum::<i32>();
                if loyalty_change < 0
                    && permanent.counters.get("loyalty").copied().unwrap_or(0) < -loyalty_change
                {
                    continue;
                }
                let can_remove_counters = rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|cost| value_kind(cost) == Some("removeCounters"))
                    .all(|cost| Self::remove_counter_cost_has_option(permanent, cost));
                if !can_remove_counters {
                    continue;
                }
                for (declaration_index, declaration) in declarations.into_iter().enumerate() {
                    if !self.activated_nonmana_costs_are_payable(
                        &rule,
                        &player.id,
                        &permanent.instance_id,
                        &declaration.targets,
                    ) {
                        continue;
                    }
                    let loyalty_change = rule["costs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|cost| value_kind(cost) == Some("payLoyalty"))
                        .filter_map(|cost| {
                            integer_value(&cost["amount"]).or_else(|| {
                                (value_kind(&cost["amount"]) == Some("negate"))
                                    .then(|| {
                                        let operand = &cost["amount"]["operand"];
                                        (value_kind(operand) == Some("decisionResult"))
                                            .then(|| {
                                                operand["decisionId"]
                                                    .as_str()
                                                    .and_then(|id| declaration.decisions.get(id))
                                                    .and_then(Value::as_i64)
                                                    .and_then(|value| i32::try_from(value).ok())
                                                    .map(|value| -value)
                                            })
                                            .flatten()
                                    })
                                    .flatten()
                            })
                        })
                        .sum::<i32>();
                    if loyalty_change < 0
                        && permanent.counters.get("loyalty").copied().unwrap_or(0) < -loyalty_change
                    {
                        continue;
                    }
                    let selected_remove_counter_costs_are_payable = rule["costs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|cost| value_kind(cost) == Some("removeCounters"))
                        .all(|cost| {
                            Self::remove_counter_cost_is_payable(
                                permanent,
                                cost,
                                &declaration.decisions,
                            )
                        });
                    if !selected_remove_counter_costs_are_payable {
                        continue;
                    }
                    let selected_tap_costs_are_payable = rule["costs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|cost| {
                            value_kind(cost) == Some("tap")
                                && value_kind(&cost["object"]) == Some("chosenTarget")
                        })
                        .all(|cost| {
                            cost["object"]["id"]
                                .as_str()
                                .and_then(|target_id| declaration.targets.get(target_id))
                                .and_then(|target| match target {
                                    TargetRef::Permanent { instance_id } => {
                                        self.permanent_position(instance_id)
                                    }
                                    _ => None,
                                })
                                .is_some_and(|(target_player, target_index)| {
                                    let candidate = &self.state.players[target_player].battlefield
                                        [target_index];
                                    candidate.controller == player.id && !candidate.tapped
                                })
                        });
                    if !selected_tap_costs_are_payable {
                        continue;
                    }
                    if rule.get("activationCondition").is_some_and(|condition| {
                        !self.condition_value_with_source(
                            condition,
                            &player.id,
                            &declaration.decisions,
                            Some(permanent),
                        )
                    }) {
                        continue;
                    }
                    let mut mana_costs = rule["costs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|cost| value_kind(cost) == Some("payMana"))
                        .filter_map(|cost| {
                            let x_value = declaration
                                .decisions
                                .get("xValue")
                                .and_then(Value::as_i64)
                                .unwrap_or(0)
                                .max(0);
                            cost["manaCost"].as_str().map(|mana_cost| {
                                mana_cost.replace("{X}", &format!("{{{x_value}}}"))
                            })
                        })
                        .collect::<Vec<_>>();
                    mana_costs.extend(
                        self.additional_activation_mana_costs(permanent, &player.id, false),
                    );
                    if let Some(reduction) = rule
                        .get("manaCostReduction")
                        .and_then(|expression| self.numeric_expression(expression, &player.id))
                        .filter(|reduction| *reduction > 0)
                        && let Some(first_cost) = mana_costs.first_mut()
                    {
                        *first_cost = reduce_generic_mana_cost(first_cost, reduction);
                    }
                    for modifier in rule["activationCostModifiers"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|modifier| {
                            modifier.get("condition").is_none_or(|condition| {
                                self.condition_value_with_source(
                                    condition,
                                    &player.id,
                                    &declaration.decisions,
                                    Some(permanent),
                                )
                            }) && modifier.get("targetCondition").is_none_or(|condition| {
                                let Some(decision_id) = condition["decisionId"].as_str() else {
                                    return false;
                                };
                                declaration.targets.iter().any(|(target_id, target)| {
                                    (target_id == decision_id
                                        || target_id.starts_with(&format!("{decision_id}:")))
                                        && match target {
                                            TargetRef::Permanent { instance_id } => self
                                                .permanent_position(instance_id)
                                                .is_some_and(|(player_index, card_index)| {
                                                    self.permanent_matches_effective_filter(
                                                        &self.state.players[player_index]
                                                            .battlefield[card_index],
                                                        &condition["where"],
                                                    )
                                                }),
                                            TargetRef::Card { instance_id } => self
                                                .card_outside_battlefield(instance_id)
                                                .is_some_and(|card| {
                                                    matches_card_filter(
                                                        &card.definition,
                                                        &condition["where"],
                                                    )
                                                }),
                                            TargetRef::Player { .. }
                                            | TargetRef::StackObject { .. } => false,
                                        }
                                })
                            })
                        })
                    {
                        let Some(first_cost) = mana_costs.first_mut() else {
                            continue;
                        };
                        if value_kind(&modifier["amount"]) == Some("manaCostOf") {
                            *first_cost = reduce_mana_cost_by_mana_cost(
                                first_cost,
                                &permanent.definition.mana_cost,
                            );
                        } else if let Some(reduction) =
                            self.numeric_expression(&modifier["amount"], &player.id)
                        {
                            *first_cost = reduce_generic_mana_cost(first_cost, reduction);
                        }
                    }
                    let activation_reduction = self.activation_class_modifier_amount(
                        "reduceActivationCost",
                        permanent,
                        &rule,
                    );
                    if activation_reduction > 0
                        && let Some(first_cost) = mana_costs.first_mut()
                    {
                        *first_cost = reduce_generic_mana_cost(first_cost, activation_reduction);
                    }
                    self.adjust_activation_mana_costs(
                        &mut mana_costs,
                        &casting_cost::ActivationCostSubject {
                            activator: &player.id,
                            source: permanent,
                            on_battlefield: true,
                            class: casting_cost::activation_rule_class(&rule, loyalty_change != 0),
                            targets: &declaration.targets,
                        },
                    );
                    if loyalty_change != 0 && has_card_type(&permanent.definition, "Planeswalker") {
                        let loyalty_tax = self
                            .battlefield_static_modifiers()
                            .iter()
                            .filter(|(source, modifier)| {
                                source.controller != player.id
                                    && value_kind(modifier)
                                        == Some("increaseOpponentPlaneswalkerLoyaltyActivationCost")
                            })
                            .filter_map(|(_, modifier)| integer_value(&modifier["amount"]))
                            .sum::<i32>();
                        if loyalty_tax > 0 {
                            mana_costs.push(format!("{{{loyalty_tax}}}"));
                        }
                    }
                    if type_line_contains(&permanent.definition.type_line, "Equipment") {
                        let reduction = self.targeting_cost_reduction(
                            &player.id,
                            "reduceEquipmentTargetingActivation",
                            &declaration.targets,
                            Some("activated"),
                        );
                        if reduction > 0
                            && let Some(first_cost) = mana_costs.first_mut()
                        {
                            *first_cost = reduce_generic_mana_cost(first_cost, reduction);
                        }
                    }
                    let waterbend_amount = rule["costs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|cost| value_kind(cost) == Some("payWaterbend"))
                        .filter_map(|cost| {
                            integer_value(&cost["amount"]).or_else(|| {
                                (value_kind(&cost["amount"]) == Some("decisionResult"))
                                    .then(|| {
                                        declaration
                                            .decisions
                                            .get("xValue")
                                            .and_then(Value::as_i64)
                                            .and_then(|value| i32::try_from(value).ok())
                                    })
                                    .flatten()
                            })
                        })
                        .sum::<i32>()
                        .max(0) as usize;
                    let sacrifice_target_ids = Self::activated_cost_target_ids(&rule);
                    let mut excluded_sources = sacrifice_target_ids
                        .iter()
                        .filter_map(|target_id| declaration.targets.get(target_id))
                        .filter_map(|target| match target {
                            TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                            _ => None,
                        })
                        .collect::<BTreeSet<_>>();
                    if has_tap_cost {
                        excluded_sources.insert(permanent.instance_id.clone());
                    }
                    let waterbend_sources = player
                        .battlefield
                        .iter()
                        .filter(|candidate| {
                            candidate.controller == player.id
                                && !candidate.tapped
                                && !excluded_sources.contains(&candidate.instance_id)
                                && (has_card_type(&candidate.definition, "Artifact")
                                    || self.permanent_is_creature(candidate))
                        })
                        .take(waterbend_amount)
                        .map(|candidate| candidate.instance_id.clone())
                        .collect::<Vec<_>>();
                    excluded_sources.extend(waterbend_sources.iter().cloned());
                    let mut payable_mana_costs = mana_costs.clone();
                    let remaining_waterbend =
                        waterbend_amount.saturating_sub(waterbend_sources.len());
                    if remaining_waterbend > 0 {
                        payable_mana_costs.push(format!("{{{remaining_waterbend}}}"));
                    }
                    if self.activation_mana_can_be_spent_as_any_color(&player.id, permanent) {
                        payable_mana_costs = payable_mana_costs
                            .iter()
                            .map(|cost| mana_cost_as_generic(cost))
                            .collect();
                    }
                    let Some(payment) = session.payment_for_activation_mana_costs(
                        player_index,
                        &payable_mana_costs,
                        &excluded_sources,
                        &permanent.definition,
                    )?
                    else {
                        continue;
                    };
                    let mut decisions = declaration.decisions;
                    decisions.insert(
                        "abilityRuleIndex".to_string(),
                        Value::from(rule_index as u64),
                    );
                    if granted {
                        decisions.insert("grantedAbilityRule".to_string(), rule.clone());
                    }
                    decisions.insert("manaPayment".to_string(), mana_payment_decision(&payment));
                    if !payment.pool_indices.is_empty() {
                        decisions
                            .insert("manaPoolPayment".to_string(), json!(payment.pool_indices));
                    }
                    decisions.insert("tapSource".to_string(), Value::Bool(has_tap_cost));
                    decisions.insert("activatedLifePayment".to_string(), Value::from(life_cost));
                    decisions.insert("loyaltyChange".to_string(), Value::from(loyalty_change));
                    let label = if payable_mana_costs.is_empty() && waterbend_sources.is_empty() {
                        format!("Activate {}", permanent.definition.name)
                    } else {
                        format!(
                            "Activate {} ({})",
                            permanent.definition.name,
                            if waterbend_amount > 0 {
                                format!("waterbend {waterbend_amount}")
                            } else {
                                payable_mana_costs.join(" + ")
                            }
                        )
                    };
                    let mut payment_sources = waterbend_sources;
                    payment_sources.extend(
                        payment
                            .activations
                            .iter()
                            .map(|activation| activation.source_id.clone()),
                    );
                    actions.push(LegalAction {
                        id: format!(
                            "activate:{}:{rule_index}:{declaration_index}",
                            permanent.instance_id
                        ),
                        kind: ActionKind::ActivateAbility,
                        player_id: player.id.clone(),
                        label,
                        card_instance_id: Some(permanent.instance_id.clone()),
                        payment_sources,
                        decisions,
                        targets: declaration.targets,
                        target_order: declaration.target_order,
                        attacker_id: None,
                        blocker_id: None,
                    });
                }
            }
        }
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
        actions.push(LegalAction {
            id: format!("pass:{}:{}", player.id, self.state.events.len()),
            kind: ActionKind::PassPriority,
            player_id: player.id.clone(),
            label: "Pass priority".to_string(),
            card_instance_id: None,
            payment_sources: Vec::new(),
            decisions: BTreeMap::new(),
            targets: BTreeMap::new(),
            target_order: Vec::new(),
            attacker_id: None,
            blocker_id: None,
        });
        if self.state.stack.iter().any(|object| {
            stack_object_is_spell(object)
                && (has_keyword(&object.card.definition, "splitSecond")
                    || self
                        .battlefield_static_modifiers()
                        .iter()
                        .any(|(source, modifier)| {
                            value_kind(modifier) == Some("grantKeywordToSpells")
                                && modifier["keyword"].as_str() == Some("splitSecond")
                                && self.event_player_reference_matches(
                                    &modifier["player"],
                                    source,
                                    &object.controller,
                                )
                                && Self::static_card_filter_matches(
                                    source,
                                    &object.card.definition,
                                    &modifier["where"],
                                )
                        }))
        }) {
            actions.retain(|action| {
                action.kind == ActionKind::PassPriority
                    || (action.kind == ActionKind::ActivateAbility
                        && action.decisions.get("manaAbility") == Some(&Value::Bool(true)))
            });
        }
        // CR 702.26b: phasing keeps the object in its battlefield vector, but
        // it cannot be an action source. Cover all specialized generators too
        // (equip, mana, room, morph, etc.), not only ordinary activated rules.
        let phased_out_sources = self
            .state
            .players
            .iter()
            .flat_map(|candidate| candidate.battlefield.iter())
            .filter(|card| card.flags.get("phasedOut").copied().unwrap_or(false))
            .map(|card| card.instance_id.as_str())
            .collect::<BTreeSet<_>>();
        actions.retain(|action| {
            action
                .card_instance_id
                .as_deref()
                .is_none_or(|source| !phased_out_sources.contains(source))
        });
        let elapsed = started.elapsed();
        if elapsed >= Duration::from_millis(500) {
            eprintln!(
                "[engine-slow] legal-priority elapsedMs={} turn={} step={:?} player={} hand={} battlefield={} stack={} options={}",
                elapsed.as_millis(),
                self.state.turn_number,
                self.state.step,
                player.id,
                player.hand.len(),
                player.battlefield.len(),
                self.state.stack.len(),
                actions.len(),
            );
        }
        Ok(actions)
    }
}
