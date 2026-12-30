//! Effective permanent characteristics: keywords, protection, card types,
//! filters, state and history.

use super::super::*;
use std::cell::OnceCell;

impl GameEngine {
    pub(in crate::engine) fn activation_mana_can_be_spent_as_any_color(
        &self,
        player_id: &str,
        permanent: &CardInstance,
    ) -> bool {
        self.battlefield_static_modifiers()
            .into_iter()
            .any(|(source, modifier)| {
                source.controller == player_id
                    && value_kind(&modifier) == Some("spendManaAsAnyColorForActivatedAbilities")
                    && Self::static_selector_matches(&source, &modifier["objects"], permanent)
            })
    }

    pub(in crate::engine) fn effective_flashback_cost(&self, card: &CardInstance) -> Option<Value> {
        flashback_cost(&card.definition).cloned().or_else(|| {
            self.battlefield_static_modifiers()
                .into_iter()
                .find(|(source, modifier)| {
                    value_kind(modifier) == Some("grantFlashbackInGraveyard")
                        && source.controller == card.owner
                        && (!modifier["duringControllerTurnOnly"]
                            .as_bool()
                            .unwrap_or(false)
                            || self.state.players[self.state.active_player].id == source.controller)
                        && matches_card_filter(&card.definition, &modifier["where"])
                })
                .map(|(_, modifier)| {
                    if value_kind(&modifier["cost"]) == Some("manaCostOfCard") {
                        json!({ "kind": "payMana", "manaCost": card.definition.mana_cost })
                    } else {
                        modifier["cost"].clone()
                    }
                })
        })
    }

    pub fn permanent_has_effective_keyword(&self, permanent: &CardInstance, keyword: &str) -> bool {
        self.permanent_has_effective_keyword_with(permanent, keyword, &OnceCell::new())
    }

