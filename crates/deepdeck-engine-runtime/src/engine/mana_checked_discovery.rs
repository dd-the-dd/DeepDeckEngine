//! Checked production declarations and useful payment sources are distinct.
//! A successful no-output activation remains a declaration under CR605.
use super::mana_payment_flow::{ReadPayment, read_payment};
use super::mana_production::ManaProductionMode;
use super::mana_projection_context::{ExecutableManaOutputs, ManaProjectionContext};
use super::mana_projection_contract::certify_pure_mana_program;
use super::*;

#[derive(Debug)]
pub(super) enum CheckedManaActivationChoice {
    Produces(ManaChoice),
    NoMana(ManaChoice),
}

#[derive(Debug)]
pub(super) struct CheckedManaActivationPlan {
    pub choices: Vec<CheckedManaActivationChoice>,
}

impl CheckedManaActivationPlan {
    /// Use for explicit declarations, including a genuine zero-output ability.
    pub(super) fn into_activation_choices(self) -> Vec<ManaChoice> {
        self.choices
            .into_iter()
            .map(|choice| match choice {
                CheckedManaActivationChoice::Produces(choice)
                | CheckedManaActivationChoice::NoMana(choice) => choice,
            })
            .collect()
    }

    /// Zero output cannot help pay a mana cost. This is successful semantic
    /// filtering, never conversion of an unsupported projection into empty.
    pub(super) fn into_payment_sources(self) -> Vec<ManaChoice> {
        self.choices
            .into_iter()
            .filter_map(|choice| match choice {
                CheckedManaActivationChoice::Produces(choice) => Some(choice),
                CheckedManaActivationChoice::NoMana(_) => None,
            })
            .collect()
    }
}

impl GameEngine {
    pub(super) fn try_checked_mana_activation_plan(
        &self,
        source: &CardInstance,
        spending_card: Option<&CardDefinition>,
        allow_unassigned_restriction: bool,
        include_nontrivial_costs: bool,
    ) -> Result<CheckedManaActivationPlan, EngineError> {
        let context = ManaProjectionContext::for_value_interpretation(self);
        self.checked_mana_activation_plan_in_context(
            source,
            spending_card,
            allow_unassigned_restriction,
            include_nontrivial_costs,
            &context,
        )
    }

