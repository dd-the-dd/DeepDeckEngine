//! Authentic static modifier sites, before Boolean condition filtering.
//! The old tuple adapter and checked mana reader share this sole collector.
use super::*;

#[derive(Clone, Debug)]
pub(super) struct BattlefieldStaticModifierSite {
    pub source: CardInstance,
    pub rule_index: usize,
    pub modifier_index: usize,
    pub modifier: Value,
    pub outer_rule_supported: bool,
    pub outer_condition: Option<Value>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GrantedManaStaticRole {
    Activation,
    Projection,
}

fn ordinary_granted_producer(modifier: &Value) -> bool {
    value_kind(modifier) == Some("grantActivatedAbility")
        && activated_rule_supported(&modifier["ability"])
        && rule_contains_kind(&modifier["ability"], "addMana")
}

fn potential_mana_grant(modifier: &Value, role: GrantedManaStaticRole) -> bool {
    value_kind(modifier) == Some("grantActivatedAbility")
        && (!activated_rule_supported(&modifier["ability"])
            || (role == GrantedManaStaticRole::Projection && ordinary_granted_producer(modifier)))
}
fn characteristic_producer(modifier: &Value) -> bool {
    matches!(
        value_kind(modifier),
        Some(
            "addCardType"
                | "setCardTypes"
                | "modifySubtypeSet"
                | "removeCardTypeWhile"
                | "addSubtype"
                | "setSubtypes"
                | "setLandSubtype"
                | "nonbasicLandsBecomeMountains"
                | "addAllBasicLandTypes"
        )
    )
}

/// Whether a static ability grants a mana ability, or an ordinary ability
/// that could produce mana (CR 106.7).
fn grants_mana(modifier: &Value) -> bool {
    value_kind(modifier) == Some("grantActivatedAbility")
        && (!activated_rule_supported(&modifier["ability"]) || ordinary_granted_producer(modifier))
}

/// Whether a filter reads only card types, subtypes, supertypes, names,
/// token status and counters.
pub(super) fn reads_only_named_traits(filter: &Value) -> bool {
    granted_mana_program::filter_reads(filter, &mut BTreeSet::new())
}

#[cfg(test)]
thread_local! {
    static BATTLEFIELD_SITE_SCANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many times this thread has collected the static modifier sites of
/// the whole battlefield.
#[cfg(test)]
pub(in crate::engine) fn battlefield_site_scans() -> usize {
    BATTLEFIELD_SITE_SCANS.with(std::cell::Cell::get)
}

impl GameEngine {
    pub(super) fn battlefield_static_modifier_sites(&self) -> Vec<BattlefieldStaticModifierSite> {
        // Read-only: its reads of the static modifiers share one collection.
        let _static_modifier_frame = statics::StaticModifierFrame::enter(self);
        #[cfg(test)]
        BATTLEFIELD_SITE_SCANS.with(|count| count.set(count.get() + 1));
        self.state
            .players
            .iter()
            .flat_map(|player| player.battlefield.iter())
            .filter(|source| !source.flags.get("phasedOut").copied().unwrap_or(false))
            .flat_map(|source| self.permanent_static_modifier_sites(source))
            .chain(self.card_zone_static_modifier_sites())
            .chain(self.command_zone_static_modifier_sites())
            .chain(self.effect_created_static_modifier_sites())
            .collect()
    }

    /// The sites of one battlefield permanent's printed static rules: the
    /// part of [`Self::battlefield_static_modifier_sites`] that `source`
    /// contributes. A reader of one object's own abilities (its
    /// characteristic-defining abilities) needs no other permanent's sites.
    pub(super) fn permanent_static_modifier_sites(
        &self,
        source: &CardInstance,
    ) -> Vec<BattlefieldStaticModifierSite> {
        source
            .definition
            .printed_rules()
            .iter()
            .enumerate()
            // Only a rule with modifiers has a site; reading whether
            // its source lost its abilities is a battlefield query.
            .filter(|(_, rule)| {
                rule["modifiers"].is_array()
                    // A rule that states another zone does nothing here
                    // (CR 113.6b).
                    && zone_of_function::static_zone_of_function(rule)
                        .is_none_or(|function| function.functions_in("battlefield"))
                    && self.rule_active_for_source(source, rule)
                    && (Self::is_resolved_characteristic_marker(rule)
                        || !self.land_static_abilities_replaced(source))
                    && rule["minimumClassLevel"].as_i64().is_none_or(|minimum| {
                        i64::from(source.counters.get("classLevel").copied().unwrap_or(1))
                            >= minimum
                    })
            })
            .flat_map(|(rule_index, rule)| {
                rule["modifiers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .enumerate()
                    .map(
                        move |(modifier_index, modifier)| BattlefieldStaticModifierSite {
                            source: source.clone(),
                            rule_index,
                            modifier_index,
                            modifier: modifier.clone(),
                            outer_rule_supported: battlefield_static_rule_supported(rule),
                            outer_condition: rule.get("condition").cloned(),
                        },
                    )
            })
            .collect()
    }

    /// CR 604.3: static abilities of cards in a graveyard, hand or exile
    /// that state that zone as their zone of function. They share the
    /// battlefield modifier vocabulary and activity checks.
    fn card_zone_static_modifier_sites(&self) -> Vec<BattlefieldStaticModifierSite> {
        let zones = self.state.players.iter().flat_map(|player| {
            [
                ("graveyard", &player.graveyard),
                ("hand", &player.hand),
                ("exile", &player.exile),
            ]
        });
        let mut sites = Vec::new();
        for (zone, cards) in zones {
            for source in cards {
                for (rule_index, rule) in source.definition.printed_rules().iter().enumerate() {
                    if !zone_of_function::static_zone_of_function(rule).is_some_and(|function| {
                        function.is_card_zone_outside_battlefield() && function.functions_in(zone)
                    }) || !Self::rule_metadata_active_for_source(source, rule)
                    {
                        continue;
                    }
                    for (modifier_index, modifier) in rule["modifiers"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .enumerate()
                    {
                        sites.push(BattlefieldStaticModifierSite {
                            source: source.clone(),
                            rule_index,
                            modifier_index,
                            modifier: modifier.clone(),
                            outer_rule_supported: zone_of_function::card_zone_static_rule_supported(
                                rule,
                            ),
                            outer_condition: rule.get("condition").cloned(),
                        });
                    }
                }
            }
        }
        sites
    }

    pub(super) fn static_modifier_site_is_active(
        &self,
        site: &BattlefieldStaticModifierSite,
    ) -> bool {
        site.outer_rule_supported
            && site.outer_condition.as_ref().is_none_or(|condition| {
                self.condition_value_with_source(
                    condition,
                    &site.source.controller,
                    &BTreeMap::new(),
                    Some(&site.source),
                )
            })
    }

    /// Whether a mana grant's own condition holds. The shared evaluator counts
    /// permanents by their printed card types; `as long as you control six or
    /// more lands` counts what each permanent is now (CR 613.1d, 611.3a).
    fn granted_mana_condition_holds(&self, condition: &Value, source: &CardInstance) -> bool {
        let counted = |filter: &Value, exclude_source: bool| {
            self.state
                .players
                .iter()
                .flat_map(|player| &player.battlefield)
                .filter(|permanent| {
                    permanent.controller == source.controller
                        && !permanent.flags.get("phasedOut").copied().unwrap_or(false)
                        && !(exclude_source && permanent.instance_id == source.instance_id)
                        && self.permanent_matches_effective_filter(permanent, filter)
                })
                .count()
        };
        let only = |value: &Value, keys: &[&str]| {
            value
                .as_object()
                .is_some_and(|fields| fields.keys().all(|key| keys.contains(&key.as_str())))
        };
        let operands = || condition["operands"].as_array();
        match value_kind(condition) {
            Some("and") => operands().is_some_and(|operands| {
                operands
                    .iter()
                    .all(|operand| self.granted_mana_condition_holds(operand, source))
            }),
            Some("or") => operands().is_some_and(|operands| {
                operands
                    .iter()
                    .any(|operand| self.granted_mana_condition_holds(operand, source))
            }),
            Some("not") => !self.granted_mana_condition_holds(&condition["operand"], source),
            Some("controlsPermanent")
                if only(condition, &["kind", "where", "excludeSource"])
                    && reads_only_named_traits(&condition["where"]) =>
            {
                counted(
                    &condition["where"],
                    condition["excludeSource"].as_bool() == Some(true),
                ) > 0
            }
            Some("compare")
                if value_kind(&condition["left"]) == Some("countPermanents")
                    && only(
                        &condition["left"],
                        &["kind", "where", "player", "excludeSource"],
                    )
                    && value_kind(&condition["left"]["player"]) == Some("controllerOf")
                    && value_kind(&condition["left"]["player"]["object"]) == Some("self")
                    && reads_only_named_traits(&condition["left"]["where"])
                    && integer_value(&condition["right"]).is_some() =>
            {
                let count = counted(
                    &condition["left"]["where"],
                    condition["left"]["excludeSource"].as_bool() == Some(true),
                );
                integer_value(&condition["right"])
                    .zip(i32::try_from(count).ok())
                    .is_some_and(|(right, count)| {
                        object_predicate::compare_integers(
                            count,
                            condition["operator"].as_str(),
                            right,
                        )
                    })
            }
            _ => self.condition_value_with_source(
                condition,
                &source.controller,
                &BTreeMap::new(),
                Some(source),
            ),
        }
    }

    /// Whether a site applies, for a reader of the granted mana abilities.
    fn granted_mana_site_is_active(&self, site: &BattlefieldStaticModifierSite) -> bool {
        match &site.outer_condition {
            Some(condition) if site.outer_rule_supported && grants_mana(&site.modifier) => {
                self.granted_mana_condition_holds(condition, &site.source)
            }
            _ => self.static_modifier_site_is_active(site),
        }
    }

    /// The conditions of the relevant sites are evaluated, never refused: a
    /// supported condition has one answer now (CR 604.1), whether it reads a
    /// turn, a counter or what other permanents are. A type-changing static
    /// ability is read with the answer every other reader of types has.
    fn validate_granted_mana_sites(
        &self,
        sites: &[BattlefieldStaticModifierSite],
        role: GrantedManaStaticRole,
    ) -> Result<(), EngineError> {
        // Inspect raw relevant sites BEFORE a condition that does not hold can
        // hide a grant or a characteristic producer the engine cannot read.
        if !sites
            .iter()
            .any(|site| potential_mana_grant(&site.modifier, role))
        {
            return Ok(());
        }
        for site in sites.iter().filter(|site| {
            potential_mana_grant(&site.modifier, role) || characteristic_producer(&site.modifier)
        }) {
            if !site.outer_rule_supported {
                return Err(EngineError::new(
                    "unsupported granted mana static producer envelope",
                ));
            }
            // CR106.7 concerns any ability that could resolve to produce mana,
            // not only mana abilities. Direct discovery must keep ordinary
            // targeted abilities separate, but projection cannot erase them.
            // Only an outer condition that does not hold is a real absence.
            if role == GrantedManaStaticRole::Projection
                && ordinary_granted_producer(&site.modifier)
                && self.granted_mana_site_is_active(site)
            {
                return Err(EngineError::new(
                    "unsupported granted mana counterfactual ordinary activated producer",
                ));
            }
        }
        Ok(())
    }

    pub(super) fn validate_granted_mana_static_context(&self) -> Result<(), EngineError> {
        self.validate_granted_mana_sites(
            &self.battlefield_static_modifier_sites(),
            GrantedManaStaticRole::Activation,
        )
    }

    pub(super) fn validate_granted_mana_projection_static_context(
        &self,
    ) -> Result<(), EngineError> {
        self.validate_granted_mana_sites(
            &self.battlefield_static_modifier_sites(),
            GrantedManaStaticRole::Projection,
        )
    }

    pub(super) fn checked_granted_mana_static_modifier_sites(
        &self,
    ) -> Result<Vec<BattlefieldStaticModifierSite>, EngineError> {
        let sites = self.battlefield_static_modifier_sites();
        self.validate_granted_mana_sites(&sites, GrantedManaStaticRole::Activation)?;
        Ok(sites
            .into_iter()
            .filter(|site| self.granted_mana_site_is_active(site))
            .collect())
    }
}

#[cfg(test)]
#[path = "static_condition_recursion_tests.rs"]
mod static_condition_recursion_tests;
