//! Layered characteristics: static power/toughness, hexproof and ward
//! modifiers, rule-changing statics and control effects.

use super::super::*;

impl GameEngine {
    pub(in crate::engine) fn static_numeric_expression(
        &self,
        source: &CardInstance,
        expression: &Value,
    ) -> i32 {
        if let Some(value) = integer_value(expression) {
            return value;
        }
        match value_kind(expression) {
            Some("eachColorAmongPermanents") => self
                .player_index(&source.controller)
                .ok()
                .map(|player_index| {
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|permanent| {
                            expression.get("where").is_none_or(|where_filter| {
                                self.permanent_state_matches(permanent, where_filter)
                            })
                        })
                        .flat_map(|permanent| self.permanent_color_symbols(permanent))
                        .collect::<BTreeSet<_>>()
                        .len() as i32
                })
                .unwrap_or(0),
            Some("countDistinctColors") => self
                .player_index(&source.controller)
                .ok()
                .map(|player_index| {
                    self.state.players[player_index]
                        .battlefield
                        .iter()
                        .filter(|permanent| {
                            self.permanent_state_matches(permanent, &expression["where"])
                        })
                        .filter(|permanent| {
                            !expression["excludeSource"].as_bool().unwrap_or(false)
                                || permanent.instance_id != source.instance_id
                        })
                        .flat_map(|permanent| self.permanent_color_symbols(permanent))
                        .collect::<BTreeSet<_>>()
                        .len() as i32
                })
                .unwrap_or(0),
            Some("countAttachedPermanents")
                if value_kind(&expression["attachmentSource"]) == Some("self") =>
            {
                let attached_to = source.attached_to.as_deref();
                self.state
                    .players
                    .iter()
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|permanent| permanent.attached_to.as_deref() == attached_to)
                    .filter(|permanent| {
                        !expression["excludeSource"].as_bool().unwrap_or(false)
                            || permanent.instance_id != source.instance_id
                    })
                    .filter(|permanent| {
                        self.permanent_state_matches(permanent, &expression["where"])
                    })
                    .count() as i32
            }
            Some("multiply") => self
                .static_numeric_expression(
                    source,
                    expression.get("left").unwrap_or(&expression["value"]),
                )
                .saturating_mul(self.static_numeric_expression(
                    source,
                    expression.get("right").unwrap_or(&expression["factor"]),
                )),
            Some("subtract") => self
                .static_numeric_expression(source, &expression["left"])
                .saturating_sub(self.static_numeric_expression(source, &expression["right"])),
            Some("add") => self
                .static_numeric_expression(source, &expression["left"])
                .saturating_add(self.static_numeric_expression(source, &expression["right"])),
            Some("divide") => divide_integer(
                self.static_numeric_expression(source, &expression["left"]),
                self.static_numeric_expression(source, &expression["right"]),
                &expression["round"],
            )
            .unwrap_or(0),
            Some("countCounters") if value_kind(&expression["object"]) == Some("self") => {
                expression["counter"]
                    .as_str()
                    .and_then(|counter| {
                        self.permanent_position(&source.instance_id).and_then(
                            |(player_index, card_index)| {
                                self.state.players[player_index].battlefield[card_index]
                                    .counters
                                    .get(counter)
                                    .copied()
                            },
                        )
                    })
                    .unwrap_or(0)
            }
            Some("countDefendingPlayerPermanents")
                if value_kind(&expression["attacker"]) == Some("self") =>
            {
                self.state
                    .combat
                    .attackers
                    .iter()
                    .find(|attacker| attacker.attacker_id == source.instance_id)
                    .and_then(|attacker| self.player_index(&attacker.defending_player_id).ok())
                    .map(|player_index| {
                        self.state.players[player_index]
                            .battlefield
                            .iter()
                            .filter(|permanent| {
                                self.permanent_state_matches(permanent, &expression["where"])
                            })
                            .count() as i32
                    })
                    .unwrap_or(0)
            }
            _ => self
                .numeric_expression_with_source(expression, &source.controller, Some(source))
                .unwrap_or(0),
        }
    }

    /// The selector of a static that changes sizes (layer 7), read on the
    /// types the permanent has once layer 4 applied (CR 613.1): a land that
    /// became a creature is one of "creatures you control".
    fn size_selector_matches(
        &self,
        source: &CardInstance,
        selector: &Value,
        permanent: &CardInstance,
    ) -> bool {
        if value_kind(selector) != Some("permanents")
            || !static_modifier_site::reads_only_named_traits(&selector["where"])
        {
            return self.static_or_related_selector_matches(source, selector, permanent);
        }
        Self::static_selector_relations_match(source, selector, permanent)
            && !(selector["excludeSource"].as_bool().unwrap_or(false)
                && source.instance_id == permanent.instance_id)
            && self.permanent_matches_effective_filter(permanent, &selector["where"])
    }

    /// The same for a filter with no source.
    fn size_filter_matches(&self, permanent: &CardInstance, filter: &Value) -> bool {
        if static_modifier_site::reads_only_named_traits(filter) {
            return self.permanent_matches_effective_filter(permanent, filter);
        }
        matches_card_filter(
            object_predicate::DefinitionView::for_permanent(permanent),
            filter,
        )
    }

    pub(in crate::engine) fn static_power_toughness_bonus(
        &self,
        permanent: &CardInstance,
    ) -> (i32, i32) {
        let battlefield_bonus = self
            .shared_battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("modifyPowerToughness")
                    && self.size_selector_matches(source, &modifier["objects"], permanent)
                    && modifier.get("condition").is_none_or(|condition| {
                        self.condition_value_with_source(
                            condition,
                            &source.controller,
                            &BTreeMap::new(),
                            Some(source),
                        )
                    })
            })
            .fold((0, 0), |(power, toughness), (source, modifier)| {
                // CR 611.3a: an amount naming `other` than each affected
                // object is evaluated for this permanent.
                (
                    power
                        + self.static_numeric_expression_for_object(
                            source,
                            &modifier["power"],
                            permanent,
                        ),
                    toughness
                        + self.static_numeric_expression_for_object(
                            source,
                            &modifier["toughness"],
                            permanent,
                        ),
                )
            });
        let creature_type_bonus = self
            .shared_battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("modifyPowerToughnessByCreatureTypeCount")
                    && Self::static_selector_matches(source, &modifier["objects"], permanent)
            })
            .map(|(_, modifier)| {
                let maximum = integer_value(&modifier["maximum"]).unwrap_or(10).max(0);
                if permanent_printed_has_keyword(permanent, "changeling") {
                    maximum
                } else {
                    permanent
                        .definition
                        .type_line
                        .split_once(" - ")
                        .map(|(_, subtypes)| subtypes.split_whitespace().count() as i32)
                        .unwrap_or(0)
                        .min(maximum)
                }
            })
            .sum::<i32>();
        let emblem_bonus = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("emblemPermanentModifier")
                    && modifier["playerId"].as_str() == Some(permanent.controller.as_str())
                    && self.size_filter_matches(permanent, &modifier["where"])
            })
            .fold((0, 0), |(power, toughness), modifier| {
                (
                    power + integer_value(&modifier["power"]).unwrap_or(0),
                    toughness + integer_value(&modifier["toughness"]).unwrap_or(0),
                )
            });
        let temporary_bonus = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("temporaryPowerToughnessUntilTurn")
                    && modifier["cardInstanceId"].as_str() == Some(permanent.instance_id.as_str())
                    && self.watched_duration_holds(modifier)
                    && modifier["expiresBeforeTurn"]
                        .as_u64()
                        .is_some_and(|turn| turn > u64::from(self.state.turn_number))
            })
            .fold((0, 0), |(power, toughness), modifier| {
                (
                    power + integer_value(&modifier["power"]).unwrap_or(0),
                    toughness + integer_value(&modifier["toughness"]).unwrap_or(0),
                )
            });
        (
            battlefield_bonus.0 + creature_type_bonus + emblem_bonus.0 + temporary_bonus.0,
            battlefield_bonus.1 + creature_type_bonus + emblem_bonus.1 + temporary_bonus.1,
        )
    }

    fn static_base_power_toughness(&self, permanent: &CardInstance) -> Option<(i32, i32)> {
        if let Some(base) = effect_domains::marker_base_power_toughness(&permanent.definition) {
            return Some(base);
        }
        if let Some(modifier) = self.state.rule_modifiers.iter().find(|modifier| {
            value_kind(modifier) == Some("temporaryBasePowerToughness")
                && modifier["objectId"].as_str() == Some(permanent.instance_id.as_str())
                && modifier["expiresAfterTurn"].as_u64() == Some(u64::from(self.state.turn_number))
        }) {
            return integer_value(&modifier["power"]).zip(integer_value(&modifier["toughness"]));
        }
        if self.permanent_is_creature(permanent)
            && self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("capitolineTriadEmblem")
                    && modifier["playerId"].as_str() == Some(permanent.controller.as_str())
            })
        {
            return Some((9, 9));
        }
        self.shared_battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("setBasePowerToughness")
                    && !Self::is_layer_7a_modifier(modifier)
                    && Self::static_selector_matches(source, &modifier["objects"], permanent)
                    && modifier.get("condition").is_none_or(|condition| {
                        self.condition_value_with_source(
                            condition,
                            &source.controller,
                            &BTreeMap::new(),
                            Some(source),
                        )
                    })
            })
            .last()
            .map(|(source, modifier)| {
                // CR 611.3a: an amount naming the affected object (`each
                // equal to its mana value`) is evaluated for this permanent.
                (
                    self.static_numeric_expression_for_object(
                        source,
                        &modifier["power"],
                        permanent,
                    ),
                    self.static_numeric_expression_for_object(
                        source,
                        &modifier["toughness"],
                        permanent,
                    ),
                )
            })
            .or_else(|| self.characteristic_defining_power_toughness(permanent))
    }

    fn static_set_power(&self, permanent: &CardInstance) -> Option<i32> {
        if let Some(modifier) = self.state.rule_modifiers.iter().rev().find(|modifier| {
            value_kind(modifier) == Some("temporarySetPower")
                && modifier["objectId"].as_str() == Some(permanent.instance_id.as_str())
                && modifier["expiresAfterTurn"].as_u64() == Some(u64::from(self.state.turn_number))
        }) {
            return integer_value(&modifier["power"]);
        }
        self.shared_battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("setPower")
                    && !Self::is_layer_7a_modifier(modifier)
                    && Self::static_selector_matches(source, &modifier["objects"], permanent)
                    && modifier.get("condition").is_none_or(|condition| {
                        self.condition_value_with_source(
                            condition,
                            &source.controller,
                            &BTreeMap::new(),
                            Some(source),
                        )
                    })
            })
            .last()
            .map(|(source, modifier)| self.static_numeric_expression(source, &modifier["power"]))
    }

    fn hone_counter_power_bonus(&self, permanent: &CardInstance) -> i32 {
        self.state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|equipment| {
                equipment.attached_to.as_deref() == Some(permanent.instance_id.as_str())
                    && type_line_contains(&equipment.definition.type_line, "Equipment")
            })
            .map(|equipment| equipment.counters.get("hone").copied().unwrap_or(0))
            .sum()
    }

    fn muckslinger_bonus(&self, permanent: &CardInstance) -> i32 {
        if !self.permanent_is_creature(permanent) {
            return 0;
        }
        self.shared_battlefield_static_modifiers()
            .iter()
            .filter_map(|(source, modifier)| {
                let amount = integer_value(&modifier["amount"])?;
                match value_kind(modifier) {
                    Some("attacking" | "blocking") => Some(amount),
                    _ => None,
                }
            })
            .sum()
    }

    pub(in crate::engine) fn layered_power(&self, permanent: &CardInstance) -> i32 {
        // Read-only: its reads of the static modifiers share one collection.
        let _static_modifier_frame = statics::StaticModifierFrame::enter(self);
        let reaver_bonus = self
            .shared_battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("reaverCleaver")
                    && source.attached_to.as_deref() == Some(permanent.instance_id.as_str())
            })
            .count() as i32;
        let intrinsic = self.static_base_power_toughness(permanent).map_or_else(
            || {
                self.static_set_power(permanent).map_or_else(
                    || current_power(permanent),
                    |base_power| {
                        base_power
                            + super::super::perpetual_modifications::stat_delta(
                                &permanent.definition,
                            )
                            .0
                            + permanent.counters.get("+1/+1").copied().unwrap_or(0)
                            - permanent.counters.get("-1/-1").copied().unwrap_or(0)
                            + permanent.power_modifier
                    },
                )
            },
            |(base_power, _)| {
                base_power
                    + super::super::perpetual_modifications::stat_delta(&permanent.definition).0
                    + permanent.counters.get("+1/+1").copied().unwrap_or(0)
                    - permanent.counters.get("-1/-1").copied().unwrap_or(0)
                    + permanent.power_modifier
            },
        );
        // CR 701.12g: a power an exchange set in layer 7b.
        let intrinsic = self
            .exchanged_intrinsic_stat(permanent, "power")
            .unwrap_or(intrinsic);
        intrinsic
            + self.static_power_toughness_bonus(permanent).0
            + reaver_bonus
            + self.hone_counter_power_bonus(permanent)
            + self.muckslinger_bonus(permanent)
    }

    pub(in crate::engine) fn layered_toughness(&self, permanent: &CardInstance) -> i32 {
        // Read-only: its reads of the static modifiers share one collection.
        let _static_modifier_frame = statics::StaticModifierFrame::enter(self);
        let reaver_bonus = self
            .shared_battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("reaverCleaver")
                    && source.attached_to.as_deref() == Some(permanent.instance_id.as_str())
            })
            .count() as i32;
        let intrinsic = self.static_base_power_toughness(permanent).map_or_else(
            || current_toughness(permanent),
            |(_, base_toughness)| {
                base_toughness
                    + super::super::perpetual_modifications::stat_delta(&permanent.definition).1
                    + permanent.counters.get("+1/+1").copied().unwrap_or(0)
                    - permanent.counters.get("-1/-1").copied().unwrap_or(0)
                    + permanent.toughness_modifier
            },
        );
        // CR 701.12g: a toughness an exchange set in layer 7b.
        let intrinsic = self
            .exchanged_intrinsic_stat(permanent, "toughness")
            .unwrap_or(intrinsic);
        intrinsic
            + self.static_power_toughness_bonus(permanent).1
            + reaver_bonus
            + self.muckslinger_bonus(permanent)
    }

    pub(in crate::engine) fn combat_damage_power(&self, permanent: &CardInstance) -> i32 {
        let power = self.current_power(permanent);
        let toughness = self.current_toughness(permanent);
        if power < 0
            && self.static_modifier_applies_to("assignCombatDamageUsingAbsolutePower", permanent)
        {
            power.saturating_abs()
        } else if toughness > power
            && self.static_modifier_applies_to("assignCombatDamageUsingToughness", permanent)
        {
            toughness
        } else if self.permanent_has_keyword(permanent, "assignsCombatDamageUsingToughness") {
            // CR 510.1a: an effect makes the toughness the assigned damage.
            toughness
        } else {
            power
        }
    }

    pub(in crate::engine) fn static_modifier_applies_to(
        &self,
        expected_kind: &str,
        permanent: &CardInstance,
    ) -> bool {
        self.static_modifier_applies_to_where(expected_kind, permanent, |_| true)
    }

    /// Like [`Self::static_modifier_applies_to`], restricted to modifiers whose
    /// own scope (for example a combat-only prevention) admits the event.
    pub(in crate::engine) fn static_modifier_applies_to_where(
        &self,
        expected_kind: &str,
        permanent: &CardInstance,
        admits: impl Fn(&Value) -> bool,
    ) -> bool {
        self.shared_battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some(expected_kind)
                    && admits(modifier)
                    && if expected_kind == "doesNotUntap" {
                        // `Creatures with power 3 or greater don't untap`:
                        // read, as a restriction on attacks, against the
                        // characteristics it has now (CR 502.3, 613.4).
                        self.combat_restriction_selector_matches(
                            source,
                            &modifier["objects"],
                            permanent,
                        )
                    } else {
                        Self::static_selector_matches(source, &modifier["objects"], permanent)
                    }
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

    pub(in crate::engine) fn hexproof_is_ignored_for(
        &self,
        permanent: &CardInstance,
        targeting_player: &str,
    ) -> bool {
        self.shared_battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                (source.controller == targeting_player
                    || modifier["anyPlayer"].as_bool() == Some(true))
                    && value_kind(modifier) == Some("ignoreHexproof")
                    && Self::static_selector_matches(source, &modifier["objects"], permanent)
            })
    }

    pub(in crate::engine) fn permanent_has_hexproof_from_own_colors_against(
        &self,
        permanent: &CardInstance,
        source: &CardDefinition,
    ) -> bool {
        self.static_modifier_applies_to("hexproofFromOwnColors", permanent)
            && !self
                .permanent_color_symbols(permanent)
                .is_disjoint(&card_color_symbols(source))
    }

    fn ward_is_suppressed_for(&self, permanent: &CardInstance, targeting_player: &str) -> bool {
        self.shared_battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                (source.controller == targeting_player
                    || modifier["anyPlayer"].as_bool() == Some(true))
                    && value_kind(modifier) == Some("suppressWard")
                    && Self::static_selector_matches(source, &modifier["objects"], permanent)
            })
    }

    pub(in crate::engine) fn ward_costs_for_permanent(
        &self,
        permanent: &CardInstance,
        targeting_player: &str,
    ) -> Vec<Value> {
        if self.ward_is_suppressed_for(permanent, targeting_player) {
            return Vec::new();
        }
        let mut costs = ward_costs(
            permanent
                .definition
                .printed_rules()
                .iter()
                .filter(|rule| self.rule_active_for_source(permanent, rule)),
        );
        // `have "Ward—Pay 3 life"`: a ward keyword granted as a rule (CR
        // 702.21a, 613.1f) is read like a printed one.
        costs.extend(
            self.granted_keyword_abilities(permanent)
                .into_iter()
                .filter(|ability| ward_ability_supported(ability))
                .map(|ability| ability["cost"].clone()),
        );
        costs.extend(
            self.shared_battlefield_static_modifiers()
                .iter()
                .filter(|(source, modifier)| {
                    value_kind(modifier) == Some("grantWard")
                        && Self::static_selector_matches(source, &modifier["objects"], permanent)
                })
                .map(|(_, modifier)| modifier["cost"].clone()),
        );
        costs.extend(
            self.shared_battlefield_static_modifiers()
                .iter()
                .filter(|(source, modifier)| {
                    value_kind(modifier) == Some("grantWardToCounteredPermanents")
                        && source.controller == permanent.controller
                        && !permanent.counters.is_empty()
                })
                .map(|(_, modifier)| modifier["cost"].clone()),
        );
        costs
    }

    pub(in crate::engine) fn mill_factor(&self, player_id: &str) -> i32 {
        self.shared_battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                source.controller != player_id && value_kind(modifier) == Some("multiplyMill")
            })
            .filter_map(|(_, modifier)| integer_value(&modifier["factor"]))
            .fold(1_i32, i32::saturating_mul)
            .max(1)
    }

    pub(in crate::engine) fn additional_land_play_count(&self, player_id: &str) -> i32 {
        let battlefield = self
            .shared_battlefield_static_modifiers()
            .iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("additionalLandPlay")
                    && self.static_population_includes(source, &modifier["player"], player_id)
            })
            .filter_map(|(_, modifier)| integer_value(&modifier["count"]))
            .fold(0_i32, i32::saturating_add);
        let temporary = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                value_kind(modifier) == Some("additionalLandPlay")
                    && modifier["playerId"].as_str() == Some(player_id)
                    && modifier["expiresAfterTurn"].as_u64()
                        == Some(u64::from(self.state.turn_number))
            })
            .filter_map(|modifier| integer_value(&modifier["count"]))
            .fold(0_i32, i32::saturating_add);
        battlefield.saturating_add(temporary).max(0)
    }

    pub(in crate::engine) fn can_play_lands_from_graveyard(&self, player_id: &str) -> bool {
        self.shared_battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                source.controller == player_id
                    && (value_kind(modifier) == Some("playLandsFromGraveyard")
                        || value_kind(modifier) == Some("eccStaticAbility")
                            && modifier["ability"].as_str() == Some("muldrothaGraveyardPermission")
                            && self.state.players[self.state.active_player].id == player_id)
            })
    }

    pub(in crate::engine) fn has_ecc_static_ability(
        &self,
        ability: &str,
        controller_id: Option<&str>,
    ) -> bool {
        self.shared_battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some("eccStaticAbility")
                    && modifier["ability"].as_str() == Some(ability)
                    && controller_id.is_none_or(|player_id| source.controller == player_id)
            })
    }

    pub(in crate::engine) fn refresh_control_effects(&mut self) {
        self.expire_watched_durations();
        let expired = self
            .state
            .rule_modifiers
            .iter()
            .filter(|modifier| {
                matches!(
                    value_kind(modifier),
                    Some(
                        "controlWhileSourceTapped"
                            | "controlWhileSourceAttached"
                            | "controlWhileSourceControlled"
                            | "controlWhileSourceState"
                    )
                )
            })
            .filter(|modifier| {
                if let Some(lapsed) = self.source_state_control_lapsed(modifier) {
                    return lapsed;
                }
                let Some(source_id) = modifier["sourceCardInstanceId"].as_str() else {
                    return true;
                };
                let Some((player_index, card_index)) = self.permanent_position(source_id) else {
                    return true;
                };
                let source = &self.state.players[player_index].battlefield[card_index];
                let source_changed =
                    modifier["sourceController"].as_str() != Some(source.controller.as_str());
                if value_kind(modifier) == Some("controlWhileSourceTapped") {
                    !source.tapped || source_changed
                } else if value_kind(modifier) == Some("controlWhileSourceControlled") {
                    // CR 611.2b, 400.7: a new incarnation is a new object.
                    source_changed
                        || modifier["sourceIdentity"].as_str()
                            != Self::tracked_zone_identity(source)
                } else {
                    source_changed
                        || source.attached_to.as_deref()
                            != modifier["targetCardInstanceId"].as_str()
                }
            })
            .cloned()
            .collect::<Vec<_>>();
        for modifier in &expired {
            let Some(target_id) = modifier["targetCardInstanceId"].as_str() else {
                continue;
            };
            let Some(original_controller) = modifier["originalController"].as_str() else {
                continue;
            };
            if self
                .change_permanent_controller(target_id, original_controller)
                .ok()
                .flatten()
                .is_some()
            {
                self.record_event(
                    "controlChanged",
                    Some(original_controller.to_string()),
                    Some(target_id.to_string()),
                    json!({
                        "restored": true,
                        "sourceCardInstanceId": modifier["sourceCardInstanceId"],
                    }),
                );
            }
        }
        self.state.rule_modifiers.retain(|modifier| {
            !matches!(
                value_kind(modifier),
                Some(
                    "controlWhileSourceTapped"
                        | "controlWhileSourceAttached"
                        | "controlWhileSourceControlled"
                        | "controlWhileSourceState"
                )
            ) || !expired.contains(modifier)
        });

        let attached_control_effects = self
            .battlefield_static_modifiers()
            .into_iter()
            .filter(|(_, modifier)| value_kind(modifier) == Some("controlAttachedPermanent"))
            .filter_map(|(source, _)| {
                source
                    .attached_to
                    .clone()
                    .map(|target_id| (source, target_id))
            })
            .collect::<Vec<_>>();
        for (source, target_id) in attached_control_effects {
            if self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("controlWhileSourceAttached")
                    && modifier["sourceCardInstanceId"].as_str()
                        == Some(source.instance_id.as_str())
                    && modifier["targetCardInstanceId"].as_str() == Some(target_id.as_str())
                    && modifier["sourceController"].as_str() == Some(source.controller.as_str())
            }) {
                continue;
            }
            let Some((target_player, target_index)) = self.permanent_position(&target_id) else {
                continue;
            };
            let original_controller = self.state.players[target_player].battlefield[target_index]
                .controller
                .clone();
            if original_controller == source.controller {
                continue;
            }
            if self
                .change_permanent_controller(&target_id, &source.controller)
                .ok()
                .flatten()
                .is_none()
            {
                continue;
            }
            self.state.rule_modifiers.push(json!({
                "kind": "controlWhileSourceAttached",
                "sourceCardInstanceId": source.instance_id,
                "sourceController": source.controller,
                "targetCardInstanceId": target_id,
                "originalController": original_controller,
            }));
            self.record_event(
                "controlChanged",
                Some(source.controller),
                Some(target_id),
                json!({ "sourceCardInstanceId": source.instance_id }),
            );
        }
    }
}