    pub(super) fn checked_mana_activation_plan_in_context(
        &self,
        source: &CardInstance,
        spending_card: Option<&CardDefinition>,
        allow_unassigned_restriction: bool,
        include_nontrivial_costs: bool,
        context: &ManaProjectionContext<'_>,
    ) -> Result<CheckedManaActivationPlan, EngineError> {
        // Read-only: its reads of the static modifiers share one collection.
        let _static_modifier_frame = statics::StaticModifierFrame::enter(self);
        let fail = |state: &str, detail: &str| {
            EngineError::new(format!(
                "unsupported checked mana discovery: source={} state={state} {detail}",
                source.instance_id
            ))
        };
        self.player_index(&source.controller)?;
        if source.flags.get("phasedOut").copied().unwrap_or(false) {
            return Ok(CheckedManaActivationPlan {
                choices: Vec::new(),
            });
        }
        let programs = self.admitted_mana_programs(source)?;
        // These legacy helpers do not yet preserve the target permanent's
        // ability-controller/source context. Cap instead of guessing it.
        if self.has_granted_colorless_mana_ability(source) {
            return Err(fail(
                "mana.discovery.named-grant",
                "typed grant program required",
            ));
        }
        for (granting, modifier) in self.battlefield_static_modifiers() {
            if value_kind(&modifier) == Some("grantManaAbility")
                && Self::static_selector_matches(&granting, &modifier["objects"], source)
                && modifier.get("condition").is_none_or(|condition| {
                    self.condition_value_with_source(
                        condition,
                        &granting.controller,
                        &BTreeMap::new(),
                        Some(&granting),
                    )
                })
            {
                return Err(fail(
                    "mana.discovery.granted-context",
                    "typed recipient/source context required",
                ));
            }
        }
        if self
            .state
            .players
            .iter()
            .flat_map(|p| &p.battlefield)
            .any(|attachment| {
                attachment.attached_to.as_deref() == Some(source.instance_id.as_str())
                    && attachment.definition.printed_rules().iter().any(|rule| {
                        triggered_rule_supported(rule)
                            && value_kind(&rule["event"])
                                == Some("attachedPermanentManaAbilityActivated")
                            // CR 605.1b: only a program that adds mana is a
                            // triggered mana ability; any other one is an
                            // ordinary trigger that waits for the stack.
                            && adds_mana(&rule["effects"])
                            && self.rule_active_for_source(attachment, rule)
                            // CR 605.4a: a triggered mana ability resolves at
                            // once, as part of the mana ability that triggered
                            // it; the shared planner folds its typed output
                            // into this permanent's production.
                            && !attached_mana_program_typed(rule)
                    })
            })
        {
            return Err(fail(
                "mana.discovery.attached-program",
                "an attached mana trigger whose every action adds mana to the enchanted permanent's controller",
            ));
        }
        if self.permanent_loses_all_abilities(source) {
            if self.state.rule_modifiers.iter().any(|modifier| {
                value_kind(modifier) == Some("emrakulExigentLandMana")
                    && modifier["landInstanceId"].as_str() == Some(source.instance_id.as_str())
            }) {
                return Err(fail(
                    "mana.discovery.ability-layer-order",
                    "temporary grant under ability loss requires ordered proof",
                ));
            }
            return Ok(CheckedManaActivationPlan {
                choices: Vec::new(),
            });
        }
        if !self.mana_abilities_replaced_by_land_subtype(source) {
            for program in &programs {
                let rule = &program.rule;
                if value_kind(rule) != Some("manaAbility")
                    || !self.rule_active_for_source(source, rule)
                {
                    continue;
                }
                if !include_nontrivial_costs
                    && !mana_ability_execution::automatic_payment_capability(rule).is_safe()
                {
                    continue;
                }
                if include_nontrivial_costs {
                    // Explicit resolution executes the retained followup program.
                    // Predict only its first direct mana instruction; unlike the
                    // pure counterfactual/automatic path, later nested actions
                    // need not themselves be production-free.
                    let effects = rule["effects"].as_array().ok_or_else(|| {
                        fail("mana.discovery.program", "missing mana effect program")
                    })?;
                    if !mana_rule_supported(rule)
                        || effects.first().and_then(value_kind) != Some("addMana")
                        || rule.get("condition").is_some()
                        || effects
                            .iter()
                            .filter(|effect| value_kind(effect) == Some("addMana"))
                            .count()
                            != 1
                    {
                        return Err(fail(
                            "mana.discovery.primary-program",
                            "one first direct mana instruction followed by executable nested actions",
                        ));
                    }
                } else {
                    if let Some(index) = program.origin.native_index() {
                        certify_pure_mana_program(&source.instance_id, index, rule).map_err(
                            |error| {
                                fail(
                                    "mana.discovery.program",
                                    &format!("rule={} state={:?}", error.rule_index, error.state),
                                )
                            },
                        )?;
                    }
                }
                let actor = &rule["effects"][0]["player"];
                if value_kind(actor) != Some("abilityController")
                    && !(value_kind(actor) == Some("controllerOf")
                        && matches!(value_kind(&actor["object"]), Some("self" | "abilitySource")))
                {
                    return Err(fail(
                        "mana.discovery.recipient",
                        "mana is not credited to the source controller",
                    ));
                }
                // The certificate is a shape boundary, not a value fallback.
                // Resolution quantities remain owned by the shared typed walker.
            }
        }
        let mut resolve = |value: &Value,
                           controller: &str,
                           _visited: &BTreeSet<String>,
                           actual_source: Option<&CardInstance>| {
            let actual_source = actual_source
                .ok_or_else(|| fail("mana.discovery.source-context", "missing value source"))?;
            // An amount the activation declares (`Remove any number of
            // storage counters ...: Add {C} for each storage counter removed
            // this way`) is unknown until that declaration is made and its
            // costs are paid. Its production is never a string, so it is a
            // post-cost program: the declared action is refined from its own
            // decisions after the costs (`refine_postcost_mana_actions`).
            // Discovery declares no output for it rather than a guess.
            if include_nontrivial_costs && rule_contains_kind(value, "decisionResult") {
                return Ok(vec![Vec::new()]);
            }
            match context
                .executable_outputs(value, controller, actual_source)
                .map_err(|failure| failure.into_engine_error())?
            {
                ExecutableManaOutputs::NoMana(_) => Ok(vec![Vec::new()]),
                ExecutableManaOutputs::Choices(choices) if choices.is_empty() => Err(fail(
                    "mana.discovery.empty-choice-invariant",
                    "typed output alternatives unexpectedly empty",
                )),
                ExecutableManaOutputs::Choices(choices) => Ok(choices),
            }
        };
        let choices = self.try_plan_admitted_mana_production(
            source,
            &programs,
            spending_card,
            allow_unassigned_restriction,
            include_nontrivial_costs,
            &BTreeSet::from([source.instance_id.clone()]),
            ManaProductionMode::CheckedActivation,
            &mut resolve,
        )?;
        Ok(CheckedManaActivationPlan {
            choices: choices
                .into_iter()
                .map(|choice| {
                    if choice.symbols.is_empty() {
                        CheckedManaActivationChoice::NoMana(choice)
                    } else {
                        CheckedManaActivationChoice::Produces(choice)
                    }
                })
                .collect(),
        })
    }

