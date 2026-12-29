//! Target legality and target/selection candidates.

use super::*;

impl GameEngine {
    pub(super) fn target_selection_satisfies_constraint(
        &self,
        selection: &[TargetRef],
        constraint: &Value,
        assignment: &CastingDeclaration,
    ) -> bool {
        match value_kind(constraint) {
            Some("allOf") => constraint["constraints"].as_array().is_some_and(|all| {
                all.iter().all(|one| {
                    self.target_selection_satisfies_constraint(selection, one, assignment)
                })
            }),
            Some("distinctValues" | "totalAtMost" | "sharedValue" | "equalValues") => {
                self.target_selection_satisfies_set_constraint(selection, constraint)
            }
            Some("sameZoneOwner") => {
                let Some(zone_name) = constraint["zone"].as_str() else {
                    return false;
                };
                let mut owner = None;
                selection.iter().all(|target| {
                    let TargetRef::Card { instance_id } = target else {
                        return false;
                    };
                    let Some(candidate_owner) = self.card_zone_owner_id(instance_id, zone_name)
                    else {
                        return false;
                    };
                    owner.is_none_or(|owner| owner == candidate_owner) && {
                        owner = Some(candidate_owner);
                        true
                    }
                })
            }
            Some("zoneOwnerMatchesTargetController") => {
                let Some(zone_name) = constraint["zone"].as_str() else {
                    return false;
                };
                let Some(target_id) = constraint["targetId"].as_str() else {
                    return false;
                };
                let Some(target) = assignment.targets.get(target_id) else {
                    return false;
                };
                let target_controller = match target {
                    TargetRef::Player { player_id } => Some(player_id.as_str()),
                    TargetRef::Permanent { instance_id } => self
                        .permanent_position(instance_id)
                        .map(|(player_index, card_index)| {
                            self.state.players[player_index].battlefield[card_index]
                                .controller
                                .as_str()
                        }),
                    TargetRef::Card { instance_id } => self
                        .card_outside_battlefield(instance_id)
                        .map(|card| card.owner.as_str()),
                    TargetRef::StackObject { stack_id } => self
                        .state
                        .stack
                        .iter()
                        .find(|object| object.id == *stack_id)
                        .map(|object| object.controller.as_str()),
                };
                target_controller.is_some_and(|target_controller| {
                    selection.iter().all(|target| {
                        let TargetRef::Card { instance_id } = target else {
                            return false;
                        };
                        self.card_zone_owner_id(instance_id, zone_name) == Some(target_controller)
                    })
                })
            }
            Some("targetControllerMatchesTargetPlayer") => {
                let Some(target_id) = constraint["targetId"].as_str() else {
                    return false;
                };
                let Some(TargetRef::Player { player_id }) = assignment.targets.get(target_id)
                else {
                    return false;
                };
                selection.iter().all(|target| {
                    let TargetRef::Permanent { instance_id } = target else {
                        return false;
                    };
                    self.permanent_position(instance_id).is_some_and(
                        |(player_index, card_index)| {
                            self.state.players[player_index].battlefield[card_index].controller
                                == *player_id
                        },
                    )
                })
            }
            Some(object_set_constraints::SAME_PERMANENT_CONTROLLER) => {
                self.selection_has_same_permanent_controller(selection)
            }
            Some("distinctPermanentControllers") => {
                let mut controllers = BTreeSet::new();
                selection.iter().all(|target| {
                    let TargetRef::Permanent { instance_id } = target else {
                        return false;
                    };
                    self.permanent_position(instance_id).is_some_and(
                        |(player_index, card_index)| {
                            controllers.insert(
                                self.state.players[player_index].battlefield[card_index]
                                    .controller
                                    .clone(),
                            )
                        },
                    )
                })
            }
            Some("distinctCardNames") => {
                let mut names = BTreeSet::new();
                selection.iter().all(|target| {
                    let definition = match target {
                        TargetRef::Permanent { instance_id } => self
                            .permanent_position(instance_id)
                            .map(|(player_index, card_index)| {
                                &self.state.players[player_index].battlefield[card_index].definition
                            }),
                        TargetRef::Card { instance_id } => self
                            .card_outside_battlefield(instance_id)
                            .map(|card| &card.definition),
                        TargetRef::StackObject { stack_id } => self
                            .state
                            .stack
                            .iter()
                            .find(|object| object.id == *stack_id)
                            .map(|object| &object.card.definition),
                        TargetRef::Player { .. } => None,
                    };
                    definition.is_some_and(|definition| {
                        names.insert(definition.name.to_ascii_lowercase())
                    })
                })
            }
            Some("shareCardType") => {
                if selection.len() != 2 {
                    return false;
                }
                let permanents = selection
                    .iter()
                    .map(|target| {
                        let TargetRef::Permanent { instance_id } = target else {
                            return None;
                        };
                        self.permanent_position(instance_id)
                            .map(|(player_index, card_index)| {
                                &self.state.players[player_index].battlefield[card_index]
                            })
                    })
                    .collect::<Option<Vec<_>>>();
                let Some(permanents) = permanents else {
                    return false;
                };
                [
                    "Artifact",
                    "Battle",
                    "Creature",
                    "Enchantment",
                    "Land",
                    "Planeswalker",
                ]
                .into_iter()
                .any(|card_type| {
                    permanents
                        .iter()
                        .all(|permanent| self.permanent_has_card_type(permanent, card_type))
                })
            }
            _ => false,
        }
    }

