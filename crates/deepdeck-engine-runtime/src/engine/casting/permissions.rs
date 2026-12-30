//! Casting permissions and prohibitions, static flash and cost reductions.

use super::super::*;

/// An instant or sorcery with the supertype legendary: a player casts it
/// only while controlling a legendary creature or planeswalker (CR 205.4e).
/// Only the types of the face being cast count, never its subtypes.
fn is_legendary_instant_or_sorcery(type_line: &str) -> bool {
    let types = type_line
        .split(" // ")
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .take_while(|word| !matches!(*word, "—" | "-"))
        .collect::<Vec<_>>();
    types.contains(&"Legendary") && (types.contains(&"Instant") || types.contains(&"Sorcery"))
}

impl GameEngine {
    pub(in crate::engine) fn battlefield_casting_permission(
        &self,
        player_id: &str,
        card: &CardInstance,
        source_zone: &str,
    ) -> Option<(CardInstance, Value)> {
        self.battlefield_casting_permission_for_base_cost(player_id, card, source_zone, false)
    }

    fn battlefield_casting_permission_for_base_cost(
        &self,
        player_id: &str,
        card: &CardInstance,
        source_zone: &str,
        require_without_mana_cost: bool,
    ) -> Option<(CardInstance, Value)> {
        self.battlefield_static_modifiers()
            .into_iter()
            .find(|(source, modifier)| {
                self.static_casting_permission_applies(
                    source,
                    modifier,
                    player_id,
                    card,
                    source_zone,
                    require_without_mana_cost,
                )
            })
            .or_else(|| {
                if require_without_mana_cost {
                    return None;
                }
                let modifier = self.state.rule_modifiers.iter().find(|modifier| {
                    value_kind(modifier) == Some("temporaryCastingPermission")
                        && modifier["playerId"].as_str() == Some(player_id)
                        && modifier["sourceZone"].as_str() == Some(source_zone)
                        && modifier["expiresAfterTurn"].as_u64()
                            == Some(u64::from(self.state.turn_number))
                        && matches_card_filter(&card.definition, &modifier["where"])
                })?;
                let source_id = modifier["sourceCardInstanceId"].as_str()?;
                let (player_index, card_index) = self.permanent_position(source_id)?;
                Some((
                    self.state.players[player_index].battlefield[card_index].clone(),
                    modifier.clone(),
                ))
            })
            .or_else(|| {
                if source_zone != "graveyard"
                    || self.state.players[self.state.active_player].id != player_id
                    || !is_permanent(&card.definition)
                    || is_land(&card.definition)
                {
                    return None;
                }
                let source = self
                    .battlefield_static_modifiers()
                    .into_iter()
                    .find(|(source, modifier)| {
                        source.controller == player_id
                            && value_kind(modifier) == Some("eccStaticAbility")
                            && modifier["ability"].as_str() == Some("muldrothaGraveyardPermission")
                    })?
                    .0;
                let permanent_type = [
                    "Artifact",
                    "Creature",
                    "Enchantment",
                    "Planeswalker",
                    "Battle",
                ]
                .into_iter()
                .filter(|card_type| has_card_type(&card.definition, card_type))
                .find(|card_type| {
                    !self.state.events.iter().any(|event| {
                        event.turn_number == self.state.turn_number
                            && event.kind == "spellCast"
                            && event.player_id.as_deref() == Some(player_id)
                            && event.detail["decisions"]["muldrothaPermanentType"].as_str()
                                == Some(*card_type)
                    })
                })?;
                Some((
                    source,
                    json!({
                        "kind": "eccMuldrothaPermission",
                        "permanentType": permanent_type,
                    }),
                ))
            })
    }

