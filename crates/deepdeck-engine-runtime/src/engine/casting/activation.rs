//! Activation restrictions and activated-ability cost modifiers.

use super::super::*;

impl GameEngine {
    /// A stored-name source filter keeps its decision lookup; every other
    /// source filter is a characteristic query over the effective permanent
    /// (an animated land is a creature, CR 613.1d).
    pub(in crate::engine) fn activation_source_filter_matches(
        &self,
        source: &CardInstance,
        permanent: &CardInstance,
        filter: &Value,
    ) -> bool {
        if value_kind(filter) == Some("nameEquals")
            && value_kind(&filter["value"]) == Some("storedDecision")
        {
            return Self::static_card_filter_matches(source, &permanent.definition, filter);
        }
        self.permanent_matches_effective_filter(permanent, filter)
    }

    pub(in crate::engine) fn activation_prohibited(
        &self,
        permanent: &CardInstance,
        is_mana_ability: bool,
    ) -> bool {
        // CR 701.35a: a detained permanent's activated abilities, mana
        // abilities included, can't be activated.
        self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("temporaryActivationProhibition")
                && modifier["cardInstanceId"].as_str() == Some(permanent.instance_id.as_str())
        }) || (!is_mana_ability
            && matches!(
                self.state.step,
                GameStep::BeginningOfCombat
                    | GameStep::DeclareAttackers
                    | GameStep::DeclareBlockers
                    | GameStep::CombatDamage
            )
            && self
                .shared_battlefield_static_modifiers()
                .iter()
                .any(|(_, modifier)| {
                    value_kind(modifier) == Some("combatNonmanaActionsProhibited")
                }))
            || self
                .state
                .players
                .iter()
                .flat_map(|player| player.battlefield.iter())
                // Static abilities come only from the printed layer (rule
                // grants add triggered and activated rules): a source that
                // prints no prohibition needs no effective-layer query.
                .filter(|source| {
                    source
                        .definition
                        .printed_rules()
                        .iter()
                        .any(|rule| rule_contains_kind(rule, "prohibitActivation"))
                })
                .any(|source| {
                    self.effective_rules(&source).iter().any(|rule| {
                        battlefield_static_rule_supported(rule)
                            && rule["modifiers"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .any(|modifier| {
                                    value_kind(modifier) == Some("prohibitActivation")
                                        && self.static_activation_prohibition_scope_matches(
                                            source, rule, modifier, permanent,
                                        )
                                        && (modifier["abilities"]["where"].is_null()
                                            || value_kind(&modifier["abilities"]["where"])
                                                == Some("not")
                                                && value_kind(
                                                    &modifier["abilities"]["where"]["operand"],
                                                ) == Some("isManaAbility")
                                                && !is_mana_ability)
                                })
                    })
                })
    }

    pub(in crate::engine) fn additional_activation_mana_costs(
        &self,
        permanent: &CardInstance,
        player_id: &str,
        is_mana_ability: bool,
    ) -> Vec<String> {
        self.battlefield_static_modifiers()
            .into_iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some("additionalActivationCost")
                    && self.event_player_reference_matches(&modifier["players"], source, player_id)
                    && Self::static_card_filter_matches(
                        source,
                        &permanent.definition,
                        &modifier["abilities"]["sourceWhere"],
                    )
                    && !(is_mana_ability
                        && value_kind(&modifier["abilities"]["where"]) == Some("not")
                        && value_kind(&modifier["abilities"]["where"]["operand"])
                            == Some("isManaAbility"))
            })
            .filter_map(|(_, modifier)| {
                (value_kind(&modifier["cost"]) == Some("payMana"))
                    .then(|| modifier["cost"]["manaCost"].as_str().map(ToOwned::to_owned))
                    .flatten()
            })
            .collect()
    }

    pub(in crate::engine) fn activation_class_modifier_amount(
        &self,
        kind: &str,
        permanent: &CardInstance,
        rule: &Value,
    ) -> i32 {
        let Some(ability_class) = rule.get("abilityClass").and_then(Value::as_str) else {
            return 0;
        };
        self.battlefield_static_modifiers()
            .into_iter()
            .filter(|(source, modifier)| {
                value_kind(modifier) == Some(kind)
                    && modifier["abilityClass"].as_str() == Some(ability_class)
                    && Self::static_selector_matches(source, &modifier["objects"], permanent)
            })
            .filter_map(|(_, modifier)| integer_value(&modifier["amount"]))
            .sum::<i32>()
            .max(0)
    }

    pub(in crate::engine) fn ability_class_activation_prohibited(&self, rule: &Value) -> bool {
        let Some(ability_class) = rule.get("abilityClass").and_then(Value::as_str) else {
            return false;
        };
        let active_player_id = &self.state.players[self.state.active_player].id;
        self.state.rule_modifiers.iter().any(|modifier| {
            value_kind(modifier) == Some("prohibitAbilityClassActivationDuringTurn")
                && modifier["abilityClass"].as_str() == Some(ability_class)
                && modifier["playerId"].as_str() == Some(active_player_id)
                && modifier["turnNumber"].as_u64() == Some(u64::from(self.state.turn_number))
        })
    }

    pub(in crate::engine) fn has_granted_colorless_mana_ability(
        &self,
        permanent: &CardInstance,
    ) -> bool {
        is_land(&permanent.definition)
            && self
                .state
                .players
                .iter()
                .flat_map(|player| player.battlefield.iter())
                .any(|source| {
                    source.definition.printed_rules().iter().any(|rule| {
                        battlefield_static_rule_supported(rule)
                            && rule["modifiers"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .any(|modifier| {
                                    value_kind(modifier) == Some("grantAbility")
                                        && Self::static_modifier_matches_permanent_name(
                                            source, modifier, permanent,
                                        )
                                })
                    })
                })
    }

    fn mana_choice_is_plain_tap(permanent: &CardInstance, choice: &ManaChoice) -> bool {
        if matches!(choice.origin, Some(ManaProgramOrigin::Granted { .. })) {
            return false;
        }
        let Some(rule) = choice.program(permanent) else {
            return true;
        };
        rule["costs"].as_array().is_some_and(|costs| {
            costs.len() == 1
                && value_kind(&costs[0]) == Some("tap")
                && value_kind(&costs[0]["object"]) == Some("self")
        })
    }

    pub(in crate::engine) fn mana_choice_matches_intrinsic_land_ability(
        permanent: &CardInstance,
        choice: &ManaChoice,
        symbols: &[String],
    ) -> bool {
        choice.symbols == symbols
            && choice.life_cost == 0
            && choice.spend_restriction.is_none()
            && choice.activation_requirement.is_empty()
            && Self::mana_choice_is_plain_tap(permanent, choice)
    }
}