    pub(super) fn target_exists(&self, target: &TargetRef) -> bool {
        match target {
            TargetRef::Player { player_id } => self
                .state
                .players
                .iter()
                .any(|player| player.id == *player_id && !player.has_lost),
            TargetRef::Permanent { instance_id } => self.permanent_position(instance_id).is_some(),
            TargetRef::Card { instance_id } => self.card_outside_battlefield(instance_id).is_some(),
            TargetRef::StackObject { stack_id } => {
                self.state.stack.iter().any(|object| object.id == *stack_id)
            }
        }
    }

    pub(super) fn permanent_is_legal_target_for_source(
        &self,
        permanent: &CardInstance,
        targeting_controller: &str,
        source: &CardDefinition,
    ) -> bool {
        self.permanent_is_legal_target_for_source_of_kind(
            permanent,
            targeting_controller,
            source,
            ProtectionSourceDomain::Permanent,
        )
    }

    /// `source_kind`: whether the targeting object is a spell or the
    /// ability of a permanent (CR 702.16b).
    pub(super) fn permanent_is_legal_target_for_source_of_kind(
        &self,
        permanent: &CardInstance,
        targeting_controller: &str,
        source: &CardDefinition,
        source_kind: ProtectionSourceDomain,
    ) -> bool {
        !permanent.flags.get("phasedOut").copied().unwrap_or(false)
            && !self.permanent_has_effective_keyword(permanent, "shroud")
            && !self.permanent_is_protected_from_source(permanent, source, source_kind)
            && !self.permanent_is_protected_from_player(permanent, targeting_controller)
            && (permanent.controller == targeting_controller
                || (!self.permanent_has_effective_keyword(permanent, "protectionFromOpponents")
                    // CR 702.11d, 609.4: hexproof and every `hexproof from`
                    // are ignored together.
                    && (self.hexproof_is_ignored_for(permanent, targeting_controller)
                        || (!self.permanent_has_effective_keyword(permanent, "hexproof")
                            && !self
                                .permanent_has_hexproof_from_own_colors_against(permanent, source)
                            && !self
                                .temporary_hexproof_from_card_for_permanent(permanent, source)))))
    }

