//! Ordered world-sensitive mana declarations and payment receipts.
//! A node's resources are the real pool/life after all preceding costs and
//! activations. Gross preview output is not treated as spendable net mana.
use super::*;

pub(super) struct OrderedManaChoice {
    pub source_id: String,
    pub choice: ManaChoice,
    pub declaration: LegalAction,
    /// The battlefield position of a fixed tap producer (see
    /// `fixed_production`) in a world whose production no activation can
    /// change. Two such activations of different sources commute: either
    /// order taps the same sources and adds the same mana, so the search
    /// explores them in battlefield order only. `None` never commutes.
    pub commuting_rank: Option<usize>,
    /// How many of the produced symbols the planned payment may spend.
    pub spendable_symbols: usize,
    /// Automatic payment preference (see `mana_payment::mana_cost_tier`):
    /// 0 only taps, 1 has a side effect or life cost (Ancient Tomb),
    /// 2 sacrifices its source or costs extra mana (Lotus Petal).
    pub cost_tier: u8,
}

pub(super) struct OrderedManaState {
    pub available_mana: Vec<(usize, String, bool)>,
    pub available_mana_cant_be_countered_indices: Vec<usize>,
    pub available_life: i32,
    pub choices: Vec<OrderedManaChoice>,
    /// A provider-dependent producer is not executable without that choice,
    /// but it must not hide other complete alternatives or an already paid goal.
    pub deferred_branch_error: Option<EngineError>,
    /// Diagnostic/progress identity only. Event history affects rules; this is
    /// never permission to equate worlds using only resource counts.
    pub progress_key: String,
    /// Every activation that can still follow is one of `choices`, each a
    /// commuting fixed tap producer: no activation can add a producer or
    /// change an output. The pool plus each source's largest spendable
    /// output then bounds all the mana any continuation can reach.
    pub closed_production: bool,
}

/// The worlds after each activation of the current search path, so a
/// projection applies one activation to its parent's world instead of
/// replaying the whole prefix on a fresh copy of the game.
#[derive(Default)]
pub(super) struct OrderedWorldCache {
    worlds: Vec<(LegalAction, GameEngine)>,
}

/// How much a fixed-output producer may do besides adding its mana.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FixedProduction {
    /// `{T}: Add` fixed mana and nothing else: it taps its own source and
    /// adds that mana, so two such activations of different sources commute.
    Commuting,
    /// Its costs tap and/or sacrifice the source itself, and after adding
    /// its mana it may deal a fixed amount of damage to its controller
    /// (Lotus Petal, Eldrazi Spawn, Ancient Tomb). It can be activated at
    /// most once, adds no producer and changes no output, but it changes
    /// the world, so it does not commute.
    OncePerSource,
}

/// A mana ability whose output is fixed by its own program: a literal mana
/// string or one color of choice (CR 106.1, 605.1a), with no life or mana
/// cost. An intrinsic land ability (no program) is `{T}: Add` one fixed
/// symbol (CR 305.6).
fn fixed_production(choice: &ManaChoice, source: &CardInstance, scope: FixedProduction) -> bool {
    if choice.life_cost != 0
        || (choice.sacrifices_source && scope == FixedProduction::Commuting)
        || !choice.activation_requirement.is_empty()
    {
        return false;
    }
    match choice.program(source) {
        Some(rule) => fixed_production_rule(rule, scope),
        None => choice.origin.is_none() && choice.intrinsic_symbols.is_some(),
    }
}