    pub(in crate::engine) fn minimum_casting_mana(
        &self,
        player_id: &str,
        card: &CardDefinition,
    ) -> i32 {
        self.shared_battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("minimumCastingMana")
                    && (!modifier["whileSourceUntapped"].as_bool().unwrap_or(false)
                        || !source.tapped)
                    && match value_kind(&modifier["players"]) {
                        Some("eachPlayer") => true,
                        Some("opponentsOf") => source.controller != player_id,
                        Some("controllerOf") => source.controller == player_id,
                        _ => false,
                    }
                    && (modifier["where"].is_null()
                        || matches_card_filter(card, &modifier["where"]))
            })
            .filter_map(|(_, modifier)| integer_value(&modifier["amount"]))
            .max()
            .unwrap_or(0)
            .max(0)
    }

    pub(in crate::engine) fn targeting_cost_reduction(
        &self,
        player_id: &str,
        modifier_kind: &str,
        targets: &BTreeMap<String, TargetRef>,
        ability_kind: Option<&str>,
    ) -> i32 {
        self.shared_battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                source.controller == player_id && value_kind(modifier) == Some(modifier_kind)
            })
            .filter(|(_, modifier)| {
                modifier
                    .get("abilityKind")
                    .is_none_or(|required| required.as_str() == ability_kind)
            })
            .filter(|(source, modifier)| {
                targets.values().any(|target| {
                    let TargetRef::Permanent { instance_id } = target else {
                        return false;
                    };
                    self.permanent_position(instance_id).is_some_and(
                        |(target_player, target_index)| {
                            Self::static_selector_matches(
                                source,
                                &modifier["object"],
                                &self.state.players[target_player].battlefield[target_index],
                            )
                        },
                    )
                })
            })
            .filter_map(|(_, modifier)| integer_value(&modifier["amount"]))
            .sum::<i32>()
            .max(0)
    }

    pub(in crate::engine) fn own_targeting_casting_cost_reduction(
        &self,
        card: &CardDefinition,
        controller_id: &str,
        targets: &BTreeMap<String, TargetRef>,
    ) -> i32 {
        card.printed_rules()
            .iter()
            .filter(|rule| casting_static_rule_supported(rule))
            .flat_map(|rule| rule["modifiers"].as_array().into_iter().flatten())
            .filter(|modifier| {
                value_kind(modifier) == Some("reduceOwnGenericCastingCost")
                    && casting_cost::own_reduction_reads_targets(modifier)
            })
            .filter(|modifier| self.own_reduction_target_matches(modifier, controller_id, targets))
            .filter_map(|modifier| self.numeric_expression(&modifier["amount"], controller_id))
            .sum::<i32>()
            .max(0)
    }

    pub(in crate::engine) fn temporary_controlled_spells_cant_be_countered(
        &self,
        player_id: &str,
    ) -> bool {
        self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("temporaryCantBeCountered")
                && modifier["playerId"].as_str() == Some(player_id)
                && modifier["expiresAfterTurn"]
                    .as_u64()
                    .is_none_or(|turn| turn >= u64::from(self.state.turn_number))
        })
    }

    /// Whether a `hexproof from` the player has covers spells and abilities
    /// from `source` (CR 702.11d): a resolved player keyword grant
    /// (`you gain hexproof from blue until end of turn`) whose duration has
    /// not ended, or a live-rule `temporaryHexproofFrom` that includes the
    /// player. Hexproof only stops opponents: the caller checks the
    /// targeting player. A player has no colors of its own.
    pub(in crate::engine) fn temporary_hexproof_from_card_for_player(
        &self,
        player_id: &str,
        source: &CardDefinition,
    ) -> bool {
        self.player_has_granted_hexproof_from(player_id, source)
            || self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("temporaryHexproofFrom")
                    && modifier["includePlayer"].as_bool() == Some(true)
                    && modifier["playerId"].as_str() == Some(player_id)
                    && modifier["expiresAfterTurn"]
                        .as_u64()
                        .is_none_or(|turn| turn >= u64::from(self.state.turn_number))
                    && card_matches_any_protection_quality(
                        source,
                        ProtectionSourceDomain::Unspecified,
                        &modifier["from"],
                        BTreeSet::<String>::new,
                    )
            })
    }

    /// Whether a `hexproof from` the permanent has covers spells and
    /// abilities from `source` (CR 702.11d): printed or resolved onto its
    /// rules (`keyword_programs::printed_hexproof_from`), granted by a static
    /// ability (`granted_keyword_abilities`), or a live-rule
    /// `temporaryHexproofFrom` naming it. The caller checks the targeting
    /// player.
    pub(in crate::engine) fn temporary_hexproof_from_card_for_permanent(
        &self,
        permanent: &CardInstance,
        source: &CardDefinition,
    ) -> bool {
        let protected_colors = || card_color_symbols(&permanent.definition);
        keyword_programs::printed_hexproof_from(permanent, source)
            || self
                .granted_keyword_abilities(permanent)
                .iter()
                .any(|ability| {
                    keyword_programs::hexproof_from_supported(ability)
                        && card_matches_any_protection_quality(
                            source,
                            ProtectionSourceDomain::Unspecified,
                            &ability["from"],
                            protected_colors,
                        )
                })
            || self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("temporaryHexproofFrom")
                    && modifier["permanentIds"].as_array().is_some_and(|ids| {
                        ids.iter()
                            .any(|id| id.as_str() == Some(permanent.instance_id.as_str()))
                    })
                    && modifier["expiresAfterTurn"]
                        .as_u64()
                        .is_none_or(|turn| turn >= u64::from(self.state.turn_number))
                    && card_matches_any_protection_quality(
                        source,
                        ProtectionSourceDomain::Unspecified,
                        &modifier["from"],
                        protected_colors,
                    )
            })
    }

    pub(in crate::engine) fn spell_casting_prohibited(&self, player_id: &str) -> bool {
        let active_player_id = &self.state.players[self.state.active_player].id;
        (active_player_id != player_id
            && self
                .shared_battlefield_static_modifiers()
                .iter()
                .any(|(_, modifier)| value_kind(modifier) == Some("castOnlyDuringOwnTurn")))
            || self.static_sorcery_timing_restriction_applies(player_id)
            || self.state.rule_modifiers.iter().any(|modifier| {
                (value_kind(modifier) == Some("prohibitAdditionalSpells")
                    || (value_kind(modifier) == Some("playerActionRestriction")
                        && modifier["castSpells"].as_bool() == Some(true)))
                    && modifier["playerId"].as_str() == Some(player_id)
                    && modifier["expiresAfterTurn"]
                        .as_u64()
                        .is_none_or(|turn| turn >= u64::from(self.state.turn_number))
            })
            || self
                .shared_battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    self.static_cast_prohibition_applies(source, modifier, player_id, None)
                })
            || (matches!(
                self.state.step,
                GameStep::BeginningOfCombat
                    | GameStep::DeclareAttackers
                    | GameStep::DeclareBlockers
                    | GameStep::CombatDamage
            ) && self
                .shared_battlefield_static_modifiers()
                .iter()
                .any(|(_, modifier)| {
                    value_kind(modifier) == Some("combatNonmanaActionsProhibited")
                }))
    }

    pub(in crate::engine) fn player_activations_prohibited(&self, player_id: &str) -> bool {
        self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("playerActionRestriction")
                && modifier["playerId"].as_str() == Some(player_id)
                && modifier["activateAbilities"].as_bool() == Some(true)
                && modifier["expiresAfterTurn"]
                    .as_u64()
                    .is_none_or(|turn| turn >= u64::from(self.state.turn_number))
        })
    }

    pub(in crate::engine) fn card_casting_prohibited(
        &self,
        player_id: &str,
        card: &CardDefinition,
    ) -> bool {
        if self.static_card_cast_prohibited(player_id, card) {
            return true;
        }
        // A resolved prohibition on this player's spells matching a filter
        // (`target player can't cast creature spells this turn`, CR 101.2).
        if self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("playerActionRestriction")
                && modifier["playerId"].as_str() == Some(player_id)
                && modifier
                    .get("castSpellsWhere")
                    .is_some_and(|filter| matches_card_filter(card, filter))
                && modifier["expiresAfterTurn"]
                    .as_u64()
                    .is_none_or(|turn| turn >= u64::from(self.state.turn_number))
        }) {
            return true;
        }
        if card.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("rulesMarker")
                && rule["cantCastThroughTurn"]
                    .as_u64()
                    .is_some_and(|turn| u64::from(self.state.turn_number) <= turn)
        }) {
            return true;
        }
        if self.remaining_cast_limit_reached(player_id, card) {
            return true;
        }
        if let Some(minimum) = card
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("rulesMarker"))
            .filter_map(|rule| integer_value(&rule["minimumGraveyardCardsToCast"]))
            .max()
            && self
                .player_index(player_id)
                .ok()
                .is_none_or(|player_index| {
                    self.state.players[player_index].graveyard.len() < minimum as usize
                })
        {
            return true;
        }
        (is_legendary_instant_or_sorcery(&card.type_line)
            && !self.state.players.iter().any(|player| {
                player.battlefield.iter().any(|permanent| {
                    permanent.controller == player_id
                        && self.permanent_is_legendary(permanent)
                        && (self.permanent_is_creature(permanent)
                            || has_card_type(&permanent.definition, "Planeswalker"))
                })
            }))
            || self
                .shared_battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    value_kind(modifier) == Some("castLimitPerTurn")
                        && self.static_population_includes(source, &modifier["players"], player_id)
                        && matches_card_filter(card, &modifier["where"])
                        && integer_value(&modifier["maximum"]).is_some_and(|maximum| {
                            self.state
                                .events
                                .iter()
                                .filter(|event| {
                                    event.turn_number == self.state.turn_number
                                        && event.kind == "spellCast"
                                        && event.player_id.as_deref() == Some(player_id)
                                        && spell_cast_event_matches_filter(
                                            event,
                                            &modifier["where"],
                                        )
                                })
                                .count()
                                >= maximum.max(0) as usize
                        })
                })
    }

    /// `source_owner` is the owner of the cast card: a card in a hand is in
    /// its owner's hand (CR 400.3), so a hand cast is from the caster's own
    /// hand exactly when the caster owns the card.
    pub(in crate::engine) fn spell_cast_from_zone_prohibited(
        &self,
        player_id: &str,
        source_zone: &str,
        source_owner: Option<&str>,
        card: &CardDefinition,
    ) -> bool {
        source_zone != "hand"
            && (self
                .shared_battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    value_kind(modifier) == Some("prohibitCastFromNonHand")
                        && source.controller != player_id
                })
                || self.state.rule_modifiers.iter().any(|modifier| {
                    value_kind(modifier) == Some("prohibitCastFromNonHand")
                        && modifier["protectedPlayerId"].as_str() != Some(player_id)
                }))
            || self
                .shared_battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    value_kind(modifier) == Some("prohibitCastFromZones")
                        // CR 101.2: only the prohibited players' casts.
                        && self.static_population_includes(source, &modifier["players"], player_id)
                        && cast_zone_set_contains(
                            &modifier["zones"],
                            source_zone,
                            source_owner == Some(player_id),
                        )
                        && (modifier["where"].is_null()
                            || matches_card_filter(card, &modifier["where"]))
                })
    }

    pub(in crate::engine) fn player_casts_with_flash(&self, player_id: &str) -> bool {
        self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("castWithFlash")
                && modifier["playerId"].as_str() == Some(player_id)
        }) || self
            .shared_battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some("grantFlashCasting")
                    && flash_grantee(source, modifier, player_id)
                    && !modifier["firstEachTurn"].as_bool().unwrap_or(false)
                    && modifier.get("condition").is_none_or(|condition| {
                        self.condition_value_with_source(
                            condition,
                            &source.controller,
                            &BTreeMap::new(),
                            Some(source),
                        )
                    })
            })
    }

    /// CR 702.8a: the permission over the cards exiled with its source that
    /// admits this exiled card casts it as though it had flash.
    pub(in crate::engine) fn linked_exile_cast_has_flash(
        &self,
        player_id: &str,
        card: &CardInstance,
        source_zone: &str,
    ) -> bool {
        source_zone == "exile"
            && self
                .battlefield_casting_permission(player_id, card, source_zone)
                .is_some_and(|(_, modifier)| {
                    casting_permission_modes::linked_exile_permission(&modifier)
                        && modifier["asThoughFlash"].as_bool() == Some(true)
                })
    }

    pub(in crate::engine) fn card_casts_with_static_flash(
        &self,
        player_id: &str,
        card: &CardDefinition,
        source_zone: &str,
    ) -> bool {
        let controlled_permanent_permission = source_zone == "hand"
            && card.printed_rules().iter().any(|rule| {
                value_kind(rule) == Some("keywordAbility")
                    && conditional_flash_ability_supported(&rule["ability"])
                    && match value_kind(&rule["ability"]) {
                        Some("flashIfControls") => self.state.players.iter().any(|player| {
                            player.battlefield.iter().any(|permanent| {
                                permanent.controller == player_id
                                    && matches_card_filter(
                                        &permanent.definition,
                                        &rule["ability"]["where"],
                                    )
                            })
                        }),
                        Some("flashIfGraveyardThreshold") => self
                            .player_index(player_id)
                            .ok()
                            .is_some_and(|player_index| {
                                let minimum =
                                    integer_value(&rule["ability"]["minimum"]).unwrap_or(i32::MAX);
                                self.state.players[player_index]
                                    .graveyard
                                    .iter()
                                    .filter(|card| {
                                        matches_card_filter(
                                            &card.definition,
                                            &rule["ability"]["where"],
                                        )
                                    })
                                    .count() as i32
                                    >= minimum
                            }),
                        _ => false,
                    }
            });
        let attacking_legendary_permission = card.printed_rules().iter().any(|rule| {
            value_kind(rule) == Some("rulesMarker")
                && rule["flashWithAttackingLegendary"].as_bool() == Some(true)
        }) && self.state.players.iter().any(|player| {
            player.battlefield.iter().any(|permanent| {
                permanent.controller == player_id
                    && self.permanent_is_legendary(permanent)
                    && permanent.flags.get("attacking").copied().unwrap_or(false)
            })
        });
        controlled_permanent_permission
            || attacking_legendary_permission
            || self.printed_self_flash_permission(player_id, card, source_zone)
            || self.one_shot_flash_permission(player_id, card)
            || self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("nextCreatureSpellModifier")
                    && modifier["playerId"].as_str() == Some(player_id)
                    && modifier["grantFlash"].as_bool() == Some(true)
                    && is_creature(card)
            })
            || self
                .shared_battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    value_kind(modifier) == Some("grantFlashCasting")
                        && flash_grantee(source, modifier, player_id)
                        && matches_card_filter(card, &modifier["where"])
                        && modifier.get("condition").is_none_or(|condition| {
                            self.condition_value_with_source(
                                condition,
                                &source.controller,
                                &BTreeMap::new(),
                                Some(source),
                            )
                        })
                        && (!modifier["firstEachTurn"].as_bool().unwrap_or(false)
                            || !self.state.events.iter().any(|event| {
                                event.turn_number == self.state.turn_number
                                    && event.kind == "spellCast"
                                    && event.player_id.as_deref() == Some(player_id)
                                    && spell_cast_event_matches_filter(event, &modifier["where"])
                            }))
                })
            || self
                .shared_battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    value_kind(modifier) == Some("castingPermission")
                        && modifier["asThoughFlash"].as_bool() == Some(true)
                        && modifier["sourceZone"].as_str() == Some(source_zone)
                        // A linked set admits instances, not definitions:
                        // `linked_exile_cast_has_flash` reads it.
                        && !casting_permission_modes::linked_exile_permission(modifier)
                        && match value_kind(&modifier["players"]) {
                            Some("eachPlayer") => true,
                            Some("opponentsOf") => source.controller != player_id,
                            Some("controllerOf") => source.controller == player_id,
                            _ => false,
                        }
                        && matches_card_filter(card, &modifier["where"])
                })
            // CR 702.8a: a library-top permission whose casts have flash.
            || (source_zone == "library"
                && self
                    .shared_battlefield_static_modifiers()
                    .iter()
                    .any(|(source, modifier)| {
                        source.controller == player_id
                            && value_kind(modifier) == Some("playCardsFromTopLibrary")
                            && modifier["asThoughFlash"].as_bool() == Some(true)
                            && matches_card_filter(card, &modifier["where"])
                    }))
    }

    pub(in crate::engine) fn mana_production_factor(&self, player_id: &str) -> usize {
        self.shared_battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                source.controller == player_id
                    && value_kind(modifier) == Some("multiplyManaProduction")
            })
            .filter_map(|(_, modifier)| integer_value(&modifier["factor"]))
            .product::<i32>()
            .max(1) as usize
    }

    pub(in crate::engine) fn static_basic_land_mana(
        &self,
        permanent: &CardInstance,
    ) -> Vec<Vec<String>> {
        let mut symbols = subtypes::effective_basic_land_mana(&permanent.definition)
            .into_iter()
            .flatten()
            .collect::<BTreeSet<_>>();
        if self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("allBasicLandTypesUntilEndOfTurn")
                && modifier["playerId"].as_str() == Some(permanent.controller.as_str())
        }) {
            symbols.extend(["W", "U", "B", "R", "G"].map(ToOwned::to_owned));
        }
        for (source, modifier) in self.battlefield_static_modifiers() {
            if value_kind(&modifier) == Some("nonbasicLandsBecomeMountains")
                && is_land(&permanent.definition)
                && !permanent.definition.type_line.starts_with("Basic ")
                && self.condition_value_with_source(
                    &modifier["condition"],
                    &source.controller,
                    &BTreeMap::new(),
                    Some(&source),
                )
            {
                symbols.clear();
                symbols.insert("R".to_string());
                continue;
            }
            if !Self::static_selector_matches(&source, &modifier["objects"], permanent) {
                continue;
            }
            match value_kind(&modifier) {
                Some("setLandSubtype") => {
                    let symbol = match modifier["subtype"].as_str() {
                        Some("Plains") => Some("W"),
                        Some("Island") => Some("U"),
                        Some("Swamp") => Some("B"),
                        Some("Mountain") => Some("R"),
                        Some("Forest") => Some("G"),
                        _ => None,
                    };
                    symbols.clear();
                    if let Some(symbol) = symbol {
                        symbols.insert(symbol.to_string());
                    }
                }
                Some("addAllBasicLandTypes") => {
                    symbols.extend(["W", "U", "B", "R", "G"].map(ToOwned::to_owned));
                }
                Some("addSubtype") => {
                    let symbol = match modifier["subtype"].as_str() {
                        Some("Plains") => Some("W"),
                        Some("Island") => Some("U"),
                        Some("Swamp") => Some("B"),
                        Some("Mountain") => Some("R"),
                        Some("Forest") => Some("G"),
                        _ => None,
                    };
                    if let Some(symbol) = symbol {
                        symbols.insert(symbol.to_string());
                    }
                }
                _ => {}
            }
        }
        symbols.into_iter().map(|symbol| vec![symbol]).collect()
    }

    pub(in crate::engine) fn goad_source_for(&self, permanent: &CardInstance) -> Option<&str> {
        for player in &self.state.players {
            for source in &player.battlefield {
                if source.controller != permanent.controller
                    && self.effective_rules(&source).iter().any(|rule| {
                        rule["modifiers"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .any(|modifier| value_kind(modifier) == Some("baelothGoad"))
                    })
                    && self.current_power(permanent) < self.current_power(source)
                {
                    return Some(source.controller.as_str());
                }
                if source.attached_to.as_deref() == Some(permanent.instance_id.as_str())
                    && self.effective_rules(&source).iter().any(|rule| {
                        rule["modifiers"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .any(|modifier| value_kind(modifier) == Some("goadAttachedPermanent"))
                    })
                {
                    return Some(source.controller.as_str());
                }
            }
        }
        self.state.rule_modifiers.iter().find_map(|modifier| {
            (value_kind(modifier) == Some("goaded")
                && modifier["objectId"].as_str() == Some(permanent.instance_id.as_str()))
            .then(|| modifier["goadingPlayerId"].as_str())
            .flatten()
        })
    }
}

/// `A spell cast [by an opponent] this way costs MANA more to cast` (CR
/// 601.2f): the increase one cast frame (a granted permission or a
/// resolution-time cast) adds to exactly the spells it casts. The frame
/// records it on the cast declaration, and the total-cost determination
/// adds it with the spell's other increases.
impl GameEngine {
    /// The declaration decision carrying the frame's increase.
    pub(in crate::engine) const CAST_FRAME_COST_INCREASE: &'static str = "castFrameCostIncrease";
    /// The transient permission a resolution-time cast installs for each
    /// card it offers, read while its declarations are prepared.
    pub(in crate::engine) const RESOLUTION_CAST_COST_INCREASE: &'static str =
        "resolutionCastCostIncrease";

    /// `{"manaCost": fixed Oracle mana without {X}, "casters": "any" |
    /// "opponents"}`.
    pub(in crate::engine) fn cast_frame_cost_increase_supported(increase: &Value) -> bool {
        increase["manaCost"].as_str().is_some_and(|cost| {
            !cost.contains("{X}") && super::super::mana::parse_mana_requirement(cost).is_some()
        }) && matches!(increase["casters"].as_str(), Some("any" | "opponents"))
    }

    /// The increase a spell cast by `caster` through a frame controlled by
    /// `frame_controller` carries: `by an opponent` excludes the frame's own
    /// controller.
    pub(in crate::engine) fn cast_frame_cost_increase_for(
        increase: &Value,
        caster: &str,
        frame_controller: &str,
    ) -> Option<String> {
        if increase["casters"].as_str() == Some("opponents") && caster == frame_controller {
            return None;
        }
        increase["manaCost"].as_str().map(ToOwned::to_owned)
    }

    /// The frame increase a cast declaration recorded, as a cost component.
    pub(in crate::engine) fn cast_frame_cost_increases(
        decisions: &BTreeMap<String, Value>,
    ) -> Vec<String> {
        decisions
            .get(Self::CAST_FRAME_COST_INCREASE)
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .into_iter()
            .collect()
    }

    /// Installs, once per offered card, the increase a resolving cast's
    /// frame adds for its caster (CR 601.2f); removed when the cast ends.
    pub(in crate::engine) fn install_resolution_cast_cost_increase(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        player_id: &str,
        cards: &[CardInstance],
    ) {
        let Some(increase) = effect.get("castCostIncrease").and_then(|increase| {
            Self::cast_frame_cost_increase_for(increase, player_id, &stack_object.controller)
        }) else {
            return;
        };
        for card in cards {
            let installed = self.state.permissions.iter().any(|permission| {
                value_kind(permission) == Some(Self::RESOLUTION_CAST_COST_INCREASE)
                    && permission["cardInstanceId"].as_str() == Some(card.instance_id.as_str())
                    && permission["sourceStackId"].as_str() == Some(stack_object.id.as_str())
            });
            if !installed {
                self.state.permissions.push(json!({
                    "kind": Self::RESOLUTION_CAST_COST_INCREASE,
                    "cardInstanceId": card.instance_id,
                    "playerId": player_id,
                    "sourceStackId": stack_object.id,
                    "manaCost": increase,
                }));
            }
        }
    }

    /// Records on a resolution-time declaration of `card` the increase the
    /// resolving cast installed for it and `player_id`.
    pub(in crate::engine) fn record_resolution_cast_cost_increase(
        &self,
        card: &CardInstance,
        player_id: &str,
        decisions: &mut BTreeMap<String, Value>,
    ) {
        if let Some(increase) = self.state.permissions.iter().find_map(|permission| {
            (value_kind(permission) == Some(Self::RESOLUTION_CAST_COST_INCREASE)
                && permission["cardInstanceId"].as_str() == Some(card.instance_id.as_str())
                && permission["playerId"].as_str() == Some(player_id))
            .then(|| permission["manaCost"].as_str())
            .flatten()
        }) {
            decisions.insert(
                Self::CAST_FRAME_COST_INCREASE.to_string(),
                Value::String(increase.to_string()),
            );
        }
    }
}

/// Whether `player_id` holds a `grantFlashCasting` permission of `source`
/// (CR 702.8a): its controller, or the player set `players` names relative
/// to that controller (`Players may cast ... as though they had flash`).
fn flash_grantee(source: &CardInstance, modifier: &Value, player_id: &str) -> bool {
    match modifier.get("players") {
        None => source.controller == player_id,
        Some(players) => match value_kind(players) {
            Some("eachPlayer") => true,
            Some("opponentsOf") => source.controller != player_id,
            _ => false,
        },
    }
}
