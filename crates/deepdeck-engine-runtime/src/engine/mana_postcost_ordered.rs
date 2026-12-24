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
    /// The keywords each pool unit grants the spell it pays for.
    pub available_mana_spent_keywords: BTreeMap<usize, Vec<String>>,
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
    /// Its costs tap and/or sacrifice the source itself and may pay a fixed
    /// amount of life or remove counters from the source, and after adding
    /// its mana it may deal a fixed amount of damage to its controller or
    /// sacrifice the source on a condition of its own (Lotus Petal, Eldrazi
    /// Spawn, Ancient Tomb, Mana Confluence, Sandstone Needle). It can be
    /// activated at most once, adds no producer and changes no output, but
    /// it changes the world, so it does not commute. Paying life or removing
    /// the source's own counters can only leave a producer unable to pay
    /// its own cost, so counting every such producer stays an upper bound of
    /// what the sources can make.
    ///
    /// With `mana_costs`, its costs may also include a fixed mana cost: a
    /// filter (Giant's Boulder's `{1}, {T}: Add one mana of any color`). The
    /// bound then counts only what it adds beyond the mana it spends
    /// (`closed_production_cannot_pay`). Only a world where no static
    /// ability changes activation costs admits it, since the bound reads the
    /// printed cost, and only the root bound (`ordered_payment_is_unreachable`),
    /// which reads every source's plan: inside the search a filter is not
    /// among the declared activations until mana can pay its cost, so a
    /// world with an untapped filter stays open there.
    ///
    /// `root` marks the root bound, which also admits one mana of a color the
    /// state fixes for the whole payment: the commander's color identity
    /// (Arcane Signet, CR 903.4) or a color an opponent's land could produce
    /// (Exotic Orchard). No ability activated while paying changes either.
    /// It also admits a choice among literal outputs (Glacial Fortress).
    OncePerSource { mana_costs: bool, root: bool },
}

/// A mana ability whose output is fixed by its own program: a literal mana
/// string or one color of choice (CR 106.1, 605.1a), with no life or mana
/// cost. An intrinsic land ability (no program) is `{T}: Add` one fixed
/// symbol (CR 305.6).
fn fixed_production(choice: &ManaChoice, source: &CardInstance, scope: FixedProduction) -> bool {
    if (choice.life_cost != 0 && scope == FixedProduction::Commuting)
        || (choice.sacrifices_source && scope == FixedProduction::Commuting)
        || (!choice.activation_requirement.is_empty()
            && !matches!(
                scope,
                FixedProduction::OncePerSource {
                    mana_costs: true,
                    ..
                }
            ))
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
    let pay_life = |cost: &Value| {
        value_kind(cost) == Some("payLife")
            && only_keys(cost, &["kind", "amount", "player"])
            && integer_value(&cost["amount"]).is_some()
            && cost.get("player").is_none_or(|player| {
                value_kind(player) == Some("abilityController") || controller_of_self(player)
            })
    };
    let fixed_mana_cost = |cost: &Value| {
        value_kind(cost) == Some("payMana")
            && only_keys(cost, &["kind", "manaCost"])
            && cost["manaCost"]
                .as_str()
                .and_then(parse_mana_requirement)
                .is_some()
    };
    let remove_own_counters = |cost: &Value| {
        value_kind(cost) == Some("removeCounters")
            && only_keys(cost, &["kind", "count", "counter", "permanent"])
            && integer_value(&cost["count"]).is_some()
            && cost["counter"].is_string()
            && self_object(&cost["permanent"])
    };
    // Sandstone Needle: "If there are no depletion counters on this land,
    // sacrifice it." It reads and changes only the source itself.
    let sacrifice_self_if_own = |effect: &Value| {
        let only_sacrifice_self = |branch: &Value| {
            branch
                .as_array()
                .is_some_and(|effects| effects.iter().all(sacrifice_self))
        };
        value_kind(effect) == Some("conditional")
            && only_keys(effect, &["kind", "condition", "then", "else"])
            && value_kind(&effect["condition"]) == Some("objectMatchesFilter")
            && self_object(&effect["condition"]["object"])
            && only_sacrifice_self(&effect["then"])
            && effect.get("else").is_none_or(only_sacrifice_self)
    };
    let costs_supported = match scope {
        FixedProduction::Commuting => matches!(costs, [cost] if tap_self(cost)),
        // A cost taps or sacrifices the source, so it is paid once; any
        // other cost is a fixed life payment or removes counters from the
        // source itself.
        FixedProduction::OncePerSource { mana_costs, .. } => {
            matches!(costs.len(), 1..=3)
                && costs
                    .iter()
                    .any(|cost| tap_self(cost) || sacrifice_self(cost))
                && costs.iter().all(|cost| {
                    tap_self(cost)
                        || sacrifice_self(cost)
                        || pay_life(cost)
                        || remove_own_counters(cost)
                        || (mana_costs && fixed_mana_cost(cost))
                })
        }
    };
    let followups_supported = match scope {
        FixedProduction::Commuting => followups.is_empty(),
        FixedProduction::OncePerSource { .. } => followups
            .iter()
            .all(|effect| damage_to_controller(effect) || sacrifice_self_if_own(effect)),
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
                && only_keys(mana, &["kind", "amount", "spendRestriction"]))
            // "{T}: Add {W} or {U}.": a choice among printed outputs reads
            // nothing of the world, so it is as fixed as a color choice.
            || (value_kind(mana) == Some("chooseOne")
                && only_keys(mana, &["kind", "options"])
                && mana["options"].as_array().is_some_and(|options| {
                    !options.is_empty()
                        && options.iter().all(|option| {
                            option.as_str().and_then(parse_mana_requirement).is_some()
                        })
                }))
            || (matches!(scope, FixedProduction::OncePerSource { root: true, .. })
                && matches!(
                    value_kind(mana),
                    Some("chooseCommanderColor" | "manaColorsLandsOpponentsControlCouldProduce")
                )
                && mana["amount"].as_u64().is_some()
                && only_keys(mana, &["kind", "amount"])))
}