/// The program half of `fixed_production`.
fn fixed_production_rule(rule: &Value, scope: FixedProduction) -> bool {
    let only_keys = |value: &Value, keys: &[&str]| {
        value
            .as_object()
            .is_some_and(|fields| fields.keys().all(|key| keys.contains(&key.as_str())))
    };
    let self_object = |value: &Value| value_kind(value) == Some("self");
    let controller_of_self =
        |value: &Value| value_kind(value) == Some("controllerOf") && self_object(&value["object"]);
    let tap_self = |cost: &Value| {
        value_kind(cost) == Some("tap")
            && only_keys(cost, &["kind", "object"])
            && self_object(&cost["object"])
    };
    let sacrifice_self = |cost: &Value| {
        value_kind(cost) == Some("sacrificePermanent")
            && only_keys(cost, &["kind", "permanent"])
            && self_object(&cost["permanent"])
    };
    let damage_to_controller = |effect: &Value| {
        value_kind(effect) == Some("dealDamage")
            && only_keys(effect, &["kind", "amount", "recipient", "source"])
            && integer_value(&effect["amount"]).is_some()
            && controller_of_self(&effect["recipient"])
            && effect.get("source").is_none_or(self_object)
    };
    let effects = rule["effects"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let costs = rule["costs"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let Some((add, followups)) = effects.split_first() else {
        return false;
    };
    let mana = &add["mana"];
    let costs_supported = match scope {
        FixedProduction::Commuting => matches!(costs, [cost] if tap_self(cost)),
        // Every cost taps or sacrifices the source, so it is paid once.
        FixedProduction::OncePerSource => {
            matches!(costs.len(), 1 | 2)
                && costs
                    .iter()
                    .all(|cost| tap_self(cost) || sacrifice_self(cost))
        }
    };
    let followups_supported = match scope {
        FixedProduction::Commuting => followups.is_empty(),
        FixedProduction::OncePerSource => followups.iter().all(damage_to_controller),
    };
    value_kind(rule) == Some("manaAbility")
        && only_keys(rule, &["kind", "source", "costs", "effects"])
        && rule.get("source").is_none_or(self_object)
        && costs_supported
        && followups_supported
        && value_kind(add) == Some("addMana")
        && only_keys(add, &["kind", "mana", "player", "spendRestriction"])
        && (value_kind(&add["player"]) == Some("abilityController")
            || controller_of_self(&add["player"]))
        && (mana.is_string()
            || (value_kind(mana) == Some("chooseColor")
                && mana["amount"].as_u64().is_some()
                && only_keys(mana, &["kind", "amount", "spendRestriction"])))
}

/// Whether mana produced with `restriction` may pay the planned cost.
fn produced_mana_can_pay(
    restriction: &Option<Value>,
    spending_card: Option<&CardDefinition>,
    ability_source: Option<&CardDefinition>,
    spending_source_zone: Option<&str>,
) -> bool {
    restriction.is_none()
        || mana_pool_entry_can_pay(
            &FloatingMana {
                symbol: String::new(),
                spend_restriction: restriction.clone(),
            },
            spending_card,
            ability_source,
            spending_source_zone,
        )
}

pub(super) fn is_ordered_payment(decisions: &BTreeMap<String, Value>) -> bool {
    decisions
        .get("manaPayment")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|entry| {
            value_kind(entry) == Some("manaPaymentMetadata")
                && entry["orderedManaPayment"].as_bool() == Some(true)
        })
}

/// Exact restriction policy shared with the ordinary pool allocator. Filtering
/// retains physical pool indices; it never compacts indices into a new pool.
pub(super) fn mana_pool_entry_can_pay(
    mana: &FloatingMana,
    spending_card: Option<&CardDefinition>,
    ability_source: Option<&CardDefinition>,
    spending_source_zone: Option<&str>,
) -> bool {
    mana.spend_restriction.as_ref().is_none_or(|restriction| {
        super::mana_retention::unit_attributes_only(restriction)
            || value_kind(restriction) == Some("firebendingMana")
            || spending_card.is_some_and(|card| {
                value_kind(restriction) == Some("castSpell")
                    && matches_card_filter(card, &restriction["where"])
            })
            || value_kind(restriction) == Some("castSpellOrActivateAbility")
                && spending_card
                    .or(ability_source)
                    .is_some_and(|card| matches_card_filter(card, &restriction["where"]))
            || value_kind(restriction) == Some("castSpellFromZone")
                && super::mana_spending_policy::cast_from_zone_permits(
                    restriction,
                    spending_card,
                    spending_source_zone,
                )
            || super::mana_spending_policy::is_use_union(restriction)
                && super::mana_spending_policy::use_union_permits(
                    restriction,
                    spending_card,
                    ability_source,
                )
            || super::mana_spend_prohibition::is_cast_spell_prohibition(restriction)
                && super::mana_spend_prohibition::prohibition_permits(restriction, spending_card)
    })
}

impl GameEngine {
    /// Keep literal independent land production on its existing fast kernel.
    /// Dynamic values or costs capable of changing the world require ordered
    /// evaluation, even when an initial snapshot happens to look sufficient.
    pub(super) fn requires_ordered_mana_payment(&self, player_index: usize) -> bool {
        if self.mana_production_requires_postcost(None) {
            return true;
        }
        // A producer whose only followup harms its controller (Ancient
        // Tomb's damage) is excluded from the pure planner; only ordered
        // execution can use it automatically.
        if self.state.players.get(player_index).is_some_and(|player| {
            player.battlefield.iter().any(|source| {
                !source.tapped
                    && source.definition.printed_rules().iter().any(|rule| {
                        value_kind(rule) == Some("manaAbility") && automatic_drawback_producer(rule)
                    })
            })
        }) {
            return true;
        }
        // Every granted producer is executed/revalidated in order, so earlier
        // costs cannot leave stale availability for a later payment activation.
        if self.has_active_granted_mana_programs() {
            return true;
        }
        self.state.players.get(player_index).is_some_and(|player| {
            player.battlefield.iter().any(|source| {
                source.definition.printed_rules().iter().any(|rule| {
                    value_kind(rule) == Some("manaAbility")
                        && self.mana_production_requires_postcost(Some(rule))
                })
            })
        })
    }

    /// Whether no mana activation can change what any producer outputs: no
    /// world-dependent production modifier (see `requires_ordered_mana_payment`),
    /// no granted producer, no land mana replacement and no extra mana on a
    /// land tap. Only then do fixed tap producers commute.
    fn ordered_production_world_is_fixed(&self) -> bool {
        !self.mana_production_requires_postcost(None)
            && !self.has_active_granted_mana_programs()
            && !self
                .state
                .rule_modifiers
                .iter()
                .any(|modifier| value_kind(modifier) == Some("additionalManaOnLandTap"))
            && !self.battlefield_static_modifier_sites().iter().any(|site| {
                value_kind(&site.modifier)
                    == Some(super::land_mana_replacement::REPLACE_LAND_MANA_TYPE)
            })
    }

    /// Every mana ability of the player's permanents outside
    /// `excluded_sources` is a fixed-output producer usable once per source,
    /// or a tap ability of a tapped permanent (which nothing here untaps).
    fn mana_abilities_are_once_per_source(
        &self,
        player: &EnginePlayer,
        excluded_sources: &BTreeSet<String>,
    ) -> bool {
        player
            .battlefield
            .iter()
            .filter(|permanent| !excluded_sources.contains(&permanent.instance_id))
            .all(|permanent| {
                permanent.definition.printed_rules().iter().all(|rule| {
                    value_kind(rule) != Some("manaAbility")
                        || fixed_production_rule(rule, FixedProduction::OncePerSource)
                        || (permanent.tapped
                            && rule["costs"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .any(|cost| value_kind(cost) == Some("tap")))
                })
            })
    }

    /// The root of the ordered search without its activation previews:
    /// when the pool and every producer are closed fixed-output production
    /// (see `OrderedManaState::closed_production`) whose largest spendable
    /// outputs cannot reach the requirement, no activation order can pay
    /// it. `false` only means the search must decide.
    /// The ordered planner's producers for one source. A producer whose
    /// followup only harms its controller (Ancient Tomb) is executed in
    /// order, so it is offered here. Any other followup (Pristine
    /// Talisman's life gain) still requires explicit activation, and a
    /// followup the checked discovery cannot predict keeps the pure plan.
    fn ordered_mana_activation_plan(
        &self,
        source: &CardInstance,
        spending_card: Option<&CardDefinition>,
        context: &mana_projection_context::ManaProjectionContext<'_>,
    ) -> Result<mana_checked_discovery::CheckedManaActivationPlan, EngineError> {
        let ordered_followup = source
            .definition
            .printed_rules()
            .iter()
            .filter(|rule| value_kind(rule) == Some("manaAbility"))
            .any(automatic_drawback_producer);
        if ordered_followup
            && let Ok(plan) = self.checked_mana_activation_plan_in_context(
                source,
                spending_card,
                true,
                true,
                context,
            )
        {
            return Ok(plan);
        }
        self.checked_mana_activation_plan_in_context(source, spending_card, true, false, context)
    }

    pub(super) fn ordered_payment_is_unreachable(
        &self,
        player_index: usize,
        requirement: &ManaRequirement,
        excluded_sources: &BTreeSet<String>,
        spending_card: Option<&CardDefinition>,
        ability_source: Option<&CardDefinition>,
        spending_source_zone: Option<&str>,
    ) -> bool {
        let Some(player) = self.state.players.get(player_index) else {
            return false;
        };
        if !self.ordered_production_world_is_fixed()
            || !self.mana_abilities_are_once_per_source(player, excluded_sources)
        {
            return false;
        }
        // The same producer plans as the search's root projection.
        let context =
            mana_projection_context::ManaProjectionContext::for_value_interpretation(self);
        let mut outputs = Vec::new();
        for permanent in player
            .battlefield
            .iter()
            .filter(|permanent| !excluded_sources.contains(&permanent.instance_id))
        {
            // An unsupported producer is the search's to report.
            let Ok(plan) = self.ordered_mana_activation_plan(permanent, spending_card, &context)
            else {
                return false;
            };
            for choice in plan.into_activation_choices() {
                if !fixed_production(&choice, permanent, FixedProduction::OncePerSource) {
                    return false;
                }
                if produced_mana_can_pay(
                    &choice.spend_restriction,
                    spending_card,
                    ability_source,
                    spending_source_zone,
                ) {
                    outputs.push((permanent.instance_id.as_str(), choice.symbols));
                }
            }
        }
        let pool = player
            .mana_pool
            .iter()
            .filter(|mana| {
                mana_pool_entry_can_pay(mana, spending_card, ability_source, spending_source_zone)
            })
            .map(|mana| mana.symbol.as_str());
        mana_payment::closed_production_cannot_pay(
            requirement,
            pool,
            outputs
                .iter()
                .map(|(source, symbols)| (*source, symbols.as_slice())),
        )
    }

    pub(super) fn project_ordered_mana_prefix(
        &self,
        player_index: usize,
        prefix: &[ManaActivation],
        excluded_sources: &BTreeSet<String>,
        spending_card: Option<&CardDefinition>,
        ability_source: Option<&CardDefinition>,
        spending_source_zone: Option<&str>,
        cache: &mut OrderedWorldCache,
    ) -> Result<OrderedManaState, EngineError> {
        // Keep the worlds of the longest cached path this prefix extends.
        let reused = cache
            .worlds
            .iter()
            .zip(prefix)
            .take_while(|((applied, _), activation)| {
                activation.declaration.as_deref() == Some(applied)
            })
            .count();
        cache.worlds.truncate(reused);
        for activation in &prefix[reused..] {
            let declaration = activation.declaration.as_deref().ok_or_else(|| {
                EngineError::new("ordered mana prefix is missing its activation declaration")
            })?;
            let mut next = cache
                .worlds
                .last()
                .map_or_else(|| self.clone(), |(_, world)| world.clone());
            next.apply_mana_ability_action(
                player_index,
                declaration,
                &mut mana_postcost_preview::UndeclaredPreviewChoice::default(),
            )?;
            cache.worlds.push((declaration.clone(), next));
        }
        let shadow = cache.worlds.last().map_or(self, |(_, world)| world);
        shadow.project_ordered_mana_world(
            player_index,
            excluded_sources,
            spending_card,
            ability_source,
            spending_source_zone,
        )
    }

    /// The resources and next activations of one projected world (`self`).
    fn project_ordered_mana_world(
        &self,
        player_index: usize,
        excluded_sources: &BTreeSet<String>,
        spending_card: Option<&CardDefinition>,
        ability_source: Option<&CardDefinition>,
        spending_source_zone: Option<&str>,
    ) -> Result<OrderedManaState, EngineError> {
        let shadow = self;
        let player = shadow
            .state
            .players
            .get(player_index)
            .ok_or_else(|| EngineError::new("ordered mana projection player is missing"))?;
        let available_life = player.life;
        let available_mana = player
            .mana_pool
            .iter()
            .enumerate()
            .filter(|(_, mana)| {
                mana_pool_entry_can_pay(mana, spending_card, ability_source, spending_source_zone)
            })
            .map(|(index, mana)| {
                (
                    index,
                    mana.symbol.clone(),
                    mana.spend_restriction.as_ref().is_some_and(|restriction| {
                        restriction["producedBySnowSource"].as_bool() == Some(true)
                    }),
                )
            })
            .collect::<Vec<_>>();
        let available_mana_cant_be_countered_indices = available_mana
            .iter()
            .filter_map(|(index, _, _)| {
                player.mana_pool[*index]
                    .spend_restriction
                    .as_ref()
                    .is_some_and(|restriction| {
                        super::mana_retention::makes_spell_uncounterable(restriction, spending_card)
                    })
                    .then_some(*index)
            })
            .collect();
        // The ordered kernel deliberately does not memoize worlds. Avoid a
        // full GameState serialization solely for an unused diagnostic key.
        let progress_key = String::new();
        let fixed_world = shadow.ordered_production_world_is_fixed();
        let context =
            mana_projection_context::ManaProjectionContext::for_value_interpretation(shadow);
        // Each source's certified producers, read once for this world: the
        // declarations below look their producer up in the same plan.
        let mut plans = BTreeMap::<String, Vec<ManaChoice>>::new();
        let declared = shadow.try_mana_activation_actions_with(
            player_index,
            &mut |source| {
                if excluded_sources.contains(&source.instance_id) {
                    return Ok(Vec::new());
                }
                let choices = shadow
                    .ordered_mana_activation_plan(source, spending_card, &context)
                    .map(
                        mana_checked_discovery::CheckedManaActivationPlan::into_activation_choices,
                    )?;
                plans.insert(source.instance_id.clone(), choices.clone());
                Ok(choices)
            },
            &mut |rule, controller, source| {
                shadow
                    .try_declarations_for_activated_rule_with_budget(
                        rule,
                        controller,
                        source,
                        &mut |_, _| {
                            Err(EngineError::new(
                                "automatic mana declaration unexpectedly requires a budget choice",
                            ))
                        },
                    )
                    .map_err(declaration_result::DeclarationDependencyFailure::into_engine_error)
            },
            &mut |index, costs, excluded, _, ability_source| {
                // An activation cost must be funded by mana already present,
                // not by a future activation hidden in a reverse aggregate.
                shadow.try_plan_mana_payment(
                    index,
                    costs,
                    excluded,
                    None,
                    ability_source,
                    None,
                    &mut |_: &CardInstance, _: Option<&CardDefinition>| {
                        Ok::<Vec<ManaChoice>, EngineError>(Vec::new())
                    },
                )
            },
        )?;
        let mut choices = Vec::new();
        let mut every_choice_once_per_source = true;
        let mut deferred_branch_error = None;
        let mut seen = BTreeSet::new();
        for action in declared {
            let source_id = action
                .card_instance_id
                .as_deref()
                .ok_or_else(|| EngineError::new("ordered mana declaration has no source"))?;
            let (p, c) = shadow
                .permanent_position(source_id)
                .ok_or_else(|| EngineError::new("ordered mana declaration source is absent"))?;
            let source = &shadow.state.players[p].battlefield[c];
            let origin = granted_mana_program::declared_origin(&action)?;
            let symbols = action.decisions["manaProduced"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect::<Vec<_>>();
            let planned = match plans.get(source_id) {
                Some(choices) => choices.clone(),
                None => shadow
                    .ordered_mana_activation_plan(source, spending_card, &context)?
                    .into_activation_choices(),
            };
            let declaration_choice = planned
                .into_iter()
                .find(|choice| {
                    choice.origin == origin
                        && choice.symbols == symbols
                        && choice.spend_restriction.as_ref()
                            == action.decisions.get("manaSpendRestriction")
                })
                .ok_or_else(|| {
                    EngineError::new("ordered mana declaration has no certified producer")
                })?;
            let postcost = match shadow
                .postcost_choices_for_declared_action(&action, &declaration_choice)?
            {
                mana_postcost_preview::PostcostManaPreview::Complete(choices) => choices,
                mana_postcost_preview::PostcostManaPreview::DeferredNeedsProvider {
                    request_id,
                } => {
                    if deferred_branch_error.is_none() {
                        deferred_branch_error = Some(EngineError::new(format!(
                            "automatic mana cost requires an unresolved provider decision: {request_id}",
                        )));
                    }
                    continue;
                }
            };
            for result in postcost {
                let mut declaration = action.clone();
                declaration
                    .decisions
                    .insert("manaDeclaredOutput".into(), json!(symbols));
                declaration
                    .decisions
                    .insert("manaProduced".into(), json!(result.symbols));
                if let Some(identity) = Self::tracked_zone_identity(source) {
                    declaration
                        .decisions
                        .insert("manaSourceIncarnation".into(), json!(identity));
                }
                let mut key = declaration.clone();
                key.id.clear();
                key.label.clear();
                key.decisions.remove("manaDeclaredOutput");
                let key = serde_json::to_string(&key)
                    .map_err(|error| EngineError::new(error.to_string()))?;
                if seen.insert(key) {
                    let commuting_rank = (fixed_world
                        && p == player_index
                        && fixed_production(&result, source, FixedProduction::Commuting))
                    .then_some(c);
                    every_choice_once_per_source &= p == player_index
                        && fixed_production(&result, source, FixedProduction::OncePerSource);
                    let spendable = produced_mana_can_pay(
                        &result.spend_restriction,
                        spending_card,
                        ability_source,
                        spending_source_zone,
                    );
                    let pure = origin
                        .as_ref()
                        .and_then(|origin| origin.program(source))
                        .is_none_or(|rule| {
                            mana_ability_execution::automatic_payment_capability(rule).is_safe()
                        });
                    choices.push(OrderedManaChoice {
                        source_id: source_id.to_string(),
                        spendable_symbols: if spendable { result.symbols.len() } else { 0 },
                        cost_tier: mana_payment::mana_cost_tier(&result, pure),
                        choice: result,
                        declaration,
                        commuting_rank,
                    });
                }
            }
        }
        // No producer outside `choices` can become usable: every other mana
        // ability of the player is a fixed-output producer or already tapped.
        let closed_production = fixed_world
            && deferred_branch_error.is_none()
            && every_choice_once_per_source
            && shadow.mana_abilities_are_once_per_source(player, excluded_sources);
        Ok(OrderedManaState {
            available_mana,
            available_mana_cant_be_countered_indices,
            available_life,
            choices,
            deferred_branch_error,
            progress_key,
            closed_production,
        })
    }
}

impl GameEngine {
    /// Public callers own the shared outer checkpoint. Ordered source actions
    /// pay/resolve in receipt order; final spell mana is consumed afterward.
    /// The old pure route keeps its historical pool-before ordering.
    pub(super) fn apply_ordered_mana_payment(
        &mut self,
        player_index: usize,
        action: &LegalAction,
    ) -> Result<Vec<CardInstance>, EngineError> {
        let entries = action
            .decisions
            .get("manaPayment")
            .and_then(Value::as_array)
            .ok_or_else(|| EngineError::new("ordered mana payment has no receipt program"))?;
        let mut phyrexian_life = 0_i32;
        let mut expected_pool_symbols = None;
        for entry in entries {
            match value_kind(entry) {
                Some("manaPaymentMetadata") => {
                    if expected_pool_symbols.is_some() {
                        return Err(EngineError::new(
                            "ordered mana payment has duplicate metadata",
                        ));
                    }
                    expected_pool_symbols = Some(entry["manaPoolSymbols"].clone());
                }
                Some("phyrexianManaPayment") => {
                    let amount = integer_value(&entry["lifePaid"])
                        .filter(|amount| *amount >= 0)
                        .ok_or_else(|| EngineError::new("invalid ordered phyrexian life amount"))?;
                    phyrexian_life = phyrexian_life.checked_add(amount).ok_or_else(|| {
                        EngineError::new("ordered phyrexian life payment overflow")
                    })?;
                }
                _ => {
                    let declaration = granted_mana_program::ordered_receipt_declaration(
                        entry,
                        &action.player_id,
                    )?;
                    self.apply_mana_ability_action(
                        player_index,
                        &declaration,
                        &mut mana_postcost_preview::UndeclaredPreviewChoice::default(),
                    )?;
                }
            }
        }
        let indices = action
            .decisions
            .get("manaPoolPayment")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|value| {
                value
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .ok_or_else(|| EngineError::new("ordered pool payment has an invalid index"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if indices.iter().copied().collect::<BTreeSet<_>>().len() != indices.len() {
            return Err(EngineError::new(
                "ordered pool payment has duplicate indices",
            ));
        }
        let actual_symbols = indices
            .iter()
            .map(|index| {
                self.state.players[player_index]
                    .mana_pool
                    .get(*index)
                    .map(|mana| mana.symbol.clone())
                    .ok_or_else(|| EngineError::new("ordered pool payment is no longer available"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if expected_pool_symbols.as_ref() != Some(&json!(actual_symbols)) {
            return Err(EngineError::new(
                "ordered final pool symbols do not match the payment receipt",
            ));
        }
        if self.state.players[player_index].life < phyrexian_life {
            return Err(EngineError::new(
                "ordered final phyrexian life payment is no longer affordable",
            ));
        }
        let mut removal = indices;
        removal.sort_unstable();
        for index in removal.into_iter().rev() {
            self.state.players[player_index].mana_pool.remove(index);
        }
        if phyrexian_life > 0 {
            self.state.players[player_index].life -= phyrexian_life;
            self.record_event(
                "lifePaid",
                Some(action.player_id.clone()),
                action.card_instance_id.clone(),
                json!({"amount":phyrexian_life,"reason":"phyrexianMana"}),
            );
        }
        // Each immediate activation already published its tap receipt once.
        Ok(Vec::new())
    }
}

/// A mana ability automatic payment may activate in order although it does
/// more than add mana: no activation decision, and every followup only
/// damages its controller or makes them lose life (Ancient Tomb, City of
/// Brass). A followup the player may want to choose, such as gaining life
/// or drawing, keeps the ability explicit.
fn automatic_drawback_producer(rule: &Value) -> bool {
    let controller = |player: &Value| {
        value_kind(player) == Some("controllerOf") && value_kind(&player["object"]) == Some("self")
    };
    mana_ability_execution::automatic_payment_capability(rule)
        == mana_ability_execution::AutomaticManaPaymentCapability::NeedsOrderedExecution
        && rule["costs"].as_array().into_iter().flatten().all(|cost| {
            !matches!(
                value_kind(cost),
                Some("putCounters" | "putCountersOnSource")
            )
        })
        && mana_ability_execution::followup_effects(rule).all(|effect| match value_kind(effect) {
            Some("dealDamage") => controller(&effect["recipient"]),
            Some("loseLife") => controller(&effect["player"]),
            _ => false,
        })
}