    pub(super) fn target_is_legal_for_stack_object(
        &self,
        target_id: &str,
        target: &TargetRef,
        stack_object: &StackObject,
    ) -> bool {
        if !self.target_incarnation_is_current(stack_object, target_id, target) {
            return false;
        }
        if self
            .declared_stack_target_candidates(stack_object, target_id)
            .is_some_and(|candidates| !candidates.contains(target))
        {
            return false;
        }
        // CR 303.4a, 608.2b: an Aura spell's target must still satisfy the
        // enchant restriction on resolution, or the spell does not resolve.
        if target_id == "enchantTarget"
            && stack_object_is_spell(stack_object)
            && let Some(enchant_ability) = enchant_ability_of(&stack_object.card.definition)
            && (enchant_ability.get("where").is_some() || enchant_ability.get("players").is_some())
            && self
                .target_candidates(
                    &stack_object.controller,
                    &enchant_candidates_shape(enchant_ability),
                )
                .is_none_or(|candidates| !candidates.contains(target))
        {
            return false;
        }
        match target {
            TargetRef::Permanent { instance_id } => self
                .permanent_position(instance_id)
                .is_some_and(|(player_index, card_index)| {
                    let permanent = &self.state.players[player_index].battlefield[card_index];
                    self.permanent_is_legal_target_for_source_of_kind(
                        permanent,
                        &stack_object.controller,
                        &stack_object.card.definition,
                        if stack_object_is_spell(stack_object) {
                            ProtectionSourceDomain::Spell
                        } else {
                            ProtectionSourceDomain::Permanent
                        },
                    ) && !self.static_targeting_prohibited(
                        permanent,
                        &stack_object.controller,
                        &stack_object.card.definition,
                        stack_object_is_spell(stack_object),
                    )
                }),
            TargetRef::Player { player_id } => {
                self.target_exists(target)
                    && !self.player_has_battlefield_static_modifier(player_id, "playerShroud")
                    && (player_id == &stack_object.controller
                        || (!self
                            .player_has_battlefield_static_modifier(player_id, "playerHexproof")
                            && !self.temporary_hexproof_from_card_for_player(
                                player_id,
                                &stack_object.card.definition,
                            )))
            }
            TargetRef::Card { instance_id } => {
                self.target_exists(target)
                    && !self.card_targeting_prohibited(instance_id, &stack_object.controller)
            }
            TargetRef::StackObject { .. } => self.target_exists(target),
        }
    }

    pub(super) fn target_candidates(
        &self,
        controller_id: &str,
        candidates: &Value,
    ) -> Option<Vec<TargetRef>> {
        self.target_candidates_with_decisions(controller_id, candidates, &BTreeMap::new())
    }

    pub(super) fn target_candidates_with_decisions(
        &self,
        controller_id: &str,
        candidates: &Value,
        committed_decisions: &BTreeMap<String, Value>,
    ) -> Option<Vec<TargetRef>> {
        self.selection_candidates_with_decisions(
            controller_id,
            candidates,
            committed_decisions,
            true,
        )
    }