/// Whether activating `choice` taps its source: a program with a tap cost,
/// or an intrinsic land ability (`{T}: Add`, CR 305.6).
fn choice_taps_its_source(choice: &ManaChoice, source: &CardInstance) -> bool {
    match choice.program(source) {
        Some(rule) => rule["costs"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|cost| value_kind(cost) == Some("tap")),
        None => choice.origin.is_none() && choice.intrinsic_symbols.is_some(),
    }
}

/// `mana_abilities_are_once_per_source` for one permanent.
fn mana_abilities_are_once_per_source_of(
    permanent: &CardInstance,
    mana_costs: bool,
    root: bool,
) -> bool {
    permanent.definition.printed_rules().iter().all(|rule| {
        value_kind(rule) != Some("manaAbility")
            || fixed_production_rule(rule, FixedProduction::OncePerSource { mana_costs, root })
            || (permanent.tapped
                && rule["costs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|cost| value_kind(cost) == Some("tap")))
    })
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

    /// Whether no mana activation can change what any producer of the paying
    /// player outputs: no world-dependent production modifier (see
    /// `requires_ordered_mana_payment`), no granted producer that can reach
    /// that player's permanents, no land mana replacement and no extra mana
    /// on a land tap. Only then do fixed tap producers commute.
    fn ordered_production_world_is_fixed(&self, player_index: usize) -> bool {
        !self.mana_production_requires_postcost(None)
            && !self.has_granted_mana_programs_reaching(player_index)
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
        mana_costs: bool,
    ) -> bool {
        player
            .battlefield
            .iter()
            .filter(|permanent| !excluded_sources.contains(&permanent.instance_id))
            .all(|permanent| mana_abilities_are_once_per_source_of(permanent, mana_costs, true))
    }

    /// Whether every activation cost is the printed one: no static ability
    /// on the battlefield reduces or otherwise modifies activation costs
    /// (CR 602.2b), granted ones included, so a mana ability's printed mana cost is what its
    /// activation spends. Only then may a filter join the closed bound.
    fn activation_costs_are_printed(&self) -> bool {
        !self
            .battlefield_static_modifiers()
            .iter()
            .any(|(_, modifier)| {
                matches!(
                    value_kind(modifier),
                    Some("modifyActivationCost" | "reduceActivationCost")
                )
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
        memo: Option<&std::cell::RefCell<OrderedProjectionMemo>>,
    ) -> bool {
        let Some(player) = self.state.players.get(player_index) else {
            return false;
        };
        let mana_costs = self.activation_costs_are_printed();
        if !self.ordered_production_world_is_fixed(player_index)
            || !self.mana_abilities_are_once_per_source(player, excluded_sources, mana_costs)
        {
            return false;
        }
        // The same producer plans as the search's root projection.
        let context =
            mana_projection_context::ManaProjectionContext::for_value_interpretation(self);
        let mut outputs = Vec::new();
        // A filter's cost may be paid with mana this payment cannot spend
        // (a creature-only `{G}` paying a creature's filter): only when
        // every unit is spendable here does that cost take a counted unit.
        let mut every_unit_spendable = player.mana_pool.iter().all(|mana| {
            mana_pool_entry_can_pay(mana, spending_card, ability_source, spending_source_zone)
        });
        for permanent in player
            .battlefield
            .iter()
            .filter(|permanent| !excluded_sources.contains(&permanent.instance_id))
        {
            // An unsupported producer is the search's to report. A plan
            // admits every spend restriction, so it does not depend on the
            // payment and one discovery frame reads it once per source.
            let cached = memo.and_then(|memo| {
                memo.borrow()
                    .root_plans
                    .get(&(player_index, permanent.instance_id.clone()))
                    .cloned()
            });
            let plan = match cached {
                Some(plan) => plan,
                None => {
                    let plan = self
                        .ordered_mana_activation_plan(permanent, None, &context)
                        .ok()
                        .map(mana_checked_discovery::CheckedManaActivationPlan::into_activation_choices);
                    if let Some(memo) = memo {
                        memo.borrow_mut()
                            .root_plans
                            .insert((player_index, permanent.instance_id.clone()), plan.clone());
                    }
                    plan
                }
            };
            let Some(plan) = plan else {
                return false;
            };
            for choice in plan {
                // A tapped permanent's tap ability cannot be activated: no
                // producer here untaps anything (as in
                // `mana_abilities_are_once_per_source_of`). A tapped
                // Cloudpost's "{C} for each Locus" adds nothing.
                if permanent.tapped && choice_taps_its_source(&choice, permanent) {
                    continue;
                }
                if !fixed_production(
                    &choice,
                    permanent,
                    FixedProduction::OncePerSource {
                        mana_costs,
                        root: true,
                    },
                ) {
                    return false;
                }
                if produced_mana_can_pay(
                    &choice.spend_restriction,
                    spending_card,
                    ability_source,
                    spending_source_zone,
                ) {
                    outputs.push((
                        permanent.instance_id.as_str(),
                        mana_payment::mana_units_spent(&choice.activation_requirement),
                        choice.symbols,
                    ));
                } else {
                    every_unit_spendable = false;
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
            outputs.iter().map(|(source, spent, symbols)| {
                let spent = if every_unit_spendable { *spent } else { 0 };
                (*source, symbols.as_slice(), spent)
            }),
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
        memo: Option<&std::cell::RefCell<OrderedProjectionMemo>>,
    ) -> Result<OrderedManaState, EngineError> {
        let spending = OrderedSpending {
            excluded_sources,
            spending_card,
            ability_source,
            spending_source_zone,
        };
        // A world is `self` after the prefix's activations: its projection
        // does not depend on the payment being planned, so every search of
        // this discovery frame shares it.
        let Some(memo) = memo else {
            let shadow = self.ordered_prefix_world(player_index, prefix, cache)?;
            return shadow.project_ordered_mana_world_directly(player_index, &spending);
        };
        let key = ordered_prefix_key(player_index, prefix)?;
        let cached = memo.borrow().projections.get(&key).cloned();
        let projection = match cached {
            Some(projection) => projection,
            None => {
                let shadow = self.ordered_prefix_world(player_index, prefix, cache)?;
                let projection = shadow
                    .project_ordered_mana_world_for(player_index, &BTreeSet::new(), false)
                    .ok()
                    .map(std::rc::Rc::new);
                let mut memo = memo.borrow_mut();
                // A search that exhausts its budget must not hold its whole
                // tree for the rest of the frame.
                if memo.projections.len() < MAX_MEMOIZED_PROJECTIONS {
                    memo.projections.insert(key, projection.clone());
                }
                projection
            }
        };
        match projection {
            Some(projection) => projection.state_for(&spending),
            // Only a projection of this payment's sources orders its
            // failures as the direct search does.
            None => self
                .ordered_prefix_world(player_index, prefix, cache)?
                .project_ordered_mana_world_directly(player_index, &spending),
        }
    }

    /// `self` after the prefix's activations, built from the longest
    /// cached path this prefix extends.
    fn ordered_prefix_world<'w>(
        &'w self,
        player_index: usize,
        prefix: &[ManaActivation],
        cache: &'w mut OrderedWorldCache,
    ) -> Result<&'w GameEngine, EngineError> {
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
        Ok(cache.worlds.last().map_or(self, |(_, world)| world))
    }

    /// The resources and next activations of one projected world (`self`)
    /// for one payment, computed for that payment alone.
    fn project_ordered_mana_world_directly(
        &self,
        player_index: usize,
        spending: &OrderedSpending<'_>,
    ) -> Result<OrderedManaState, EngineError> {
        self.project_ordered_mana_world_for(player_index, spending.excluded_sources, true)?
            .state_for(spending)
    }

    /// Projects the activations of the sources outside `excluded_sources`.
    /// With `stop_at_failure`, the first failing producer plan or
    /// declaration fails the projection, in battlefield and declaration
    /// order. Without it, the projection reads every source for a memo that
    /// any payment can filter: a failing plan or declaration is recorded
    /// with its source, and any other failure fails the projection.
    fn project_ordered_mana_world_for(
        &self,
        player_index: usize,
        excluded_sources: &BTreeSet<String>,
        stop_at_failure: bool,
    ) -> Result<OrderedWorldProjection, EngineError> {
        let shadow = self;
        let player = shadow
            .state
            .players
            .get(player_index)
            .ok_or_else(|| EngineError::new("ordered mana projection player is missing"))?;
        let fixed_world = shadow.ordered_production_world_is_fixed(player_index);
        let context =
            mana_projection_context::ManaProjectionContext::for_value_interpretation(shadow);
        // Each source's certified producers, read once for this world: the
        // declarations below look their producer up in the same plan. The
        // ordered planner admits every spend restriction
        // (`allow_unassigned_restriction`), so a plan never depends on the
        // spell or ability being paid; spendability is applied per payment.
        let mut plans = BTreeMap::<String, Vec<ManaChoice>>::new();
        let mut source_failures = Vec::new();
        let declared = shadow.try_mana_activation_actions_with(
            player_index,
            &mut |source| {
                if excluded_sources.contains(&source.instance_id) {
                    return Ok(Vec::new());
                }
                match shadow
                    .ordered_mana_activation_plan(source, None, &context)
                    .map(mana_checked_discovery::CheckedManaActivationPlan::into_activation_choices)
                {
                    Ok(choices) => {
                        plans.insert(source.instance_id.clone(), choices.clone());
                        Ok(choices)
                    }
                    Err(error) if stop_at_failure => Err(error),
                    Err(error) => {
                        source_failures.push((source.instance_id.clone(), error));
                        Ok(Vec::new())
                    }
                }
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
        let mut entries = Vec::new();
        let mut seen = BTreeSet::new();
        for action in declared {
            let source_id = action
                .card_instance_id
                .as_deref()
                .ok_or_else(|| EngineError::new("ordered mana declaration has no source"))?;
            let entry = shadow.project_ordered_mana_declaration(
                player_index,
                fixed_world,
                &action,
                source_id,
                &plans,
                &context,
                &mut seen,
            );
            match entry {
                Ok(projected) => entries.extend(projected),
                Err(error) if stop_at_failure => return Err(error),
                Err(error) => entries.push(ProjectedManaEntry::Failed {
                    source_id: source_id.to_string(),
                    error,
                }),
            }
        }
        // `mana_abilities_are_once_per_source`, per permanent.
        let open_producers = player
            .battlefield
            .iter()
            .filter(|permanent| !mana_abilities_are_once_per_source_of(permanent, false, false))
            .map(|permanent| permanent.instance_id.clone())
            .collect();
        Ok(OrderedWorldProjection {
            pool: player.mana_pool.clone(),
            life: player.life,
            fixed_world,
            source_failures,
            entries,
            open_producers,
        })
    }

    /// The postcost choices of one declared activation (see
    /// `project_ordered_mana_world_for`).
    #[allow(clippy::too_many_arguments)]
    fn project_ordered_mana_declaration(
        &self,
        player_index: usize,
        fixed_world: bool,
        action: &LegalAction,
        source_id: &str,
        plans: &BTreeMap<String, Vec<ManaChoice>>,
        context: &mana_projection_context::ManaProjectionContext<'_>,
        seen: &mut BTreeSet<String>,
    ) -> Result<Vec<ProjectedManaEntry>, EngineError> {
        let shadow = self;
        let (p, c) = shadow
            .permanent_position(source_id)
            .ok_or_else(|| EngineError::new("ordered mana declaration source is absent"))?;
        let source = &shadow.state.players[p].battlefield[c];
        let origin = granted_mana_program::declared_origin(action)?;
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
                .ordered_mana_activation_plan(source, None, context)?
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
            .postcost_choices_for_declared_action(action, &declaration_choice)?
        {
            mana_postcost_preview::PostcostManaPreview::Complete(choices) => choices,
            mana_postcost_preview::PostcostManaPreview::DeferredNeedsProvider { request_id } => {
                return Ok(vec![ProjectedManaEntry::Deferred {
                    source_id: source_id.to_string(),
                    error: EngineError::new(format!(
                        "automatic mana cost requires an unresolved provider decision: {request_id}",
                    )),
                }]);
            }
        };
        let mut entries = Vec::new();
        for result in postcost {
            // An activation that adds no mana (Chrome Mox with nothing
            // imprinted, CR 106.5) pays nothing, and an ordered receipt
            // without mana is rejected on execution: never plan one.
            if result.symbols.is_empty() {
                continue;
            }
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
            let key =
                serde_json::to_string(&key).map_err(|error| EngineError::new(error.to_string()))?;
            if seen.insert(key) {
                let commuting_rank = (fixed_world
                    && p == player_index
                    && fixed_production(&result, source, FixedProduction::Commuting))
                .then_some(c);
                let once_per_source = p == player_index
                    && fixed_production(
                        &result,
                        source,
                        FixedProduction::OncePerSource {
                            mana_costs: false,
                            root: false,
                        },
                    );
                let pure = origin
                    .as_ref()
                    .and_then(|origin| origin.program(source))
                    .is_none_or(|rule| {
                        mana_ability_execution::automatic_payment_capability(rule).is_safe()
                    });
                entries.push(ProjectedManaEntry::Choice {
                    source_id: source_id.to_string(),
                    cost_tier: mana_payment::mana_cost_tier(&result, pure),
                    choice: result,
                    declaration,
                    commuting_rank,
                    once_per_source,
                });
            }
        }
        Ok(entries)
    }
}

/// The payment an ordered projection is read for.
pub(super) struct OrderedSpending<'s> {
    excluded_sources: &'s BTreeSet<String>,
    spending_card: Option<&'s CardDefinition>,
    ability_source: Option<&'s CardDefinition>,
    spending_source_zone: Option<&'s str>,
}

/// How many projected worlds one discovery frame keeps.
const MAX_MEMOIZED_PROJECTIONS: usize = 512;

/// Payment-independent projections of the worlds reached from one
/// immutable state, keyed by player and activation prefix. `None` marks a
/// world only a direct projection can read.
#[derive(Default)]
pub(super) struct OrderedProjectionMemo {
    projections: BTreeMap<(usize, Vec<String>), Option<std::rc::Rc<OrderedWorldProjection>>>,
    /// Each source's producer plan in the state itself (`None` when it
    /// fails), keyed by player and source.
    root_plans: BTreeMap<(usize, String), Option<Vec<ManaChoice>>>,
    /// Each payment (ordered or not) searched in the state itself.
    payments: BTreeMap<OrderedPaymentKey, Result<Option<ManaPayment>, EngineError>>,
}

impl OrderedProjectionMemo {
    pub(super) fn payment(
        &self,
        key: &OrderedPaymentKey,
    ) -> Option<Result<Option<ManaPayment>, EngineError>> {
        self.payments.get(key).cloned()
    }

    pub(super) fn record_payment(
        &mut self,
        key: OrderedPaymentKey,
        payment: Result<Option<ManaPayment>, EngineError>,
    ) {
        self.payments.insert(key, payment);
    }
}

/// Everything a payment search reads besides the state: the
/// player, the requirement, the excluded sources, and the spell, ability
/// and zone the mana is spent for (cards by content, never by address).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct OrderedPaymentKey {
    player_index: usize,
    requirement: String,
    excluded_sources: BTreeSet<String>,
    spending_card: Option<String>,
    ability_source: Option<String>,
    spending_source_zone: Option<String>,
}

impl OrderedPaymentKey {
    pub(super) fn new(
        player_index: usize,
        requirement: &ManaRequirement,
        excluded_sources: &BTreeSet<String>,
        spending_card: Option<&CardDefinition>,
        ability_source: Option<&CardDefinition>,
        spending_source_zone: Option<&str>,
    ) -> Result<Self, EngineError> {
        let card = |card: Option<&CardDefinition>| {
            card.map(serde_json::to_string)
                .transpose()
                .map_err(|error| EngineError::new(error.to_string()))
        };
        Ok(Self {
            player_index,
            requirement: format!("{requirement:?}"),
            excluded_sources: excluded_sources.clone(),
            spending_card: card(spending_card)?,
            ability_source: card(ability_source)?,
            spending_source_zone: spending_source_zone.map(ToOwned::to_owned),
        })
    }
}

fn ordered_prefix_key(
    player_index: usize,
    prefix: &[ManaActivation],
) -> Result<(usize, Vec<String>), EngineError> {
    let declarations = prefix
        .iter()
        .map(|activation| {
            let declaration = activation.declaration.as_deref().ok_or_else(|| {
                EngineError::new("ordered mana prefix is missing its activation declaration")
            })?;
            serde_json::to_string(declaration).map_err(|error| EngineError::new(error.to_string()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok((player_index, declarations))
}

enum ProjectedManaEntry {
    Choice {
        source_id: String,
        choice: ManaChoice,
        declaration: LegalAction,
        commuting_rank: Option<usize>,
        once_per_source: bool,
        cost_tier: u8,
    },
    /// A producer whose cost needs a provider decision.
    Deferred {
        source_id: String,
        error: EngineError,
    },
    /// A declaration whose projection failed.
    Failed {
        source_id: String,
        error: EngineError,
    },
}

impl ProjectedManaEntry {
    fn source_id(&self) -> &str {
        match self {
            Self::Choice { source_id, .. }
            | Self::Deferred { source_id, .. }
            | Self::Failed { source_id, .. } => source_id,
        }
    }
}

pub(super) struct OrderedWorldProjection {
    pool: Vec<FloatingMana>,
    life: i32,
    fixed_world: bool,
    /// Sources whose producer plan failed, in battlefield order.
    source_failures: Vec<(String, EngineError)>,
    entries: Vec<ProjectedManaEntry>,
    /// Permanents with a mana ability that is not a fixed once-per-source
    /// producer of an untapped permanent.
    open_producers: Vec<String>,
}

impl OrderedWorldProjection {
    /// The state one payment sees: the excluded sources' activations
    /// removed, and the pool and outputs it may spend.
    fn state_for(&self, spending: &OrderedSpending<'_>) -> Result<OrderedManaState, EngineError> {
        let admitted = |source_id: &str| !spending.excluded_sources.contains(source_id);
        if let Some((_, error)) = self
            .source_failures
            .iter()
            .find(|(source_id, _)| admitted(source_id))
        {
            // A plan failure fails the direct projection at that source,
            // before any declaration is examined.
            return Err(error.clone());
        }
        let mut choices = Vec::new();
        let mut every_choice_once_per_source = true;
        let mut deferred_branch_error = None;
        for entry in self
            .entries
            .iter()
            .filter(|entry| admitted(entry.source_id()))
        {
            match entry {
                ProjectedManaEntry::Choice {
                    source_id,
                    choice,
                    declaration,
                    commuting_rank,
                    once_per_source,
                    cost_tier,
                } => {
                    every_choice_once_per_source &= *once_per_source;
                    let spendable = produced_mana_can_pay(
                        &choice.spend_restriction,
                        spending.spending_card,
                        spending.ability_source,
                        spending.spending_source_zone,
                    );
                    choices.push(OrderedManaChoice {
                        source_id: source_id.clone(),
                        spendable_symbols: if spendable { choice.symbols.len() } else { 0 },
                        cost_tier: *cost_tier,
                        choice: choice.clone(),
                        declaration: declaration.clone(),
                        commuting_rank: *commuting_rank,
                    });
                }
                ProjectedManaEntry::Deferred { error, .. } => {
                    if deferred_branch_error.is_none() {
                        deferred_branch_error = Some(error.clone());
                    }
                }
                ProjectedManaEntry::Failed { error, .. } => return Err(error.clone()),
            }
        }
        let available_mana = self
            .pool
            .iter()
            .enumerate()
            .filter(|(_, mana)| {
                mana_pool_entry_can_pay(
                    mana,
                    spending.spending_card,
                    spending.ability_source,
                    spending.spending_source_zone,
                )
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
                self.pool[*index]
                    .spend_restriction
                    .as_ref()
                    .is_some_and(|restriction| {
                        super::mana_retention::makes_spell_uncounterable(
                            restriction,
                            spending.spending_card,
                        )
                    })
                    .then_some(*index)
            })
            .collect();
        let available_mana_spent_keywords = available_mana
            .iter()
            .filter_map(|(index, _, _)| {
                let keywords = self.pool[*index]
                    .spend_restriction
                    .as_ref()
                    .map(|restriction| {
                        super::mana_retention::spent_on_spell_keywords(
                            restriction,
                            spending.spending_card,
                        )
                    })
                    .unwrap_or_default();
                (!keywords.is_empty()).then_some((*index, keywords))
            })
            .collect();
        // No producer outside `choices` can become usable: every other mana
        // ability of the player is a fixed-output producer or already tapped.
        let closed_production = self.fixed_world
            && deferred_branch_error.is_none()
            && every_choice_once_per_source
            && self
                .open_producers
                .iter()
                .all(|source_id| !admitted(source_id));
        Ok(OrderedManaState {
            available_mana,
            available_mana_cant_be_countered_indices,
            available_mana_spent_keywords,
            available_life: self.life,
            choices,
            deferred_branch_error,
            // The ordered kernel deliberately does not memoize worlds by
            // resource counts. Avoid a full GameState serialization solely
            // for an unused diagnostic key.
            progress_key: String::new(),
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
/// more than add mana: no activation decision, and every followup is a
/// forced drawback with nothing to choose. It damages its controller or
/// makes them lose life (Ancient Tomb, City of Brass), or sacrifices its
/// source, possibly under a condition (Sandstone Needle's last depletion
/// counter, CR 605.1a). A followup the player may want to choose, such as
/// gaining life or drawing, keeps the ability explicit.
fn automatic_drawback_producer(rule: &Value) -> bool {
    mana_ability_execution::automatic_payment_capability(rule)
        == mana_ability_execution::AutomaticManaPaymentCapability::NeedsOrderedExecution
        && rule["costs"].as_array().into_iter().flatten().all(|cost| {
            !matches!(
                value_kind(cost),
                Some("putCounters" | "putCountersOnSource")
            )
        })
        && mana_ability_execution::followup_effects(rule).all(forced_drawback)
}

fn forced_drawback(effect: &Value) -> bool {
    let this = |object: &Value| value_kind(object) == Some("self");
    let controller =
        |player: &Value| value_kind(player) == Some("controllerOf") && this(&player["object"]);
    let branch = |effects: &Value| {
        effects.is_null()
            || effects
                .as_array()
                .is_some_and(|effects| effects.iter().all(forced_drawback))
    };
    match value_kind(effect) {
        Some("dealDamage") => controller(&effect["recipient"]),
        Some("loseLife") => controller(&effect["player"]),
        Some("sacrificePermanent") => this(&effect["permanent"]),
        Some("sacrificeAbilitySource") => true,
        Some("conditional" | "conditionalEffect") => {
            branch(&effect["then"]) && branch(&effect["else"])
        }
        _ => false,
    }
}