    /// [`Self::permanent_has_effective_keyword`] reading the battlefield
    /// static modifiers through `statics`, computed on first use. A reader
    /// that asks several keywords of several permanents in one unchanged
    /// state (the per-view keyword list) shares one cell between them.
    pub(in crate::engine) fn permanent_has_effective_keyword_with(
        &self,
        permanent: &CardInstance,
        keyword: &str,
        statics: &OnceCell<Vec<(CardInstance, Value)>>,
    ) -> bool {
        if self.permanent_loses_all_abilities(permanent) {
            return false;
        }
        if self.keyword_removed_by_resolved_effect(permanent, keyword) {
            return false;
        }
        if self.static_keyword_loss_applies(permanent, keyword) {
            return false;
        }
        let keyword_counter = match keyword {
            "doubleStrike" => Some("double strike"),
            "firstStrike" => Some("first strike"),
            "indestructible" => Some("indestructible"),
            "lifelink" => Some("lifelink"),
            "menace" => Some("menace"),
            "reach" => Some("reach"),
            "trample" => Some("trample"),
            "vigilance" => Some("vigilance"),
            "flying" => Some("flying"),
            "deathtouch" => Some("deathtouch"),
            "hexproof" => Some("hexproof"),
            "haste" => Some("haste"),
            _ => None,
        };
        (keyword == "haste" && permanent.flags.get("blitzed").copied().unwrap_or(false))
            || (keyword == "haste" && permanent.flags.get("dashed").copied().unwrap_or(false))
            || (keyword == "haste"
                && permanent
                    .flags
                    .get("suspendedCastHaste")
                    .copied()
                    .unwrap_or(false))
            || keyword_counter
                .is_some_and(|counter| permanent.counters.get(counter).copied().unwrap_or(0) > 0)
            || permanent
                .definition
                .printed_rules()
                .iter()
                .filter(|rule| keyword_rule_supported(rule))
                .filter(|rule| self.rule_active_for_source(permanent, rule))
                .any(|rule| rule_contains_keyword(rule, keyword))
            || self.has_granted_keyword_rule(permanent, keyword)
            || self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("temporaryKeywordUntilTurn")
                    && modifier["cardInstanceId"].as_str() == Some(permanent.instance_id.as_str())
                    && modifier["keyword"].as_str() == Some(keyword)
                    && self.watched_duration_holds(modifier)
                    && modifier["expiresBeforeTurn"]
                        .as_u64()
                        .is_some_and(|turn| turn > u64::from(self.state.turn_number))
            })
            || self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("emblemPermanentModifier")
                    && modifier["playerId"].as_str() == Some(permanent.controller.as_str())
                    && matches_card_filter(
                        object_predicate::DefinitionView::for_permanent(permanent),
                        &modifier["where"],
                    )
                    && modifier["keywords"].as_array().is_some_and(|keywords| {
                        keywords.iter().any(|value| value.as_str() == Some(keyword))
                    })
            })
            || statics
                .get_or_init(|| self.battlefield_static_modifiers())
                .iter()
                .any(|(source, modifier)| {
                    value_kind(modifier) == Some("grantKeyword")
                        && modifier["keyword"].as_str() == Some(keyword)
                        && if attack_defender_restriction::is_combat_restriction_marker(keyword) {
                            // A combat marker is read at declaration against
                            // effective characteristics (`creatures without
                            // flying`); no selector queries a marker, so this
                            // cannot recurse into itself.
                            self.combat_restriction_selector_matches(
                                source,
                                &modifier["objects"],
                                permanent,
                            )
                        } else {
                            self.static_keyword_selector_matches(
                                source,
                                &modifier["objects"],
                                permanent,
                            )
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
            || statics
                .get_or_init(|| self.battlefield_static_modifiers())
                .iter()
                .any(|(source, modifier)| {
                    value_kind(modifier) == Some(keyword)
                        && source.instance_id == permanent.instance_id
                        && value_kind(&modifier["object"]) == Some("self")
                        && modifier.get("condition").is_none_or(|condition| {
                            self.condition_value_with_source(
                                condition,
                                &source.controller,
                                &BTreeMap::new(),
                                Some(source),
                            )
                        })
                })
            || self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("linkedKeyword")
                    && modifier["targetCardInstanceId"].as_str()
                        == Some(permanent.instance_id.as_str())
                    && modifier["keyword"].as_str() == Some(keyword)
                    && modifier["sourceCardInstanceId"]
                        .as_str()
                        .and_then(|source_id| self.permanent_position(source_id))
                        .is_some_and(|(player_index, card_index)| {
                            let source = &self.state.players[player_index].battlefield[card_index];
                            !modifier["requiresSameController"].as_bool().unwrap_or(true)
                                || modifier["sourceController"].as_str()
                                    == Some(source.controller.as_str())
                        })
            })
            || self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("counterLinkedCharacteristics")
                    && modifier["cardInstanceId"].as_str() == Some(permanent.instance_id.as_str())
                    && modifier["keywords"]
                        .as_array()
                        .is_some_and(|keywords| keywords.iter().any(|value| value == keyword))
                    && modifier["counter"].as_str().is_some_and(|counter| {
                        permanent.counters.get(counter).copied().unwrap_or(0) > 0
                    })
            })
            || statics
                .get_or_init(|| self.battlefield_static_modifiers())
                .iter()
                .any(|(source, modifier)| match value_kind(modifier) {
                    _ => false,
                })
    }

    pub(in crate::engine) fn permanent_has_keyword(
        &self,
        permanent: &CardInstance,
        keyword: &str,
    ) -> bool {
        self.permanent_has_effective_keyword(permanent, keyword)
    }

    pub(in crate::engine) fn permanent_cannot_pay_tap_symbol(
        &self,
        permanent: &CardInstance,
    ) -> bool {
        permanent.tapped
            || (permanent.summoning_sick
                && self.permanent_is_creature(permanent)
                && !self.permanent_has_effective_keyword(permanent, "haste")
                && !self.activates_as_though_haste(permanent))
    }

    /// CR 107.6, 302.6: `{Q}` needs a tapped source, and a creature's
    /// ability with the untap symbol obeys the same continuous-control rule
    /// as one with the tap symbol (haste lifts it).
    pub(in crate::engine) fn permanent_cannot_pay_untap_symbol(
        &self,
        permanent: &CardInstance,
    ) -> bool {
        !permanent.tapped
            || (permanent.summoning_sick
                && self.permanent_is_creature(permanent)
                && !self.permanent_has_effective_keyword(permanent, "haste")
                && !self.activates_as_though_haste(permanent))
    }

    pub(in crate::engine) fn ring_bearer_level(&self, permanent: &CardInstance) -> i64 {
        self.state
            .rule_modifiers
            .iter()
            .find(|modifier| {
                value_kind(modifier) == Some("ringEmblem")
                    && modifier["playerId"].as_str() == Some(permanent.controller.as_str())
                    && modifier["bearerId"].as_str() == Some(permanent.instance_id.as_str())
            })
            .and_then(|modifier| modifier["level"].as_i64())
            .unwrap_or(0)
    }

    /// Whether one quality of a protection's `from` list covers `source`
    /// for the protected `permanent` (CR 702.16a): the shared quality matcher,
    /// with the permanent's current colors for `each of its colors`. A
    /// permanent `source` (an attached Aura, a blocker) is the default kind.
    pub(in crate::engine) fn protection_qualities_cover(
        &self,
        permanent: &CardInstance,
        source: &CardDefinition,
        qualities: &Value,
    ) -> bool {
        self.protection_qualities_cover_source(
            permanent,
            source,
            ProtectionSourceDomain::Permanent,
            qualities,
        )
    }

    fn protection_qualities_cover_source(
        &self,
        permanent: &CardInstance,
        source: &CardDefinition,
        domain: ProtectionSourceDomain,
        qualities: &Value,
    ) -> bool {
        card_matches_any_protection_quality(source, domain, qualities, || {
            self.permanent_color_symbols(permanent)
        })
    }

    /// Protection from a permanent source: a blocker (CR 702.16f), an
    /// attached Aura or Equipment (CR 702.16c-d).
    pub(in crate::engine) fn permanent_is_protected_from_card(
        &self,
        permanent: &CardInstance,
        source: &CardDefinition,
    ) -> bool {
        self.permanent_is_protected_from_source(
            permanent,
            source,
            ProtectionSourceDomain::Permanent,
        )
    }

    /// Protection from `source` of kind `domain` (CR 702.16b-f): a targeting
    /// or damaging spell, or a permanent.
    pub(in crate::engine) fn permanent_is_protected_from_source(
        &self,
        permanent: &CardInstance,
        source: &CardDefinition,
        domain: ProtectionSourceDomain,
    ) -> bool {
        self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("temporaryProtection")
                && modifier["cardInstanceId"].as_str() == Some(permanent.instance_id.as_str())
                && Self::modifier_incarnation_current(modifier, permanent)
                && modifier["expiresAfterTurn"]
                    .as_u64()
                    .is_none_or(|turn| turn >= u64::from(self.state.turn_number))
                && modifier["expiresAtTurnStart"]
                    .as_str()
                    .is_none_or(|player_id| {
                        self.state.players[self.state.active_player].id != player_id
                            || self.state.step != GameStep::Untap
                    })
                && self.protection_qualities_cover_source(
                    permanent,
                    source,
                    domain,
                    &modifier["from"],
                )
        }) || self.effective_rules(&permanent).iter().any(|rule| {
            let abilities = match value_kind(rule) {
                Some("keywordAbility") => vec![&rule["ability"]],
                Some("keywordAbilityGroup") => {
                    rule["abilities"].as_array().into_iter().flatten().collect()
                }
                _ => Vec::new(),
            };
            abilities.into_iter().any(|ability| {
                value_kind(ability) == Some("protection")
                    && self.protection_qualities_cover_source(
                        permanent,
                        source,
                        domain,
                        &ability["from"],
                    )
            })
        }) || self.shared_battlefield_static_modifiers().iter().any(
            |(modifier_source, modifier)| {
                Self::static_selector_matches(modifier_source, &modifier["objects"], permanent)
                    && match value_kind(modifier) {
                        Some("grantProtection") => self.protection_qualities_cover_source(
                            permanent,
                            source,
                            domain,
                            &modifier["from"],
                        ),
                        Some("grantProtectionChosenCardType") => modifier["decisionId"]
                            .as_str()
                            .and_then(|decision_id| {
                                stored_decision_value(&modifier_source.definition, decision_id)
                            })
                            .is_some_and(|card_type| has_card_type(source, card_type)),
                        _ => false,
                    }
            },
        )
    }

    pub(in crate::engine) fn permanent_has_self_static_modifier(
        &self,
        permanent: &CardInstance,
        modifier_kind: &str,
    ) -> bool {
        self.shared_battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                source.instance_id == permanent.instance_id
                    && value_kind(modifier) == Some(modifier_kind)
                    && value_kind(&modifier["object"]) == Some("self")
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

    pub(in crate::engine) fn permanent_keyword_count(
        &self,
        permanent: &CardInstance,
        keyword: &str,
        field: &str,
    ) -> i32 {
        if self.permanent_loses_all_abilities(permanent) {
            return 0;
        }
        permanent
            .definition
            .printed_rules()
            .iter()
            .filter(|rule| self.rule_active_for_source(permanent, rule))
            .flat_map(|rule| match value_kind(rule) {
                Some("keywordAbility") => vec![&rule["ability"]],
                Some("keywordAbilityGroup") => rule["abilities"]
                    .as_array()
                    .map(|abilities| abilities.iter().collect())
                    .unwrap_or_default(),
                _ => Vec::new(),
            })
            .filter(|ability| value_kind(ability) == Some(keyword))
            .filter_map(|ability| integer_value(&ability[field]))
            .sum::<i32>()
            .saturating_add(self.granted_keyword_parameter_total(permanent, keyword, field))
            .max(0)
    }

    pub(in crate::engine) fn remove_counters_from_permanent(
        &mut self,
        instance_id: &str,
        counter: &str,
        count: i32,
        reason: &str,
    ) -> i32 {
        let Some(plan) = self.prepare_counter_removal(instance_id, counter, count, reason) else {
            return 0;
        };
        if !self.commit_prepared_counter_removal(&plan) {
            return 0;
        }
        self.publish_prepared_counter_removal(&plan);
        plan.actual
    }

    pub(in crate::engine) fn permanent_has_static_modifier(
        &self,
        permanent: &CardInstance,
        modifier_kind: &str,
    ) -> bool {
        self.shared_battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some(modifier_kind)
                    && (source.instance_id == permanent.instance_id
                        && value_kind(&modifier["object"]) == Some("self")
                        || Self::static_selector_matches(source, &modifier["objects"], permanent))
            })
    }

    pub(in crate::engine) fn player_has_battlefield_static_modifier(
        &self,
        player_id: &str,
        modifier_kind: &str,
    ) -> bool {
        self.player_static_modifier_present(player_id, modifier_kind)
            || self.player_has_granted_keyword(player_id, modifier_kind)
    }

    pub(in crate::engine) fn permanent_has_card_type(
        &self,
        permanent: &CardInstance,
        card_type: &str,
    ) -> bool {
        // Read-only: its reads of the static modifiers share one collection.
        let _static_modifier_frame = statics::StaticModifierFrame::enter(self);
        if card_type.eq_ignore_ascii_case("Creature")
            && keyword_programs::reconfigured_while_attached(permanent)
        {
            return false;
        }
        if card_type.eq_ignore_ascii_case("Creature")
            && permanent
                .flags
                .get("impendingCostPaid")
                .copied()
                .unwrap_or(false)
            && permanent.counters.get("time").copied().unwrap_or(0) > 0
        {
            return false;
        }
        let temporarily_added = self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("temporaryCardType")
                && modifier["objectId"].as_str() == Some(permanent.instance_id.as_str())
                && modifier["expiresAfterTurn"]
                    .as_u64()
                    .is_none_or(|turn| turn == u64::from(self.state.turn_number))
                && modifier["cardType"]
                    .as_str()
                    .is_some_and(|value| value.eq_ignore_ascii_case(card_type))
        });
        let continuously_added =
            self.shared_battlefield_static_modifiers()
                .iter()
                .any(|(source, modifier)| {
                    value_kind(modifier) == Some("addCardType")
                        && modifier["cardType"]
                            .as_str()
                            .is_some_and(|value| value.eq_ignore_ascii_case(card_type))
                        && Self::static_selector_matches(source, &modifier["objects"], permanent)
                        && modifier.get("condition").is_none_or(|condition| {
                            self.condition_value_with_source(
                                condition,
                                &source.controller,
                                &BTreeMap::new(),
                                Some(source),
                            )
                        })
                });
        // CR 205.1a: the latest card-type set recorded on this object replaces
        // its printed card types; later additive effects still add theirs.
        let base_has_type = self
            .static_card_type_set(permanent)
            .or_else(|| effect_domains::marker_card_types(&permanent.definition))
            .map_or_else(
                || has_card_type(&permanent.definition, card_type),
                |types| {
                    types
                        .iter()
                        .any(|value| value.eq_ignore_ascii_case(card_type))
                },
            );
        if !base_has_type && !temporarily_added && !continuously_added {
            return false;
        }
        !self
            .shared_battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                source.instance_id == permanent.instance_id
                    && value_kind(modifier) == Some("removeCardTypeWhile")
                    && modifier["cardType"].as_str() == Some(card_type)
                    && self.condition_value_with_source(
                        &modifier["condition"],
                        &source.controller,
                        &BTreeMap::new(),
                        Some(source),
                    )
            })
    }

    pub(in crate::engine) fn permanent_is_attacking_alone(&self, permanent: &CardInstance) -> bool {
        let mut controlled_attackers = self.state.combat.attackers.iter().filter(|assignment| {
            self.permanent_position(&assignment.attacker_id)
                .is_some_and(|(player_index, card_index)| {
                    self.state.players[player_index].battlefield[card_index].controller
                        == permanent.controller
                })
        });
        controlled_attackers
            .next()
            .is_some_and(|assignment| assignment.attacker_id == permanent.instance_id)
            && controlled_attackers.next().is_none()
    }

    pub(in crate::engine) fn attack_defender_matches_predicate(
        &self,
        predicate: &Value,
        defender: &TargetRef,
    ) -> bool {
        match value_kind(predicate) {
            Some("player") => matches!(
                defender,
                TargetRef::Player { player_id }
                    if predicate["playerId"].as_str() == Some(player_id.as_str())
            ),
            Some("permanent") => {
                let TargetRef::Permanent { instance_id } = defender else {
                    return false;
                };
                self.permanent_position(instance_id)
                    .map(|(player_index, card_index)| {
                        &self.state.players[player_index].battlefield[card_index]
                    })
                    .is_some_and(|permanent| {
                        predicate["controllerId"].as_str() == Some(permanent.controller.as_str())
                            && self
                                .permanent_matches_effective_filter(permanent, &predicate["where"])
                    })
            }
            Some("union") => predicate["operands"].as_array().is_some_and(|operands| {
                operands
                    .iter()
                    .any(|operand| self.attack_defender_matches_predicate(operand, defender))
            }),
            _ => false,
        }
    }

    pub(in crate::engine) fn permanent_matches_effective_filter(
        &self,
        permanent: &CardInstance,
        filter: &Value,
    ) -> bool {
        match value_kind(filter) {
            Some(kind) if object_relation_eval::is_relation_kind(kind) => self
                .eval_object_relation(
                    filter,
                    runtime_object_filter::ObjectFilterView::Permanent(permanent),
                ),
            Some("nameEquals") => filter["value"].as_str().is_some_and(|name| {
                let effective_name = self
                    .battlefield_static_modifiers()
                    .into_iter()
                    .find_map(|(source, modifier)| {
                        (value_kind(&modifier) == Some("setName")
                            && Self::static_selector_matches(
                                &source,
                                &modifier["objects"],
                                permanent,
                            ))
                        .then(|| modifier["name"].as_str().map(ToOwned::to_owned))
                        .flatten()
                    })
                    .unwrap_or_else(|| permanent.definition.name.clone());
                effective_name.eq_ignore_ascii_case(name)
            }),
            Some("cardTypeContains") => filter["value"]
                .as_str()
                .is_some_and(|card_type| self.permanent_has_card_type(permanent, card_type)),
            Some("colorContains") => filter["value"].as_str().is_some_and(|color| {
                color_name_to_symbol(color)
                    .is_some_and(|symbol| self.permanent_color_symbols(permanent).contains(symbol))
            }),
            Some("colorDoesNotContain") => filter["value"].as_str().is_some_and(|color| {
                color_name_to_symbol(color)
                    .is_some_and(|symbol| !self.permanent_color_symbols(permanent).contains(symbol))
            }),
            Some("subtypeContains") => filter["value"].as_str().is_some_and(|subtype| {
                if let Some(member) = self.static_subtype_membership(permanent, subtype) {
                    return member;
                }
                let set_subtypes = self.shared_battlefield_static_modifiers().iter().find_map(
                    |(source, modifier)| {
                        (matches!(value_kind(modifier), Some("setLandSubtype" | "setSubtypes"))
                            && Self::static_selector_matches(
                                source,
                                &modifier["objects"],
                                permanent,
                            ))
                        .then(|| {
                            if value_kind(modifier) == Some("setLandSubtype") {
                                modifier["subtype"]
                                    .as_str()
                                    .map(|value| vec![value.to_string()])
                            } else {
                                modifier["subtypes"].as_array().map(|values| {
                                    values
                                        .iter()
                                        .filter_map(Value::as_str)
                                        .map(ToOwned::to_owned)
                                        .collect::<Vec<_>>()
                                })
                            }
                        })
                        .flatten()
                    },
                );
                // A classless filter names a creature subtype by its registry
                // membership; the marker's class is that subtype's class.
                let marker_class = filter["subtypeClass"]
                    .as_str()
                    .or_else(|| subtypes::registered_subtype_class(subtype));
                let marker_membership = marker_class.and_then(|subtype_class| {
                    subtypes::marker_subtype_membership(
                        &permanent.definition,
                        subtype_class,
                        subtype,
                    )
                });
                if marker_membership == Some(false) {
                    return false;
                }
                filter["subtypeClass"]
                    .as_str()
                    .is_some_and(|subtype_class| {
                        subtypes::definition_has_all_subtypes(&permanent.definition, subtype_class)
                    })
                    || marker_membership == Some(true)
                    || (object_predicate::is_creature_subtype(subtype)
                        && self.permanent_has_changeling(permanent))
                    || set_subtypes.as_ref().is_some_and(|values| {
                        values
                            .iter()
                            .any(|value| value.eq_ignore_ascii_case(subtype))
                    })
                    || (set_subtypes.is_none() && has_card_subtype(&permanent.definition, subtype))
                    || (matches!(
                        subtype.to_ascii_lowercase().as_str(),
                        "plains" | "island" | "swamp" | "mountain" | "forest"
                    ) && self.shared_battlefield_static_modifiers().iter().any(
                        |(source, modifier)| {
                            value_kind(modifier) == Some("addAllBasicLandTypes")
                                && Self::static_selector_matches(
                                    source,
                                    &modifier["objects"],
                                    permanent,
                                )
                        },
                    ))
                    || self.shared_battlefield_static_modifiers().iter().any(
                        |(source, modifier)| {
                            value_kind(modifier) == Some("addSubtype")
                                && modifier["subtype"]
                                    .as_str()
                                    .is_some_and(|value| value.eq_ignore_ascii_case(subtype))
                                && Self::static_selector_matches(
                                    source,
                                    &modifier["objects"],
                                    permanent,
                                )
                                && modifier.get("condition").is_none_or(|condition| {
                                    self.condition_value_with_source(
                                        condition,
                                        &source.controller,
                                        &BTreeMap::new(),
                                        Some(source),
                                    )
                                })
                        },
                    )
                    || self.state.rule_modifiers.iter().any(|modifier| {
                        value_kind(modifier) == Some("temporarySubtype")
                            && modifier["cardInstanceId"].as_str()
                                == Some(permanent.instance_id.as_str())
                            && modifier["subtype"]
                                .as_str()
                                .is_some_and(|value| value.eq_ignore_ascii_case(subtype))
                            && modifier["expiresAfterTurn"].as_u64()
                                == Some(u64::from(self.state.turn_number))
                            || value_kind(modifier) == Some("counterLinkedCharacteristics")
                                && modifier["cardInstanceId"].as_str()
                                    == Some(permanent.instance_id.as_str())
                                && modifier["addSubtypes"].as_array().is_some_and(|subtypes| {
                                    subtypes.iter().any(|value| {
                                        value.as_str().is_some_and(|value| {
                                            value.eq_ignore_ascii_case(subtype)
                                        })
                                    })
                                })
                                && modifier["counter"].as_str().is_some_and(|counter| {
                                    permanent.counters.get(counter).copied().unwrap_or(0) > 0
                                })
                    })
            }),
            Some("isTapped") => permanent.tapped,
            // CR 122.1: counters are battlefield state, read from the
            // permanent itself (any kind, or the named kind).
            Some("hasCounter") => counter_presence_matches(&permanent.counters, filter),
            Some("hasDesignation") => permanent_has_designation(permanent, filter),
            Some("isAttacking") => permanent.flags.get("attacking").copied().unwrap_or(false),
            Some("isAttackingAlone") => self.permanent_is_attacking_alone(permanent),
            Some("isLegendary") => {
                self.permanent_is_legendary(permanent)
                    || self.permanent_has_added_supertype(permanent, "Legendary")
            }
            // CR 105.2: the number of colors is read from the effective color
            // characteristic, the same one `colorContains` uses.
            Some("compare")
                if value_kind(&filter["left"]) == Some("colorCountOf")
                    && value_kind(&filter["left"]["object"]) == Some("candidate") =>
            {
                integer_value(&filter["right"])
                    .and_then(|value| i32::try_from(value).ok())
                    .is_some_and(|right| {
                        object_predicate::compare_integers(
                            self.permanent_color_symbols(permanent).len() as i32,
                            filter["operator"].as_str(),
                            right,
                        )
                    })
            }
            Some("isBasic") => permanent
                .definition
                .type_line
                .split_whitespace()
                .any(|word| word.eq_ignore_ascii_case("Basic")),
            Some("isEquipped") => self
                .state
                .players
                .iter()
                .flat_map(|player| player.battlefield.iter())
                .any(|attachment| {
                    attachment.attached_to.as_deref() == Some(permanent.instance_id.as_str())
                        && type_line_contains(&attachment.definition.type_line, "Equipment")
                }),
            Some("isModified") => {
                !permanent.counters.is_empty()
                    || self
                        .state
                        .players
                        .iter()
                        .flat_map(|player| player.battlefield.iter())
                        .any(|attachment| {
                            attachment.attached_to.as_deref()
                                == Some(permanent.instance_id.as_str())
                                && (type_line_contains(
                                    &attachment.definition.type_line,
                                    "Equipment",
                                ) || type_line_contains(
                                    &attachment.definition.type_line,
                                    "Aura",
                                ))
                        })
            }
            Some(kind @ ("isBlocked" | "isUnblockedAttacker")) => {
                self.combat_block_status_matches(permanent, kind) == Some(true)
            }
            Some(kind) if object_predicate_eval::permanent_state_status_kind(kind) => {
                self.permanent_state_status_matches(permanent, kind) == Some(true)
            }
            // The abilities the permanent has now, not its printed ones
            // (CR 613.1f).
            Some(
                kind @ (object_predicate::HAS_ABILITY
                | object_predicate::HAS_MANA_ABILITY
                | object_predicate::HAS_ACTIVATED_ABILITY),
            ) => self.permanent_has_ability_class(permanent, kind),
            Some("hasAttachedAura") => self
                .state
                .players
                .iter()
                .flat_map(|player| player.battlefield.iter())
                .any(|attachment| {
                    attachment.attached_to.as_deref() == Some(permanent.instance_id.as_str())
                        && type_line_contains(&attachment.definition.type_line, "Aura")
                }),
            Some("hasKeyword") => filter["value"]
                .as_str()
                .is_some_and(|keyword| self.permanent_has_keyword(permanent, keyword)),
            Some("or") => filter["operands"].as_array().is_some_and(|operands| {
                operands
                    .iter()
                    .any(|operand| self.permanent_matches_effective_filter(permanent, operand))
            }),
            Some("and") => filter["operands"].as_array().is_some_and(|operands| {
                operands
                    .iter()
                    .all(|operand| self.permanent_matches_effective_filter(permanent, operand))
            }),
            Some("not") => !self.permanent_matches_effective_filter(permanent, &filter["operand"]),
            // This-turn object history (CR 608.2c): flags and the event log,
            // read for the same incarnation only.
            Some("enteredThisTurn") => permanent
                .flags
                .get("enteredThisTurn")
                .copied()
                .unwrap_or(false),
            Some(
                kind @ ("attackedThisTurn"
                | "blockedThisTurn"
                | "wasBlockedThisTurn"
                | "dealtDamageThisTurn"
                | "wasDealtDamageThisTurn"),
            ) => self.permanent_history_this_turn(permanent, kind),
            Some(kind) if combat_history::is_combat_history_kind(kind) => {
                self.permanent_history_this_turn(permanent, kind)
            }
            _ => matches_card_filter(
                object_predicate::DefinitionView::for_permanent(permanent),
                filter,
            ),
        }
    }

    /// The permanent-state matcher with the this-turn object history the
    /// card-level matcher cannot read (it has no event log).
    pub(in crate::engine) fn permanent_state_matches(
        &self,
        card: &CardInstance,
        filter: &Value,
    ) -> bool {
        match value_kind(filter) {
            Some("or") => filter["operands"].as_array().is_some_and(|operands| {
                operands
                    .iter()
                    .any(|operand| self.permanent_state_matches(card, operand))
            }),
            Some("and") => filter["operands"].as_array().is_some_and(|operands| {
                operands
                    .iter()
                    .all(|operand| self.permanent_state_matches(card, operand))
            }),
            Some("not") => !self.permanent_state_matches(card, &filter["operand"]),
            Some(
                kind @ ("attackedThisTurn"
                | "blockedThisTurn"
                | "wasBlockedThisTurn"
                | "dealtDamageThisTurn"
                | "wasDealtDamageThisTurn"),
            ) => self.permanent_history_this_turn(card, kind),
            Some(kind) if combat_history::is_combat_history_kind(kind) => {
                self.permanent_history_this_turn(card, kind)
            }
            Some(kind) if object_predicate_eval::combat_block_status_kind(kind) => {
                self.combat_block_status_matches(card, kind) == Some(true)
            }
            Some(kind) if object_predicate_eval::permanent_state_status_kind(kind) => {
                self.permanent_state_status_matches(card, kind) == Some(true)
            }
            // `a creature with power 7 or greater` (CR 208.1, 613.4): a
            // permanent's power or toughness is its current value, with
            // counters and other modifications; a noncreature permanent has
            // none (CR 208.3).
            Some("compare")
                if matches!(value_kind(&filter["left"]), Some("powerOf" | "toughnessOf"))
                    && value_kind(&filter["left"]["object"]) == Some("candidate")
                    && integer_value(&filter["right"]).is_some() =>
            {
                let Some(right) = integer_value(&filter["right"]) else {
                    return false;
                };
                if !self.permanent_is_creature(card) {
                    return false;
                }
                let left = if value_kind(&filter["left"]) == Some("powerOf") {
                    self.current_power(card)
                } else {
                    self.current_toughness(card)
                };
                object_predicate::compare_integers(left, filter["operator"].as_str(), right)
            }
            // `an Urza's Mine`, `each Locus`, `each Swamp you control` (CR
            // 305.6-305.7): the land types the permanent has now.
            Some("subtypeContains")
                if is_land(&card.definition)
                    && filter["value"].as_str().is_some_and(|subtype| {
                        subtypes::registered_subtype_class(subtype) == Some("land")
                    }) =>
            {
                filter["value"]
                    .as_str()
                    .is_some_and(|subtype| self.land_has_subtype(card, subtype, filter))
            }
            _ => matches_permanent_filter(card, filter),
        }
    }

    /// Whether a land has a land type once the unconditional static
    /// abilities that set or add land types applied (CR 613.1d). Read from
    /// the printed rules of the battlefield, so a condition that counts
    /// lands never waits for its own answer; a conditional type change is
    /// not seen here.
    fn land_has_subtype(&self, land: &CardInstance, subtype: &str, printed: &Value) -> bool {
        let writes_land_type = |modifier: &Value| {
            matches!(
                value_kind(modifier),
                Some("setLandSubtype" | "addSubtype" | "addAllBasicLandTypes")
            ) && modifier.get("condition").is_none()
        };
        let mut set = None;
        let mut added = false;
        for source in self
            .state
            .players
            .iter()
            .flat_map(|player| &player.battlefield)
            .filter(|source| !source.flags.get("phasedOut").copied().unwrap_or(false))
        {
            for rule in source.definition.printed_rules() {
                let Some(modifiers) = rule["modifiers"].as_array() else {
                    continue;
                };
                if rule.get("condition").is_some()
                    || !modifiers.iter().any(writes_land_type)
                    || !battlefield_static_rule_supported(rule)
                    || !self.rule_active_for_source(source, rule)
                    || self.land_static_abilities_replaced(source)
                {
                    continue;
                }
                for modifier in modifiers.iter().filter(|modifier| {
                    writes_land_type(modifier)
                        && Self::static_selector_matches(source, &modifier["objects"], land)
                }) {
                    let named = modifier["subtype"]
                        .as_str()
                        .is_some_and(|value| value.eq_ignore_ascii_case(subtype));
                    match value_kind(modifier) {
                        Some("setLandSubtype") => set = Some(named),
                        Some("addSubtype") => added |= named,
                        _ => {
                            added |= ["Plains", "Island", "Swamp", "Mountain", "Forest"]
                                .iter()
                                .any(|basic| basic.eq_ignore_ascii_case(subtype));
                        }
                    }
                }
            }
        }
        added || set.unwrap_or_else(|| matches_permanent_filter(land, printed))
    }

    /// Whether this incarnation of `permanent` has the this-turn fact `kind`.
    fn permanent_history_this_turn(&self, permanent: &CardInstance, kind: &str) -> bool {
        if let Some(combat) = self.permanent_history_this_combat(permanent, kind) {
            return combat;
        }
        let current = self.object_identity_value(&permanent.instance_id);
        let same_object = |detail: &Value| {
            detail
                .get("objectIdentity")
                .is_none_or(|identity| identity.is_null() || *identity == current)
        };
        self.state.events.iter().any(|event| {
            event.turn_number == self.state.turn_number
                && match kind {
                    "attackedThisTurn" => {
                        matches!(event.kind.as_str(), "attackerDeclared" | "declaredAttacker")
                            && event.card_instance_id.as_deref()
                                == Some(permanent.instance_id.as_str())
                            && same_object(&event.detail)
                    }
                    "blockedThisTurn" => {
                        event.kind == "blockerDeclared"
                            && event.card_instance_id.as_deref()
                                == Some(permanent.instance_id.as_str())
                            && same_object(&event.detail)
                    }
                    // CR 509.1h: a creature a blocker was declared for.
                    "wasBlockedThisTurn" => {
                        event.kind == "blockerDeclared"
                            && event.detail["attackerId"].as_str()
                                == Some(permanent.instance_id.as_str())
                            && event
                                .detail
                                .get("attackerIdentity")
                                .is_none_or(|identity| identity.is_null() || *identity == current)
                    }
                    "dealtDamageThisTurn" => {
                        event.kind == "damageDealt"
                            && event.detail["source"].as_str()
                                == Some(permanent.instance_id.as_str())
                            && event.detail["amount"]
                                .as_i64()
                                .is_some_and(|amount| amount > 0)
                    }
                    // A damage record names its damaged permanent as the
                    // event's card (`damage_execution.rs`).
                    _ => {
                        event.kind == "damageDealt"
                            && (event.card_instance_id.as_deref()
                                == Some(permanent.instance_id.as_str())
                                || event.detail["targetPermanentId"].as_str()
                                    == Some(permanent.instance_id.as_str()))
                            && event.detail["amount"]
                                .as_i64()
                                .is_some_and(|amount| amount > 0)
                    }
                }
        })
    }

    /// Whether a permanent is legendary by its own characteristics (CR
    /// 205.4b, 701.54c), unless a static ability removes the supertype
    /// (`NAME isn't legendary if it's a token`, CR 613.1d).
    pub(in crate::engine) fn permanent_is_legendary(&self, permanent: &CardInstance) -> bool {
        self.ring_bearer_level(permanent) >= 1
            || (permanent.definition.type_line.starts_with("Legendary ")
                && !self
                    .shared_battlefield_static_modifiers()
                    .iter()
                    .any(|(source, modifier)| {
                        value_kind(modifier) == Some("removeSupertype")
                            && modifier["supertype"].as_str() == Some("Legendary")
                            && Self::static_selector_matches(
                                source,
                                &modifier["objects"],
                                permanent,
                            )
                    }))
    }

    /// A continuous `addSupertype` modifier (CR 205.4) applying to this permanent.
    fn permanent_has_added_supertype(&self, permanent: &CardInstance, supertype: &str) -> bool {
        self.shared_battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some("addSupertype")
                    && modifier["supertype"]
                        .as_str()
                        .is_some_and(|value| value.eq_ignore_ascii_case(supertype))
                    && Self::static_selector_matches(source, &modifier["objects"], permanent)
            })
    }

    pub(in crate::engine) fn permanent_matches_target_filter(
        &self,
        permanent: &CardInstance,
        filter: &Value,
        controller_id: &str,
    ) -> bool {
        match value_kind(filter) {
            Some(kind) if object_relation_eval::is_relation_kind(kind) => self
                .eval_object_relation(
                    filter,
                    runtime_object_filter::ObjectFilterView::Permanent(permanent),
                ),
            Some("dealtDamageThisTurn") => self.state.events.iter().any(|event| {
                event.turn_number == self.state.turn_number
                    && event.kind == "damageDealt"
                    && event.detail["source"].as_str() == Some(permanent.instance_id.as_str())
                    && event.detail["amount"]
                        .as_i64()
                        .is_some_and(|amount| amount > 0)
            }),
            Some("wasDealtDamageThisTurn") => self.state.events.iter().any(|event| {
                event.turn_number == self.state.turn_number
                    && event.kind == "damageDealt"
                    && (event.card_instance_id.as_deref() == Some(permanent.instance_id.as_str())
                        || event.detail["targetPermanentId"].as_str()
                            == Some(permanent.instance_id.as_str()))
                    && event.detail["amount"]
                        .as_i64()
                        .is_some_and(|amount| amount > 0)
            }),
            Some("dealtDamageToPlayerThisTurn") => {
                self.permanent_dealt_damage_to_player_this_turn(permanent, filter, controller_id)
            }
            Some("dealtDamageToControllerThisTurn") => self.state.events.iter().any(|event| {
                event.turn_number == self.state.turn_number
                    && event.kind == "damageDealt"
                    && event.player_id.as_deref() == Some(controller_id)
                    && event.detail["source"].as_str() == Some(permanent.instance_id.as_str())
                    && event.detail["amount"]
                        .as_i64()
                        .is_some_and(|amount| amount > 0)
            }),
            Some("or") => filter["operands"].as_array().is_some_and(|operands| {
                operands.iter().any(|operand| {
                    self.permanent_matches_target_filter(permanent, operand, controller_id)
                })
            }),
            Some("and") => filter["operands"].as_array().is_some_and(|operands| {
                operands.iter().all(|operand| {
                    self.permanent_matches_target_filter(permanent, operand, controller_id)
                })
            }),
            Some("not") => {
                !self.permanent_matches_target_filter(permanent, &filter["operand"], controller_id)
            }
            _ => self.permanent_matches_effective_filter(permanent, filter),
        }
    }

    pub(in crate::engine) fn card_matches_target_filter(
        &self,
        card: &CardInstance,
        filter: &Value,
        decisions: &BTreeMap<String, Value>,
    ) -> bool {
        match value_kind(filter) {
            Some(kind) if object_event_history::is_card_history_kind(kind) => self
                .card_history_matches(&card.instance_id, kind)
                .unwrap_or(false),
            Some("enteredGraveyardThisTurn") => self.state.events.iter().any(|event| {
                event.turn_number == self.state.turn_number
                    && ((event.kind == "cardsEnteredGraveyard"
                        && event.detail["cardIds"].as_array().is_some_and(|card_ids| {
                            card_ids.iter().any(|instance_id| {
                                instance_id.as_str() == Some(card.instance_id.as_str())
                            })
                        }))
                        || (matches!(
                            event.kind.as_str(),
                            "cardMilled" | "cardDiscarded" | "permanentToGraveyard"
                        ) && event.card_instance_id.as_deref()
                            == Some(card.instance_id.as_str())))
            }),
            Some("or") => filter["operands"].as_array().is_some_and(|operands| {
                operands
                    .iter()
                    .any(|operand| self.card_matches_target_filter(card, operand, decisions))
            }),
            Some("and") => filter["operands"].as_array().is_some_and(|operands| {
                operands
                    .iter()
                    .all(|operand| self.card_matches_target_filter(card, operand, decisions))
            }),
            Some("not") => !self.card_matches_target_filter(card, &filter["operand"], decisions),
            _ => matches_card_filter_with_decisions(&card.definition, filter, decisions),
        }
    }

    pub(in crate::engine) fn permanent_is_creature(&self, permanent: &CardInstance) -> bool {
        self.permanent_has_card_type(permanent, "Creature")
    }

    /// The permanent's colors after every layer-5 effect: the colors set
    /// by its own markers or the static color effects, joined by the colors
    /// resolved `in addition to its other colors` effects add (CR 105.3).
    pub(in crate::engine) fn permanent_color_symbols(
        &self,
        permanent: &CardInstance,
    ) -> BTreeSet<String> {
        let mut colors = self.permanent_color_symbols_before_additions(permanent);
        colors.extend(effect_domains::marker_added_colors(&permanent.definition));
        // CR 105.3, 613.7: an `addColor` static adds its colours after every
        // colour-setting static applied before it in timestamp order.
        let statics = self.shared_battlefield_static_modifiers();
        let applies = |source: &CardInstance, modifier: &Value, kinds: &[&str]| {
            value_kind(modifier).is_some_and(|kind| kinds.contains(&kind))
                && Self::static_selector_matches(source, &modifier["objects"], permanent)
        };
        let after_last_set = statics
            .iter()
            .rposition(|(source, modifier)| {
                applies(
                    source,
                    modifier,
                    &["setAllColors", "setColor", "setStoredColor"],
                )
            })
            .map_or(0, |index| index + 1);
        for (source, modifier) in &statics[after_last_set..] {
            if applies(source, modifier, &["addColor"])
                && let Some(added) =
                    card_color_effects::static_color_symbols(source, &modifier["colors"])
            {
                colors.extend(added);
            }
        }
        colors
    }

    fn permanent_color_symbols_before_additions(
        &self,
        permanent: &CardInstance,
    ) -> BTreeSet<String> {
        if let Some(colors) = effect_domains::marker_colors(&permanent.definition) {
            return colors.into_iter().collect();
        }
        if let Some(colors) = self.state.rule_modifiers.iter().find_map(|modifier| {
            (value_kind(modifier) == Some("temporaryColors")
                && modifier["cardInstanceId"].as_str() == Some(permanent.instance_id.as_str())
                && modifier["expiresAfterTurn"].as_u64() == Some(u64::from(self.state.turn_number)))
            .then(|| modifier["colors"].as_array())
            .flatten()
        }) {
            return colors
                .iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect();
        }
        if self
            .shared_battlefield_static_modifiers()
            .iter()
            .any(|(source, modifier)| {
                value_kind(modifier) == Some("setAllColors")
                    && Self::static_selector_matches(source, &modifier["objects"], permanent)
            })
        {
            return ["W", "U", "B", "R", "G"]
                .into_iter()
                .map(ToOwned::to_owned)
                .collect();
        }
        if let Some((source, modifier)) =
            self.battlefield_static_modifiers()
                .into_iter()
                .find(|(source, modifier)| {
                    matches!(value_kind(modifier), Some("setColor" | "setStoredColor"))
                        && Self::static_selector_matches(source, &modifier["objects"], permanent)
                })
        {
            if value_kind(&modifier) == Some("setStoredColor") {
                let decision_id = modifier["decisionId"].as_str().unwrap_or("chosenColor");
                return stored_decision_value(&source.definition, decision_id)
                    .and_then(|color| {
                        let upper = color.to_ascii_uppercase();
                        matches!(upper.as_str(), "W" | "U" | "B" | "R" | "G")
                            .then_some(upper)
                            .or_else(|| color_name_to_symbol(color).map(ToOwned::to_owned))
                    })
                    .into_iter()
                    .collect();
            }
            return modifier["colors"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter_map(|color| {
                    let upper = color.to_ascii_uppercase();
                    matches!(upper.as_str(), "W" | "U" | "B" | "R" | "G")
                        .then_some(upper)
                        .or_else(|| color_name_to_symbol(color).map(ToOwned::to_owned))
                })
                .collect();
        }
        // Intrinsic characteristic-defining color precedes the explicit
        // layer-five color effects handled above, and layer-six ability loss.
        if permanent_printed_has_keyword(permanent, "devoid") {
            return BTreeSet::new();
        }
        card_color_symbols(&permanent.definition)
    }
}
