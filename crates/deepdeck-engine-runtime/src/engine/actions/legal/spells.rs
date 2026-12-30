//! Legal spell casts.

use super::super::super::*;

impl GameEngine {
    /// Casts a spell from every zone a casting route admits.
    pub(super) fn push_spell_cast_actions(
        &self,
        session: &mana_discovery_session::ManaDiscoverySession<'_>,
        player_index: usize,
        player: &EnginePlayer,
        active_main: bool,
        card_sources: &[(&CardInstance, &str)],
        was_discarded_this_turn: &dyn Fn(&CardInstance) -> bool,
        has_mayhem: &dyn Fn(&CardInstance) -> bool,
        scope: Option<&str>,
        actions: &mut Vec<LegalAction>,
    ) -> Result<(), EngineError> {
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
                        casting_card.definition = definition.into();
                        (casting_card, *source_zone, Some(face_index), false)
                    })
                    .collect::<Vec<_>>();
                if *source_zone == "hand"
                    && let Some(definition) = fused_split_definition(&card.definition)
                {
                    let mut casting_card = (*card).clone();
                    casting_card.definition = definition.into();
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
            .filter(|(card, _, _, _)| scope.is_none_or(|source| card.instance_id == source))
            .collect::<Vec<_>>();

        for (card, source_zone, split_face_index, fused) in casting_sources
            .iter()
            .filter(|(card, _, _, _)| !is_land(&card.definition))
        {
            let _card_timer =
                super::LegalPriorityCardTimer::start(&card.definition.name, source_zone);
            if !super::legal_priority_phase("legality", || {
                self.spell_cast_legality_allows(&player.id, card, source_zone)
            }) {
                continue;
            }
            // The permission behind this cast, evaluated on the characteristics
            // being cast. An Adventure never uses its own exile permission
            // (CR 716.3d), which admits only the creature.
            let permission = self
                .state
                .permissions
                .iter()
                .find(|permission| {
                    permission["cardInstanceId"].as_str() == Some(card.instance_id.as_str())
                        && !(adventure::casting_as_adventure(card)
                            && value_kind(permission) == Some("adventureCastPermission"))
                        && self.card_permission_in_scope(
                            permission,
                            &player.id,
                            Some(&card.definition),
                        )
                })
                .or_else(|| {
                    self.state.permissions.iter().find(|permission| {
                        self.zone_play_permission_admits(permission, &player.id, card, source_zone)
                    })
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
                    )
                    || self.linked_exile_cast_has_flash(&player.id, card, source_zone));
            let commander_conditional_flash = plotted_permission.is_none()
                && has_keyword(&card.definition, "flashIfTargetsCommander");
            let timing_cost = (plotted_permission.is_none() && !unconditional_instant_timing)
                .then(|| self.printed_self_flash_cost(&player.id, &card.definition, source_zone))
                .flatten();
            // CR 702.190a, 702.48a: a printed alternative cost that lets its
            // spell be cast any time its caster could cast an instant, while
            // the alternative cost's own condition holds.
            let alternative_timing = plotted_permission.is_none()
                && !unconditional_instant_timing
                && self.alternative_cost_grants_instant_timing(&player.id, &card.definition);
            let instant_timing = unconditional_instant_timing
                || commander_conditional_flash
                || alternative_timing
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
            let Some(mut declarations) = super::legal_priority_phase("declarations", || {
                session.declarations_for_card_source(&card.definition, &player.id, Some(card))
            })?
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
                if flashback_taps_creature_for_reduction(&card.definition) {
                    declarations = self.expand_harmonize_declarations(&player.id, declarations);
                }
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
            let routes = super::legal_priority_phase("routes", || {
                self.prepare_casting_routes(
                    card,
                    &player.id,
                    source_zone,
                    declarations,
                    permission,
                    sorcery_timing
                        || unconditional_instant_timing
                        || commander_conditional_flash
                        || alternative_timing
                        || timing_cost.is_some(),
                )
            })?;
            let mut prepared_declarations = Vec::new();
            for route in routes {
                let Some(expanded) = super::legal_priority_phase("splice", || {
                    session.expand_splice_declarations(route.declarations, card, &player.id)
                })?
                else {
                    continue;
                };
                prepared_declarations.extend(
                    expanded.into_iter().map(|declaration| {
                        (declaration, route.permission.clone(), route.is_miracle)
                    }),
                );
            }
            // A cost paid without mana (Force of Will's exiled card) is known
            // at once; the payments of a mana cost have to be searched.
            if action_selection_frame::any_way_proves(self) {
                prepared_declarations.sort_by_key(|(declaration, _, _)| {
                    casting_cost::CastingMode::of(&declaration.decisions).base
                        != casting_cost::CastingBase::Waived
                });
            }
            // A modal spell's declarations (Eldrazi Confluence: 774) mostly
            // differ only in targets. The cost query reads the decisions, the
            // caller's adjustments and this card; the payment query reads its
            // arguments and this unchanged state. Each distinct input is asked
            // once per card.
            let mut cost_memo = BTreeMap::<(String, Vec<String>, i32), Vec<String>>::new();
            let mut payment_memo = BTreeMap::<
                (Vec<String>, CostReservations, usize, String),
                Option<(crate::engine::mana_payment::ManaPayment, Vec<String>)>,
            >::new();
            for (declaration_index, (mut declaration, route_permission, is_miracle)) in
                prepared_declarations.into_iter().enumerate()
            {
                if !action_selection_frame::declaration_open(
                    self,
                    &declaration.decisions,
                    &declaration.targets,
                ) {
                    continue;
                }
                let permission = route_permission.as_ref();
                let unconditional_instant_timing = unconditional_instant_timing || is_miracle;
                if *source_zone == "hand"
                    && (declaration.targets.values().any(|target| {
                        matches!(
                            target,
                            TargetRef::Card { instance_id }
                                if instance_id == &card.instance_id
                        )
                    }) || casting_cost::alternative_exile_ids(&declaration.decisions)
                        .contains(&card.instance_id.as_str()))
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
                // Only the declarations paying that alternative cost have the
                // instant timing it grants.
                if !sorcery_timing
                    && !unconditional_instant_timing
                    && alternative_timing
                    && !commander_conditional_flash
                    && timing_cost.is_none()
                    && !Self::declaration_uses_instant_timing_alternative(&declaration)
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
                if !super::legal_priority_phase("preparePriorityCast", || {
                    self.prepare_priority_cast_declaration(
                        card,
                        source_zone,
                        &mut declaration.decisions,
                    )
                }) {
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
                    if self.announced_cast_prohibited(
                        &player.id,
                        &card.definition,
                        &declaration.decisions,
                    ) {
                        continue;
                    }
                }
                // CR 601.2f: the increase the permission's cast frame adds.
                if let Some(increase) =
                    permission.and_then(|permission| permission["castCostIncrease"].as_str())
                {
                    declaration.decisions.insert(
                        Self::CAST_FRAME_COST_INCREASE.to_string(),
                        Value::String(increase.to_string()),
                    );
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
                    .saturating_add(top_library_life_cost)
                    .saturating_add(casting_permission_modes::static_casting_life_cost(
                        &declaration.decisions,
                    ));
                if !self.can_pay_life_for(&player.id, life_cost, life::LifePaymentUse::CastSpell) {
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
                let cost_key = (
                    serde_json::to_string(&declaration.decisions).unwrap_or_default(),
                    commander_increases.clone(),
                    targeting_reduction,
                );
                let mut mana_costs = match cost_memo.get(&cost_key) {
                    Some(costs) => costs.clone(),
                    None => {
                        let costs = super::legal_priority_phase("castingManaCosts", || {
                            self.checked_casting_mana_costs_with_adjustments(
                                &card.definition,
                                &player.id,
                                &declaration.decisions,
                                Some(card),
                                commander_increases.clone(),
                                targeting_reduction,
                            )
                        })?;
                        cost_memo.insert(cost_key, costs.clone());
                        costs
                    }
                };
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
                if casting_cost::lacks_a_payable_mana_cost(&card.definition, &declaration.decisions)
                {
                    continue;
                }
                mana_costs = mana_spending_policy::restrict_cast_x_payment(
                    &card.definition,
                    &declaration.decisions,
                    mana_costs,
                );
                // Assist pays generic mana of the cost itself, not colored mana
                // the caster may pay with any type.
                let generic_cost = mana_costs
                    .iter()
                    .map(|cost| mana_cost_generic_amount(cost).max(0))
                    .sum::<i32>();
                if spend_mana_as_any_type
                    && !mana_spending_policy::cast_prohibits_mana(&card.definition)
                {
                    mana_costs = mana_costs
                        .iter()
                        .map(|cost| mana_cost_as_generic(cost))
                        .collect();
                }
                // CR 609.4b: a static permission over an exiled card carries
                // the allowance of the casts it admits.
                let static_permission = (permission.is_none() && *source_zone == "exile")
                    .then(|| self.battlefield_casting_permission(&player.id, card, source_zone))
                    .flatten()
                    .map(|(_, modifier)| modifier);
                mana_costs = self.apply_mana_spending_allowances(
                    &player.id,
                    &card.definition,
                    permission.or(static_permission.as_ref()),
                    mana_costs,
                );
                let mut reserved = self.casting_reservations(
                    &card.definition,
                    &player.id,
                    &declaration.decisions,
                    &declaration.targets,
                );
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
                // CR 601.2a: restricted mana reads the zone of the cast and
                // whether the caster owns it.
                let payment_zone = crate::engine::mana_spending_policy::cast_payment_zone(
                    source_zone,
                    self.card_zone_owner_id(&card.instance_id, source_zone)
                        .is_none_or(|owner| owner == player.id),
                );
                let payment_key = (
                    mana_costs.clone(),
                    reserved.clone(),
                    convoke_count,
                    payment_zone.to_string(),
                );
                let paid = match payment_memo.get(&payment_key) {
                    Some(paid) => paid.clone(),
                    None => {
                        let paid = super::legal_priority_phase("payment", || {
                            session.convoke_payment_for_mana_costs(
                                player_index,
                                &mana_costs,
                                &reserved,
                                Some(&card.definition),
                                Some(payment_zone),
                                convoke_count,
                            )
                        })?;
                        payment_memo.insert(payment_key, paid.clone());
                        paid
                    }
                };
                let assisted = if waterbend_amount == 0 {
                    self.assisted_payments(
                        session,
                        &CastManaBill {
                            player_index,
                            card: &card.definition,
                            mana_costs: &mana_costs,
                            reserved: &reserved,
                            payment_zone,
                            convoke_count,
                        },
                        generic_cost.saturating_sub(improvise_count as i32),
                    )?
                } else {
                    Vec::new()
                };
                let pays_alone = paid.is_some();
                if !pays_alone && assisted.is_empty() {
                    continue;
                }
                let (payment, convoke_sources) = paid.unwrap_or_default();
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
                let delve_count =
                    declared_payment_count(&declaration.decisions, DELVE_CARDS).unwrap_or(0);
                let label = if kicked
                    || !offspring_costs.is_empty()
                    || replicate_count > 0
                    || convoke_count > 0
                    || improvise_count > 0
                    || delve_count > 0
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
                    if delve_count > 0 {
                        additional_costs.push(format!("delve {delve_count} card(s)"));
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
                if let Some(layout) = adventure::casting_alternative_spell(card)
                    .or_else(|| adventure::alternative_spell_layout(&card.definition))
                {
                    decisions.insert(
                        layout.cast_decision().to_string(),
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
                let action = LegalAction {
                    id: format!(
                        "cast:{source_zone}:{}:{}:{declaration_index}",
                        card.instance_id,
                        if *fused {
                            "fused".to_string()
                        } else if let Some(layout) = adventure::casting_alternative_spell(card) {
                            layout.action_suffix().to_string()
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
                };
                let assisted = assisted
                    .iter()
                    .map(|plan| self.assisted_cast(&action, &mana_costs, plan))
                    .collect::<Vec<_>>();
                if pays_alone {
                    actions.push(action);
                }
                actions.extend(assisted);
                if action_selection_frame::answered_by(self, actions.last()) {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}