    pub(super) fn try_checked_payment_for_mana_costs_with_context(
        &self,
        player_index: usize,
        mana_costs: &[String],
        excluded_sources: &CostReservations,
        spending_card: Option<&CardDefinition>,
        ability_source: Option<&CardDefinition>,
        spending_source_zone: Option<&str>,
    ) -> Result<Option<ManaPayment>, EngineError> {
        let context = ManaProjectionContext::for_value_interpretation(self);
        self.checked_payment_in_context(
            player_index,
            mana_costs,
            excluded_sources,
            spending_card,
            ability_source,
            spending_source_zone,
            &context,
        )
    }

    pub(super) fn checked_payment_in_context(
        &self,
        player_index: usize,
        mana_costs: &[String],
        excluded_sources: &CostReservations,
        spending_card: Option<&CardDefinition>,
        ability_source: Option<&CardDefinition>,
        spending_source_zone: Option<&str>,
        context: &ManaProjectionContext<'_>,
    ) -> Result<Option<ManaPayment>, EngineError> {
        let mut requirement = ManaRequirement::default();
        for cost in mana_costs {
            let Some(parsed) = parse_mana_requirement(cost) else {
                return Ok(None);
            };
            requirement.add(&parsed);
        }
        self.checked_payment_requirement_in_context(
            player_index,
            requirement,
            excluded_sources,
            spending_card,
            ability_source,
            spending_source_zone,
            context,
        )
    }
    /// The payment the sources make by themselves, else one that also taps
    /// permanents for the cost of a mana ability (Heritage Druid).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn checked_payment_requirement_in_context(
        &self,
        player_index: usize,
        requirement: ManaRequirement,
        excluded_sources: &CostReservations,
        spending_card: Option<&CardDefinition>,
        ability_source: Option<&CardDefinition>,
        spending_source_zone: Option<&str>,
        context: &ManaProjectionContext<'_>,
    ) -> Result<Option<ManaPayment>, EngineError> {
        let usual = self.usual_payment_requirement_in_context(
            player_index,
            requirement.clone(),
            excluded_sources,
            spending_card,
            ability_source,
            spending_source_zone,
            context,
        )?;
        let spending = mana_postcost_ordered::OrderedSpending {
            excluded_sources,
            spending_card,
            ability_source,
            spending_source_zone,
        };
        let payment = match usual {
            Some(payment) => Some(payment),
            None => self.payment_tapping_others(player_index, &requirement, &spending, context)?,
        };
        if let Some(payment) = &payment {
            mana_tapped_others::PaymentBills::record(&requirement, &spending, payment);
        }
        Ok(payment)
    }

    #[allow(clippy::too_many_arguments)]
    fn usual_payment_requirement_in_context(
        &self,
        player_index: usize,
        requirement: ManaRequirement,
        excluded_sources: &CostReservations,
        spending_card: Option<&CardDefinition>,
        ability_source: Option<&CardDefinition>,
        spending_source_zone: Option<&str>,
        context: &ManaProjectionContext<'_>,
    ) -> Result<Option<ManaPayment>, EngineError> {
        let requirement = self.requirement_without_forbidden_life(
            player_index,
            requirement,
            spending_card,
            ability_source,
        );
        let statement = action_selection_frame::NoStatement::enter();
        if self.requires_ordered_mana_payment(player_index)
            && !spending_card.is_some_and(mana_spending_policy::cast_prohibits_mana)
        {
            return self.checked_ordered_payment(
                player_index,
                &requirement,
                excluded_sources,
                spending_card,
                ability_source,
                spending_source_zone,
                context,
                statement.any_way_proves(self),
            );
        }
        // The search reads only this immutable state and its arguments, so
        // one discovery frame answers each distinct payment once (a spell's
        // target declarations all ask for the same payment).
        let memo = context.ordered_projections_for(self);
        let key = match memo {
            Some(_) => Some(mana_postcost_ordered::OrderedPaymentKey::new(
                player_index,
                &requirement,
                excluded_sources,
                spending_card,
                ability_source,
                spending_source_zone,
            )?),
            None => None,
        };
        if let (Some(memo), Some(key)) = (memo, key.as_ref())
            && let Some(payment) = memo.borrow().payment(key)
        {
            return payment;
        }
        let payment = self.try_plan_mana_requirement(
            player_index,
            requirement,
            excluded_sources,
            spending_card,
            ability_source,
            spending_source_zone,
            &mut |source, spending| {
                self.checked_mana_activation_plan_in_context(
                    source, spending, false, false, context,
                )
                .map(CheckedManaActivationPlan::into_payment_sources)
            },
            Instant::now(),
        );
        if let (Some(memo), Some(key)) = (memo, key) {
            memo.borrow_mut().record_payment(key, payment.clone());
        }
        payment
    }

    /// The ordered payment of `requirement` (see
    /// `try_plan_ordered_mana_requirement`). The search reads only this
    /// immutable state and its arguments, so one discovery frame answers
    /// each distinct payment once. When `only_proof` is wanted, a payment told
    /// possible by counting is returned empty: how it is made was not asked.
    #[allow(clippy::too_many_arguments)]
    fn checked_ordered_payment(
        &self,
        player_index: usize,
        requirement: &ManaRequirement,
        excluded_sources: &CostReservations,
        spending_card: Option<&CardDefinition>,
        ability_source: Option<&CardDefinition>,
        spending_source_zone: Option<&str>,
        context: &ManaProjectionContext<'_>,
        only_proof: bool,
    ) -> Result<Option<ManaPayment>, EngineError> {
        let memo = context.ordered_projections_for(self);
        let key = match memo {
            Some(_) => Some(mana_postcost_ordered::OrderedPaymentKey::new(
                player_index,
                requirement,
                excluded_sources,
                spending_card,
                ability_source,
                spending_source_zone,
            )?),
            None => None,
        };
        if let (Some(memo), Some(key)) = (memo, key.as_ref())
            && let Some(payment) = memo.borrow().payment(key)
        {
            return payment;
        }
        let unreachable = self.ordered_payment_is_unreachable(
            player_index,
            requirement,
            excluded_sources,
            spending_card,
            ability_source,
            spending_source_zone,
            memo,
        );
        let counted = memo.filter(|_| !unreachable).and_then(|memo| {
            let spending = mana_postcost_ordered::OrderedSpending {
                excluded_sources,
                spending_card,
                ability_source,
                spending_source_zone,
            };
            self.counted_mana_pays(player_index, requirement, &spending, memo)
        });
        if only_proof && counted == Some(true) {
            // Not recorded: a later question may ask how.
            return Ok(Some(ManaPayment {
                ordered: true,
                ..ManaPayment::default()
            }));
        }
        let payment = if unreachable || counted == Some(false) {
            Ok(None)
        } else {
            let mut worlds = mana_postcost_ordered::OrderedWorldCache::default();
            let mut project = |excluded_sources: &CostReservations, prefix: &[ManaActivation]| {
                self.project_ordered_mana_prefix(
                    player_index,
                    prefix,
                    excluded_sources,
                    spending_card,
                    ability_source,
                    spending_source_zone,
                    &mut worlds,
                    memo,
                )
            };
            let first = Self::try_plan_ordered_mana_requirement_within(
                requirement,
                mana_payment::PROJECTIONS_BEFORE_READING,
                &mut |prefix| project(excluded_sources, prefix),
            );
            // Too many orders to try: read the needs of the cost instead, and
            // play the payment they give.
            let payment = if mana_payment::payment_search_exhausted(&first) {
                let read = project(excluded_sources, &[]).map_or(ReadPayment::Undecided, |state| {
                    read_payment(requirement, &state)
                });
                let played = match read {
                    ReadPayment::Unpayable => Some(Ok(None)),
                    ReadPayment::Payable(plan) => {
                        Self::played_payment(requirement, plan, &|_| None, &mut |prefix| {
                            project(excluded_sources, prefix)
                        })
                        .map(|payment| Ok(Some(payment)))
                    }
                    ReadPayment::Undecided => None,
                };
                played.unwrap_or_else(|| {
                    Self::try_plan_ordered_mana_requirement(requirement, &mut |prefix| {
                        project(excluded_sources, prefix)
                    })
                })
            } else {
                first
            };
            if mana_payment::payment_search_exhausted(&payment) {
                // Some output can still grow, so that nothing is proved: the
                // game goes on without this payment, unless the sources the
                // search can bound are enough to make one.
                let mut bounded = excluded_sources.clone();
                bounded.extend(self.unbounded_mana_sources(player_index));
                let payment = if bounded == *excluded_sources {
                    Ok(None)
                } else {
                    Self::try_plan_ordered_mana_requirement(requirement, &mut |prefix| {
                        project(&bounded, prefix)
                    })
                };
                eprintln!(
                    "[engine-slow] mana payment search exhausted, paid with bounded sources: {}",
                    matches!(payment, Ok(Some(_)))
                );
                if mana_payment::payment_search_exhausted(&payment) {
                    Ok(None)
                } else {
                    payment
                }
            } else {
                payment
            }
        };
        self.recorded_payment(memo, key, payment)
    }

    fn recorded_payment(
        &self,
        memo: Option<&std::cell::RefCell<mana_postcost_ordered::OrderedProjectionMemo>>,
        key: Option<mana_postcost_ordered::OrderedPaymentKey>,
        payment: Result<Option<ManaPayment>, EngineError>,
    ) -> Result<Option<ManaPayment>, EngineError> {
        if let (Some(memo), Some(key)) = (memo, key) {
            memo.borrow_mut().record_payment(key, payment.clone());
        }
        payment
    }
}