    pub(super) fn selection_candidates_with_decisions(
        &self,
        controller_id: &str,
        candidates: &Value,
        committed_decisions: &BTreeMap<String, Value>,
        respect_targeting_restrictions: bool,
    ) -> Option<Vec<TargetRef>> {
        let stored_decisions = self
            .state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|source| source.controller == controller_id)
            .flat_map(|source| source.definition.printed_rules().iter())
            .filter(|rule| value_kind(rule) == Some("storedDecisionValue"))
            .filter_map(|rule| {
                Some((
                    rule["decisionId"].as_str()?.to_string(),
                    rule["value"].clone(),
                ))
            })
            .chain(
                committed_decisions
                    .iter()
                    .map(|(decision_id, value)| (decision_id.clone(), value.clone())),
            )
            .collect::<BTreeMap<_, _>>();
        self.selection_candidates_in_context(
            controller_id,
            candidates,
            &stored_decisions,
            respect_targeting_restrictions,
        )
    }

    pub(super) fn selection_candidates_in_context(
        &self,
        controller_id: &str,
        candidates: &Value,
        stored_decisions: &BTreeMap<String, Value>,
        respect_targeting_restrictions: bool,
    ) -> Option<Vec<TargetRef>> {
        let candidates = self.bind_declared_target_controllers(
            self.bind_candidate_amounts(candidates, controller_id),
            stored_decisions,
        )?;
        let candidates = self.split_by_candidate_controller(candidates, controller_id);
        let candidates: &Value = &candidates;
        // The permanents a decision-free slot admits depend only on the
        // state, the controller and the bound slot: one legal-priority
        // frame reads them once for all of a spell's declarations.
        let key = (value_kind(candidates) == Some("permanents")
            && !permanent_filter_reads_decisions(&candidates["where"]))
        .then(|| {
            TargetCandidateFrame::key(
                self,
                controller_id,
                candidates,
                respect_targeting_restrictions,
            )
        })
        .flatten();
        if let Some(key) = &key
            && let Some(cached) = TargetCandidateFrame::get(key)
        {
            return cached;
        }
        let selected = self.uncached_selection_candidates(
            controller_id,
            candidates,
            stored_decisions,
            respect_targeting_restrictions,
        );
        if let Some(key) = key {
            TargetCandidateFrame::insert(self, key, selected.clone());
        }
        selected
    }

    fn uncached_selection_candidates(
        &self,
        controller_id: &str,
        candidates: &Value,
        stored_decisions: &BTreeMap<String, Value>,
        respect_targeting_restrictions: bool,
    ) -> Option<Vec<TargetRef>> {
        let can_select_permanent = |card: &CardInstance| {
            !card.flags.get("phasedOut").copied().unwrap_or(false)
                && (!respect_targeting_restrictions
                    || (!self.permanent_has_keyword(card, "shroud")
                        && (card.controller == controller_id
                            || !self.permanent_has_keyword(card, "hexproof")
                            || self.hexproof_is_ignored_for(card, controller_id))))
        };
        match value_kind(candidates) {
            Some("players") => {
                let opponents_only = value_kind(&candidates["where"]) == Some("isOpponentOf");
                Some(
                    self.state
                        .players
                        .iter()
                        .filter(|player| {
                            !player.has_lost && (!opponents_only || player.id != controller_id)
                        })
                        .filter(|player| {
                            self.player_target_candidate_admitted(
                                candidates,
                                &player.id,
                                controller_id,
                                stored_decisions,
                            )
                        })
                        .filter(|player| {
                            if !respect_targeting_restrictions {
                                return true;
                            }
                            !self.player_has_battlefield_static_modifier(&player.id, "playerShroud")
                                && !(player.id != controller_id
                                    && self.player_has_battlefield_static_modifier(
                                        &player.id,
                                        "playerHexproof",
                                    ))
                                && !self.state.rule_modifiers.iter().any(|modifier| {
                                    value_kind(modifier) == Some("protectionFromEverything")
                                        && modifier["playerId"].as_str() == Some(player.id.as_str())
                                })
                                && !(player.id != controller_id
                                    && self.state.rule_modifiers.iter().any(|modifier| {
                                        value_kind(modifier) == Some("playerHexproof")
                                            && modifier["playerId"].as_str()
                                                == Some(player.id.as_str())
                                    }))
                        })
                        .map(|player| TargetRef::Player {
                            player_id: player.id.clone(),
                        })
                        .collect(),
                )
            }
            Some("permanents") => Some(
                self.state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost)
                    .flat_map(|player| player.battlefield.iter())
                    .filter(|card| {
                        ((respect_targeting_restrictions
                            && candidates["ignoreTargetingRestrictions"].as_bool() == Some(true))
                            || can_select_permanent(card))
                            && !(candidates["excludeSource"].as_bool().unwrap_or(false)
                                && card.instance_id
                                    == candidates["sourceInstanceId"].as_str().unwrap_or_default())
                            && card.instance_id
                                != candidates["excludeInstanceId"].as_str().unwrap_or_default()
                            && target_legality::candidate_controller_matches(
                                candidates,
                                &card.controller,
                                controller_id,
                            )
                            && match candidates["ownership"].as_str() {
                                Some("owned") => card.owner == controller_id,
                                Some("notOwned") => card.owner != controller_id,
                                _ => true,
                            }
                            && self.permanent_matches_target_filter_with_decisions(
                                card,
                                &candidates["where"],
                                controller_id,
                                stored_decisions,
                            )
                            && (!candidates["uniqueNameAmongController"]
                                .as_bool()
                                .unwrap_or(false)
                                || self
                                    .state
                                    .players
                                    .iter()
                                    .flat_map(|player| player.battlefield.iter())
                                    .filter(|permanent| permanent.controller == card.controller)
                                    .filter(|permanent| {
                                        permanent
                                            .definition
                                            .name
                                            .eq_ignore_ascii_case(&card.definition.name)
                                    })
                                    .count()
                                    == 1)
                    })
                    .map(|card| TargetRef::Permanent {
                        instance_id: card.instance_id.clone(),
                    })
                    .collect(),
            ),
            Some("cards") => {
                if value_kind(&candidates["zone"]) == Some("anyGraveyard") {
                    return Some(
                        self.state
                            .players
                            .iter()
                            .flat_map(|player| player.graveyard.iter())
                            .filter(|card| match value_kind(&candidates["owner"]) {
                                Some("controllerOf") => card.owner == controller_id,
                                Some("opponentsOf") => card.owner != controller_id,
                                _ => true,
                            })
                            .filter(|card| {
                                self.card_matches_target_filter(
                                    card,
                                    &candidates["where"],
                                    &stored_decisions,
                                )
                            })
                            .filter(|card| {
                                !respect_targeting_restrictions
                                    || !self
                                        .card_targeting_prohibited(&card.instance_id, controller_id)
                            })
                            .map(|card| TargetRef::Card {
                                instance_id: card.instance_id.clone(),
                            })
                            .collect(),
                    );
                }
                let player_id = candidates["resolvedZonePlayerId"]
                    .as_str()
                    .unwrap_or(controller_id);
                let player_index = self.player_index(player_id).ok()?;
                let zone = match value_kind(&candidates["zone"]) {
                    Some("graveyard") => &self.state.players[player_index].graveyard,
                    Some("exile") => &self.state.players[player_index].exile,
                    Some("hand") => &self.state.players[player_index].hand,
                    _ => return None,
                };
                Some(
                    zone.iter()
                        // `another … card`: the contextualized source is not a candidate.
                        .filter(|card| {
                            !(candidates["excludeSource"].as_bool() == Some(true)
                                && candidates["sourceInstanceId"].as_str()
                                    == Some(card.instance_id.as_str()))
                        })
                        .filter(|card| {
                            self.card_matches_target_filter(
                                card,
                                &candidates["where"],
                                &stored_decisions,
                            )
                        })
                        .filter(|card| {
                            !respect_targeting_restrictions
                                || !self.card_targeting_prohibited(&card.instance_id, controller_id)
                        })
                        .filter(|card| {
                            !candidates["sameNameAsControlledLegendary"]
                                .as_bool()
                                .unwrap_or(false)
                                || self.state.players.iter().any(|player| {
                                    player.battlefield.iter().any(|permanent| {
                                        permanent.controller == controller_id
                                            && has_card_type(&permanent.definition, "Legendary")
                                            && permanent
                                                .definition
                                                .name
                                                .eq_ignore_ascii_case(&card.definition.name)
                                    })
                                })
                        })
                        .map(|card| TargetRef::Card {
                            instance_id: card.instance_id.clone(),
                        })
                        .collect(),
                )
            }
            Some("anyTarget") => {
                let mut targets = self
                    .state
                    .players
                    .iter()
                    .filter(|player| !player.has_lost)
                    .map(|player| TargetRef::Player {
                        player_id: player.id.clone(),
                    })
                    .collect::<Vec<_>>();
                targets.extend(
                    self.state
                        .players
                        .iter()
                        .filter(|player| !player.has_lost)
                        .flat_map(|player| player.battlefield.iter())
                        .filter(|card| {
                            can_select_permanent(card)
                                && ["creature", "planeswalker", "battle"]
                                    .iter()
                                    .any(|card_type| has_card_type(&card.definition, card_type))
                        })
                        .map(|card| TargetRef::Permanent {
                            instance_id: card.instance_id.clone(),
                        }),
                );
                Some(targets)
            }
            Some("spells" | "stackObjects") => {
                let include_abilities = candidates["includeAbilities"].as_bool().unwrap_or(false);
                let single_target = candidates["singleTarget"].as_bool().unwrap_or(false);
                Some(
                    self.state
                        .stack
                        .iter()
                        .filter(|object| include_abilities || stack_object_is_spell(object))
                        .filter(|object| {
                            target_legality::candidate_controller_matches(
                                candidates,
                                &object.controller,
                                controller_id,
                            )
                        })
                        .filter(|object| !single_target || object.targets.len() == 1)
                        .filter(|object| {
                            candidates["targetingControllerOrPermanent"].as_bool() != Some(true)
                                || object.targets.values().any(|target| match target {
                                    TargetRef::Player { player_id } => player_id == controller_id,
                                    TargetRef::Permanent { instance_id } => self
                                        .permanent_position(instance_id)
                                        .is_some_and(|(player_index, card_index)| {
                                            self.state.players[player_index].battlefield[card_index]
                                                .controller
                                                == controller_id
                                        }),
                                    _ => false,
                                })
                        })
                        .filter(|object| {
                            candidates
                                .get("targetingControlledPermanentWhere")
                                .is_none_or(|where_filter| {
                                    object.targets.values().any(|target| match target {
                                        TargetRef::Permanent { instance_id } => self
                                            .permanent_position(instance_id)
                                            .is_some_and(|(player_index, card_index)| {
                                                let permanent = &self.state.players[player_index]
                                                    .battlefield[card_index];
                                                permanent.controller == controller_id
                                                    && self.permanent_matches_target_filter(
                                                        permanent,
                                                        where_filter,
                                                        controller_id,
                                                    )
                                            }),
                                        _ => false,
                                    })
                                })
                        })
                        .filter(|object| {
                            candidates.get("where").is_none_or(|filter| {
                                self.spell_candidate_matches_with_decisions(
                                    object,
                                    filter,
                                    controller_id,
                                    stored_decisions,
                                )
                            })
                        })
                        .map(|object| TargetRef::StackObject {
                            stack_id: object.id.clone(),
                        })
                        .collect(),
                )
            }
            Some("stackItems") => Some(
                self.state
                    .stack
                    .iter()
                    .filter(|object| {
                        target_legality::candidate_controller_matches(
                            candidates,
                            &object.controller,
                            controller_id,
                        )
                    })
                    .filter(|object| {
                        self.stack_item_candidate_matches(
                            object,
                            &candidates["where"],
                            controller_id,
                        )
                    })
                    .filter(|object| {
                        candidates["singleTarget"] != true || object.targets.len() == 1
                    })
                    .map(|object| TargetRef::StackObject {
                        stack_id: object.id.clone(),
                    })
                    .collect(),
            ),
            Some("union") => {
                let mut targets = Vec::new();
                for set in candidates["sets"].as_array()? {
                    for target in self.selection_candidates_in_context(
                        controller_id,
                        set,
                        stored_decisions,
                        respect_targeting_restrictions,
                    )? {
                        if !targets.contains(&target) {
                            targets.push(target);
                        }
                    }
                }
                Some(targets)
            }
            _ => None,
        }
    }
}