/// The controller of the permanent the trigger's source is attached to
/// (`its controller`, CR 605.1b): the player the mana ability's own output
/// is credited to.
fn attached_permanent_controller(player: &Value) -> bool {
    match value_kind(player) {
        Some("controllerOfAttachedPermanent") => value_kind(&player["attachment"]) == Some("self"),
        Some("controllerOf") => {
            let object = &player["object"];
            match value_kind(object) {
                Some("triggeringPermanent") => true,
                Some("attachedPermanent") => value_kind(&object["attachment"]) == Some("self"),
                _ => false,
            }
        }
        _ => false,
    }
}

/// A triggered mana ability of an attachment (CR 605.1b) that the planner
/// folds into the enchanted permanent's mana ability: an unconditional
/// program whose every action adds mana to that permanent's controller,
/// with no declaration (no target, CR 605.1b) and no other attribute.
fn attached_mana_program_typed(rule: &Value) -> bool {
    rule.get("condition").is_none()
        && rule.get("eventCondition").is_none()
        && rule.get("declaration").is_none()
        && rule.get("triggerLimit").is_none()
        && rule["effects"].as_array().is_some_and(|effects| {
            !effects.is_empty()
                && effects.iter().all(|effect| {
                    value_kind(effect) == Some("addMana")
                        && attached_permanent_controller(&effect["player"])
                        && effect.as_object().is_some_and(|fields| {
                            fields
                                .keys()
                                .all(|key| matches!(key.as_str(), "kind" | "player" | "mana"))
                        })
                })
        })
}

/// Whether a lowered program adds mana anywhere in its nested effects.
fn adds_mana(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.get("kind").and_then(Value::as_str) == Some("addMana")
                || map.values().any(adds_mana)
        }
        Value::Array(items) => items.iter().any(adds_mana),
        _ => false,
    }
}

#[cfg(test)]
#[path = "mana_checked_discovery_tests.rs"]
mod tests;