/// Whether a `permanents` slot's filter reads committed decisions: the
/// nodes `permanent_matches_target_filter_with_decisions` reads them for
/// (a decision or cast-X threshold, a mana-value parity or chosen creature
/// type), under any `and`, `or` or `not`. Every other node is read without
/// the decisions.
fn permanent_filter_reads_decisions(filter: &Value) -> bool {
    match value_kind(filter) {
        Some("and" | "or") => filter["operands"]
            .as_array()
            .is_none_or(|operands| operands.iter().any(permanent_filter_reads_decisions)),
        Some("not") => permanent_filter_reads_decisions(&filter["operand"]),
        Some("compare" | "manaValueParity" | "chosenCreatureType") => true,
        _ => false,
    }
}

/// A decision-free slot's key: controller, bound slot and whether
/// targeting restrictions apply.
type TargetCandidateKey = (String, String, bool);

thread_local! {
    /// The decision-free `permanents` candidates read during one
    /// legal-priority computation, with the address of the engine read.
    static TARGET_CANDIDATE_FRAME: std::cell::RefCell<
        Option<(usize, BTreeMap<TargetCandidateKey, Option<Vec<TargetRef>>>)>,
    > = const { std::cell::RefCell::new(None) };
}

/// Shares decision-free target candidates across one legal-priority
/// computation, as `cost_query::SourceNumericFrame` shares cost leaves: the
/// computation borrows its engine immutably for the guard's whole life, so
/// the state at that address cannot change, and engines cloned meanwhile
/// (projected worlds) have other addresses and read nothing from it. A
/// modal spell (Eldrazi Confluence: choose three, modes may repeat) asks
/// for the same slot's candidates once per partial declaration.
pub(super) struct TargetCandidateFrame {
    installed: bool,
}

impl TargetCandidateFrame {
    pub(super) fn enter(engine: &GameEngine) -> Self {
        let address = std::ptr::from_ref(engine) as usize;
        let installed = TARGET_CANDIDATE_FRAME.with(|frame| {
            let mut frame = frame.borrow_mut();
            let free = frame.is_none();
            if free {
                *frame = Some((address, BTreeMap::new()));
            }
            free
        });
        Self { installed }
    }

    /// The key of a read by `engine`, when the frame is its own.
    fn key(
        engine: &GameEngine,
        controller_id: &str,
        candidates: &Value,
        respect_targeting_restrictions: bool,
    ) -> Option<TargetCandidateKey> {
        let address = std::ptr::from_ref(engine) as usize;
        TARGET_CANDIDATE_FRAME
            .with(|frame| {
                frame
                    .borrow()
                    .as_ref()
                    .is_some_and(|(owner, _)| *owner == address)
            })
            .then(|| {
                (
                    controller_id.to_string(),
                    candidates.to_string(),
                    respect_targeting_restrictions,
                )
            })
    }

    fn get(key: &TargetCandidateKey) -> Option<Option<Vec<TargetRef>>> {
        TARGET_CANDIDATE_FRAME.with(|frame| {
            frame
                .borrow()
                .as_ref()
                .and_then(|(_, values)| values.get(key).cloned())
        })
    }

    fn insert(engine: &GameEngine, key: TargetCandidateKey, value: Option<Vec<TargetRef>>) {
        let address = std::ptr::from_ref(engine) as usize;
        TARGET_CANDIDATE_FRAME.with(|frame| {
            if let Some((owner, values)) = frame.borrow_mut().as_mut()
                && *owner == address
            {
                values.insert(key, value);
            }
        });
    }
}

impl Drop for TargetCandidateFrame {
    fn drop(&mut self) {
        if self.installed {
            TARGET_CANDIDATE_FRAME.with(|frame| *frame.borrow_mut() = None);
        }
    }
}
