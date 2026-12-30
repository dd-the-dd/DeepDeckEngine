//! Ordered world-sensitive mana declarations and payment receipts.
//! A node's resources are the real pool/life after all preceding costs and
//! activations. Gross preview output is not treated as spendable net mana.
use super::*;

mod arithmetic;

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
    /// Equal for two activations of interchangeable permanents (see
    /// `interchangeable_permanents`): in closed production, when one of them
    /// leads to no payment, neither does the other.
    pub symmetry: Option<String>,
}

/// An output a producer outside the current declarations may still make: a
/// filter whose own mana cost nothing in the pool pays yet.
pub(super) struct DormantOutput {
    pub source_id: String,
    pub symbols: Vec<String>,
    /// The mana units its activation spends at least.
    pub spent: usize,
    pub cost_tier: u8,
    pub choice: ManaChoice,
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
    /// The whole pool, spendable or not: a multiset, but in pool order while
    /// a producer that spends mana remains, since its cost is paid from the
    /// first units able to pay it. In closed production two worlds reached by
    /// the same activations with the same pool and life offer the same
    /// continuations: those activations only tapped, sacrificed or paid with
    /// their own sources. Outside closed production it is no permission to
    /// equate worlds.
    pub pool_key: String,
    /// Every activation that can still follow is one of `choices` or makes
    /// one of `dormant_outputs`, once per source: no activation can add a
    /// producer or enlarge an output. The pool plus each source's largest
    /// spendable output then bounds all the mana any continuation can reach.
    pub closed_production: bool,
    pub dormant_outputs: Vec<DormantOutput>,
    /// A producer's mana cost may be paid with mana this payment cannot
    /// spend, so the bound may not subtract what a filter spends.
    pub every_unit_spendable: bool,
    /// Closed production where no activation pays mana or life: the pool
    /// after any activations is the initial one plus their outputs, whatever
    /// their order.
    pub order_free: bool,
}

impl OrderedManaState {
    /// A world in which nothing is paid and nothing follows.
    fn unpayable() -> Self {
        Self {
            available_mana: Vec::new(),
            available_mana_cant_be_countered_indices: Vec::new(),
            available_mana_spent_keywords: BTreeMap::new(),
            // Not even with life, for Phyrexian mana.
            available_life: -1,
            choices: Vec::new(),
            deferred_branch_error: None,
            pool_key: String::new(),
            closed_production: false,
            dormant_outputs: Vec::new(),
            every_unit_spendable: true,
            order_free: false,
        }
    }
}

#[cfg(test)]
thread_local! {
    static PROJECTED_MANA_WORLDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many game states this thread's ordered payment searches projected.
#[cfg(test)]
pub(super) fn projected_mana_worlds() -> usize {
    PROJECTED_MANA_WORLDS.with(std::cell::Cell::get)
}

#[cfg(test)]
thread_local! {
    static DERIVED_MANA_WORLDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static DERIVATION_CHECKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
fn derivation_is_checked() -> bool {
    DERIVATION_CHECKED.with(std::cell::Cell::get)
}

/// Runs `search` with every projection derived from its parent's compared to
/// the direct one, and returns how many were.
#[cfg(test)]
pub(super) fn check_derived_projections(search: impl FnOnce()) -> usize {
    DERIVED_MANA_WORLDS.with(|count| count.set(0));
    DERIVATION_CHECKED.with(|checked| checked.set(true));
    search();
    DERIVATION_CHECKED.with(|checked| checked.set(false));
    DERIVED_MANA_WORLDS.with(std::cell::Cell::get)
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
    /// printed cost. Inside the search a filter is not among the declared
    /// activations until mana can pay its cost: the bound counts it from its
    /// source's plan (`DormantOutput`).
    ///
    /// `root` marks the bounds, which also admit one mana of a color the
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
fn fixed_production(
    choice: &ManaChoice,
    source: &CardInstance,
    scope: FixedProduction,
    types_fixed: bool,
) -> bool {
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
        Some(rule) => fixed_production_rule(rule, scope, types_fixed),
        None => choice.origin.is_none() && choice.intrinsic_symbols.is_some(),
    }
}

/// A permanent filter that reads only card types and subtypes, and only
/// positively: a permanent that leaves can never add a match.
fn positive_type_filter(filter: &Value) -> bool {
    match value_kind(filter) {
        Some("cardTypeContains" | "subtypeContains") => {
            filter["value"].is_string() && filter.as_object().is_some_and(|m| m.len() == 2)
        }
        Some("and" | "or") => {
            filter.as_object().is_some_and(|m| m.len() == 2)
                && filter["operands"].as_array().is_some_and(|operands| {
                    !operands.is_empty() && operands.iter().all(positive_type_filter)
                })
        }
        _ => false,
    }
}

/// `the number of TYPE permanents (you control)`: tapping changes nothing of
/// it and a departure can only lower it, while
/// `GameEngine::permanent_types_are_fixed` holds.
fn shrinking_count(expression: &Value) -> bool {
    value_kind(expression) == Some("countPermanents")
        && positive_type_filter(&expression["where"])
        && expression.as_object().is_some_and(|fields| {
            fields.iter().all(|(key, value)| match key.as_str() {
                "kind" | "where" => true,
                "player" => {
                    value_kind(value) == Some("abilityController")
                        || (value_kind(value) == Some("controllerOf")
                            && value_kind(&value["object"]) == Some("self"))
                }
                "allPlayers" | "excludeSource" => value.is_boolean(),
                _ => false,
            })
        })
}

/// A condition that holds while such counts are large enough: once false it
/// stays false for the whole payment.
fn shrinking_condition(condition: &Value) -> bool {
    match value_kind(condition) {
        Some("compare") => {
            matches!(condition["operator"].as_str(), Some(">=" | ">"))
                && shrinking_count(&condition["left"])
                && integer_value(&condition["right"]).is_some()
        }
        Some("and" | "or") => condition["operands"].as_array().is_some_and(|operands| {
            !operands.is_empty() && operands.iter().all(shrinking_condition)
        }),
        _ => false,
    }
}

/// An amount nothing a payment does can enlarge: such a count, or the
/// counters on the source itself (Everflowing Chalice), since no producer
/// admitted beside it puts any.
fn settled_amount(expression: &Value) -> bool {
    shrinking_count(expression)
        || (value_kind(expression) == Some("countCounters")
            && value_kind(&expression["object"]) == Some("self")
            && expression["counter"].is_string()
            && expression
                .as_object()
                .is_some_and(|fields| fields.len() == 3))
}

/// `{C} for each Locus on the battlefield`, `{C}. If you control ..., add
/// {C}{C}{C} instead`: the output evaluated now holds every output any later
/// moment of the payment gives.
fn shrinking_output(mana: &Value) -> bool {
    match value_kind(mana) {
        Some("fixedMana") => {
            mana["symbol"].is_string()
                && settled_amount(&mana["amount"])
                && mana.as_object().is_some_and(|fields| fields.len() == 3)
        }
        Some("conditionalMana") => {
            let symbols = |value: &Value| {
                value
                    .as_str()
                    .filter(|text| parse_mana_requirement(text).is_some())
                    .map(parse_mana_symbols)
            };
            let (Some(mut larger), Some(smaller)) =
                (symbols(&mana["then"]), symbols(&mana["else"]))
            else {
                return false;
            };
            shrinking_condition(&mana["condition"])
                && mana.as_object().is_some_and(|fields| fields.len() == 4)
                && smaller.iter().all(|symbol| {
                    larger
                        .iter()
                        .position(|candidate| candidate == symbol)
                        .map(|index| larger.swap_remove(index))
                        .is_some()
                })
        }
        _ => false,
    }
}

/// The program half of `fixed_production`. Outputs and activation conditions
/// that count permanents are fixed only when permanents keep their types
/// (`types_fixed`, see `GameEngine::permanent_types_are_fixed`).
fn fixed_production_rule(rule: &Value, scope: FixedProduction, types_fixed: bool) -> bool {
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
    // Lion's Eye Diamond: no output or condition admitted here reads a hand.
    let discard_hand = |cost: &Value| {
        value_kind(cost) == Some("discardHand") && only_keys(cost, &["kind", "player"])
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
                        || discard_hand(cost)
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
        && only_keys(
            rule,
            &["kind", "source", "costs", "effects", "activationCondition"],
        )
        && rule
            .get("activationCondition")
            .is_none_or(|condition| types_fixed && shrinking_condition(condition))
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
            || (types_fixed && shrinking_output(mana))
            // Chrome Mox: nothing a payment does changes the linked card.
            || (value_kind(mana) == Some("linkedExiledCardColors")
                && mana["amount"].as_u64().is_some()
                && only_keys(mana, &["kind", "amount", "object"]))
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

/// Whether a granted mana ability is a fixed once-per-source producer.
pub(super) fn granted_program_is_fixed(rule: &Value) -> bool {
    fixed_production_rule(
        rule,
        FixedProduction::OncePerSource {
            mana_costs: false,
            root: true,
        },
        false,
    )
}

/// Whether activating `choice` taps its source: a program with `{T}`,
/// or an intrinsic land ability (`{T}: Add`, CR 305.6).
fn choice_taps_its_source(choice: &ManaChoice, source: &CardInstance) -> bool {
    match choice.program(source) {
        Some(rule) => rule_taps_its_source(rule),
        None => choice.origin.is_none() && choice.intrinsic_symbols.is_some(),
    }
}

/// Whether the ordered planner reads every mana ability of this permanent,
/// one with a followup being executed in order; otherwise it reads those an
/// automatic payment activates (`GameEngine::ordered_mana_activation_plan`).
fn has_ordered_followup(permanent: &CardInstance) -> bool {
    permanent
        .definition
        .printed_rules()
        .iter()
        .filter(|rule| value_kind(rule) == Some("manaAbility"))
        .any(automatic_drawback_producer)
}

/// `mana_abilities_are_once_per_source` for one permanent. An ability of
/// another zone (Simian Spirit Guide's, from the hand) is none of the
/// permanent's, and one no payment ever activates (Phyrexian Tower's
/// `{T}, Sacrifice a creature`, which waits for the creature to be chosen)
/// adds nothing to what the payment can reach.
fn mana_abilities_are_once_per_source_of(
    permanent: &CardInstance,
    mana_costs: bool,
    types_fixed: bool,
) -> bool {
    let scope = FixedProduction::OncePerSource {
        mana_costs,
        root: true,
    };
    let ordered_followup = has_ordered_followup(permanent);
    permanent.definition.printed_rules().iter().all(|rule| {
        value_kind(rule) != Some("manaAbility")
            || !activated_rule_usable_from_zone(rule, "battlefield")
            || (!ordered_followup && !mana_ability_execution::automatic_payment_activates(rule))
            || fixed_production_rule(rule, scope, types_fixed)
            || (permanent.tapped && rule_taps_its_source(rule))
    })
}

/// Whether mana produced with `restriction` may pay the planned cost.
pub(super) fn produced_mana_can_pay(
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
        if self.mana_production_requires_postcost(None) || self.has_triggered_mana_abilities() {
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
            && self.granted_mana_programs_are_fixed(player_index)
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

    /// Whether no payment out of fixed-output producers can give a permanent
    /// a card type or subtype it does not have now, nor make one lose it by
    /// tapping. Such a payment only taps permanents and sacrifices some of
    /// its producers, so a static ability writing types may only have a
    /// condition such a payment cannot change, and one that replaces or removes types may not belong to
    /// a producer that sacrifices itself. Read from the printed rules, since
    /// a condition that is false now could become true.
    pub(super) fn permanent_types_are_fixed(&self) -> bool {
        let may_change = |condition: &Value| {
            !super::static_condition_capability::condition_is_fixed_during_payment(condition)
        };
        let removes_while = |modifier: &Value| value_kind(modifier) == Some("removeCardTypeWhile");
        let replaces_types = |modifier: &Value| {
            matches!(
                value_kind(modifier),
                Some(
                    "setSubtypes"
                        | "setLandSubtype"
                        | "setCardTypes"
                        | "modifySubtypeSet"
                        | "nonbasicLandsBecomeMountains"
                )
            )
        };
        let adds_types = |modifier: &Value| {
            matches!(
                value_kind(modifier),
                Some(
                    "addCardType"
                        | "addSubtype"
                        | "addAllBasicLandTypes"
                        | "counterLinkedCharacteristics"
                )
            )
        };
        !self.state.rule_modifiers.iter().any(removes_while)
            && self
                .state
                .players
                .iter()
                .flat_map(|player| &player.battlefield)
                .all(|permanent| {
                    let rules = permanent.definition.printed_rules();
                    let departs = || {
                        rules.iter().any(|rule| {
                            value_kind(rule) == Some("manaAbility")
                                && chosen_object_costs::costs_can_move_permanents(rule)
                        })
                    };
                    rules
                        .iter()
                        .filter(|rule| value_kind(rule) == Some("staticAbility"))
                        .all(|rule| {
                            let conditional = |modifier: &Value| {
                                removes_while(modifier)
                                    || rule.get("condition").is_some_and(may_change)
                                    || modifier.get("condition").is_some_and(may_change)
                                    || rule
                                        .get("activeWhile")
                                        .is_some_and(|active| value_kind(active) != Some("inZone"))
                            };
                            rule["modifiers"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter(|modifier| {
                                    removes_while(modifier)
                                        || replaces_types(modifier)
                                        || adds_types(modifier)
                                })
                                .all(|modifier| {
                                    !conditional(modifier)
                                        && !(replaces_types(modifier) && departs())
                                })
                        })
                })
    }

    /// Every mana ability of the player's permanents outside
    /// `excluded_sources` is a fixed-output producer usable once per source,
    /// or a tap ability of a tapped permanent (which nothing here untaps).
    fn mana_abilities_are_once_per_source(
        &self,
        player: &EnginePlayer,
        excluded_sources: &CostReservations,
        mana_costs: bool,
        types_fixed: bool,
    ) -> bool {
        player
            .battlefield
            .iter()
            .filter(|permanent| !excluded_sources.contains(&permanent.instance_id))
            .all(|permanent| {
                mana_abilities_are_once_per_source_of(permanent, mana_costs, types_fixed)
            })
    }

    /// Whether every activation cost is the printed one: no static ability
    /// on the battlefield reduces or otherwise modifies activation costs
    /// (CR 602.2b), granted ones included, so a mana ability's printed mana cost is what its
    /// activation spends. Only then may a filter join the closed bound.
    fn activation_costs_are_printed(&self) -> bool {
        !self
            .shared_battlefield_static_modifiers()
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
        if has_ordered_followup(source)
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

    /// The player's permanents whose mana the search cannot bound: with one
    /// of them it reads every order of every activation.
    pub(super) fn unbounded_mana_sources(&self, player_index: usize) -> BTreeSet<String> {
        let Ok(root) = self.project_ordered_mana_world_for(player_index, &BTreeSet::new(), false)
        else {
            return BTreeSet::new();
        };
        let unbounded = root.entries.iter().filter(|entry| match entry {
            ProjectedManaEntry::Choice {
                once_per_source, ..
            } => !once_per_source,
            ProjectedManaEntry::Deferred { .. } | ProjectedManaEntry::Failed { .. } => true,
        });
        unbounded
            .map(|entry| entry.source_id().to_string())
            .chain(root.open_producers.iter().cloned())
            .chain(
                root.source_failures
                    .iter()
                    .map(|(source, _)| source.clone()),
            )
            .collect()
    }

    pub(super) fn ordered_payment_is_unreachable(
        &self,
        player_index: usize,
        requirement: &ManaRequirement,
        excluded_sources: &CostReservations,
        spending_card: Option<&CardDefinition>,
        ability_source: Option<&CardDefinition>,
        spending_source_zone: Option<&str>,
        memo: Option<&std::cell::RefCell<OrderedProjectionMemo>>,
    ) -> bool {
        let Some(player) = self.state.players.get(player_index) else {
            return false;
        };
        let mana_costs = self.activation_costs_are_printed();
        let types_fixed = self.permanent_types_are_fixed();
        if !self.ordered_production_world_is_fixed(player_index)
            || !self.mana_abilities_are_once_per_source(
                player,
                excluded_sources,
                mana_costs,
                types_fixed,
            )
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
            let Some(plan) = self.root_mana_plan(player_index, permanent, &context, memo) else {
                return false;
            };
            for choice in plan {
                // A tapped permanent's tap ability cannot be activated: no
                // producer here untaps anything (as in
                // `mana_abilities_are_once_per_source_of`). A tapped
                // Cloudpost's "{C} for each Locus" adds nothing.
                if permanent.tapped && choice_taps_its_source(&choice, permanent)
                    || choice.sacrifices_source && excluded_sources.keeps(&permanent.instance_id)
                {
                    continue;
                }
                if !fixed_production(
                    &choice,
                    permanent,
                    FixedProduction::OncePerSource {
                        mana_costs,
                        root: true,
                    },
                    types_fixed,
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

    /// The producer plan of one source in the state itself, `None` when it
    /// fails.
    fn root_mana_plan(
        &self,
        player_index: usize,
        permanent: &CardInstance,
        context: &mana_projection_context::ManaProjectionContext<'_>,
        memo: Option<&std::cell::RefCell<OrderedProjectionMemo>>,
    ) -> Option<Vec<ManaChoice>> {
        let key = (player_index, permanent.instance_id.clone());
        let cached = memo.and_then(|memo| memo.borrow().root_plans.get(&key).cloned());
        cached.unwrap_or_else(|| {
            let plan = self
                .ordered_mana_activation_plan(permanent, None, context)
                .ok()
                .map(mana_checked_discovery::CheckedManaActivationPlan::into_activation_choices);
            if let Some(memo) = memo {
                memo.borrow_mut().root_plans.insert(key, plan.clone());
            }
            plan
        })
    }

    pub(super) fn project_ordered_mana_prefix(
        &self,
        player_index: usize,
        prefix: &[ManaActivation],
        excluded_sources: &CostReservations,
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
            return self.project_ordered_mana_prefix_directly(
                player_index,
                prefix,
                &spending,
                cache,
            );
        };
        let key = ordered_prefix_key(player_index, prefix)?;
        let cached = memo.borrow().projections.get(&key).cloned();
        let projection = match cached {
            Some(projection) => projection,
            None => {
                let parent = match prefix.split_last() {
                    Some((_, before)) => {
                        let parent = ordered_prefix_key(player_index, before)?;
                        memo.borrow().projections.get(&parent).cloned().flatten()
                    }
                    None => None,
                };
                let shadow = self.ordered_prefix_world(player_index, prefix, cache)?;
                let after_tap = parent
                    .as_deref()
                    .zip(prefix.last())
                    .and_then(|(parent, tap)| {
                        shadow.projection_after_tap(player_index, parent, tap)
                    });
                #[cfg(test)]
                if let Some(derived) = after_tap.as_ref().filter(|_| derivation_is_checked()) {
                    let direct = shadow
                        .project_ordered_mana_world_for(player_index, &BTreeSet::new(), false)
                        .expect("a derived world is projectable");
                    assert_eq!(derived.comparable(), direct.comparable());
                    DERIVED_MANA_WORLDS.with(|count| count.set(count.get() + 1));
                }
                let projection = match after_tap {
                    Some(projection) => Some(projection),
                    None => shadow
                        .project_ordered_mana_world_for(player_index, &BTreeSet::new(), false)
                        .ok(),
                }
                .map(|mut projection| {
                    projection.departed = self.departures_to(shadow, player_index);
                    std::rc::Rc::new(projection)
                });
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
            None => {
                self.project_ordered_mana_prefix_directly(player_index, prefix, &spending, cache)
            }
        }
    }

    /// The player's permanents of this state that are no longer on the
    /// battlefield in `world`.
    fn departures_to(&self, world: &GameEngine, player_index: usize) -> BTreeSet<String> {
        let ids = |engine: &GameEngine| {
            engine.state.players[player_index]
                .battlefield
                .iter()
                .map(|permanent| permanent.instance_id.clone())
                .collect::<Vec<_>>()
        };
        let (before, after) = (ids(self), ids(world));
        if before == after {
            return BTreeSet::new();
        }
        let after = after.into_iter().collect::<BTreeSet<_>>();
        before
            .into_iter()
            .filter(|instance_id| !after.contains(instance_id))
            .collect()
    }

    /// The projection of `self`, the world `tap` makes of the one `parent`
    /// projects, without reading every producer again. A commuting producer
    /// only taps its source and adds its mana (`FixedProduction::Commuting`):
    /// in a closed world of fixed producers, every other source keeps the
    /// activations and outputs it had, except that the mana added may now pay
    /// a filter's cost, so the filters alone are read again. `None` when the
    /// whole world must be.
    fn projection_after_tap(
        &self,
        player_index: usize,
        parent: &OrderedWorldProjection,
        tap: &ManaActivation,
    ) -> Option<OrderedWorldProjection> {
        let tapped = tap.source_id.as_str();
        let declaration = tap.declaration.as_deref()?;
        let choices = parent
            .entries
            .iter()
            .map(|entry| match entry {
                ProjectedManaEntry::Choice {
                    source_id,
                    declaration,
                    commuting_rank,
                    ..
                } => Some((source_id, declaration, commuting_rank)),
                ProjectedManaEntry::Deferred { .. } | ProjectedManaEntry::Failed { .. } => None,
            })
            .collect::<Option<Vec<_>>>()?;
        let commutes = choices.iter().any(|(source_id, declared, rank)| {
            source_id.as_str() == tapped && rank.is_some() && *declared == declaration
        });
        if !commutes
            || !parent.fixed_world
            || !parent.tapping_is_neutral
            || !parent.source_failures.is_empty()
            || !parent.open_producers.is_empty()
            || parent
                .planned_outputs
                .iter()
                .any(|output| output.source_id == tapped && !output.taps_source)
        {
            return None;
        }
        let player = self.state.players.get(player_index)?;
        let filters = parent
            .planned_outputs
            .iter()
            .filter(|output| output.pays_mana && output.source_id != tapped)
            .map(|output| output.source_id.as_str())
            .collect::<BTreeSet<_>>();
        let mut read_again = Vec::new();
        if !filters.is_empty() {
            let others = player
                .battlefield
                .iter()
                .map(|permanent| &permanent.instance_id)
                .filter(|id| !filters.contains(id.as_str()))
                .cloned()
                .collect::<BTreeSet<_>>();
            let projection = self
                .project_ordered_mana_world_for(player_index, &others, false)
                .ok()?;
            if !projection.source_failures.is_empty() {
                return None;
            }
            read_again = projection.entries;
        }
        let position = player
            .battlefield
            .iter()
            .enumerate()
            .map(|(index, permanent)| (permanent.instance_id.as_str(), index))
            .collect::<BTreeMap<_, _>>();
        let mut entries = parent
            .entries
            .iter()
            .filter(|entry| entry.source_id() != tapped && !filters.contains(entry.source_id()))
            .cloned()
            .chain(read_again)
            .collect::<Vec<_>>();
        // Battlefield order, and each source's own order within it.
        entries.sort_by_key(|entry| position.get(entry.source_id()).copied());
        Some(OrderedWorldProjection {
            pool: player.mana_pool.clone(),
            life: player.life,
            fixed_world: true,
            tapping_is_neutral: true,
            source_failures: Vec::new(),
            entries,
            open_producers: Vec::new(),
            planned_outputs: parent
                .planned_outputs
                .iter()
                .filter(|output| output.source_id != tapped)
                .cloned()
                .collect(),
            departed: parent.departed.clone(),
        })
    }

    /// Whether nothing on the battlefield reads that a permanent is tapped.
    fn tapping_is_neutral(&self) -> bool {
        fn reads_tapping(value: &Value) -> bool {
            let names = |text: &str| text.to_ascii_lowercase().contains("tapped");
            match value {
                Value::String(text) => names(text),
                Value::Array(values) => values.iter().any(reads_tapping),
                Value::Object(fields) => fields
                    .iter()
                    .any(|(key, value)| names(key) || (key != "text" && reads_tapping(value))),
                _ => false,
            }
        }
        !self.state.rule_modifiers.iter().any(reads_tapping)
            && self
                .state
                .players
                .iter()
                .flat_map(|player| &player.battlefield)
                .flat_map(|permanent| permanent.definition.printed_rules())
                .filter(|rule| value_kind(rule) == Some("staticAbility"))
                .all(|rule| !reads_tapping(rule))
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

    /// The resources and next activations after `prefix` for one payment,
    /// computed for that payment alone.
    fn project_ordered_mana_prefix_directly(
        &self,
        player_index: usize,
        prefix: &[ManaActivation],
        spending: &OrderedSpending<'_>,
        cache: &mut OrderedWorldCache,
    ) -> Result<OrderedManaState, EngineError> {
        let shadow = self.ordered_prefix_world(player_index, prefix, cache)?;
        let mut projection = shadow.project_ordered_mana_world_for(
            player_index,
            spending.excluded_sources.unusable(),
            true,
        )?;
        projection.departed = self.departures_to(shadow, player_index);
        projection.state_for(spending)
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
        // Read-only: its reads of the static modifiers share one collection.
        let _static_modifier_frame = statics::StaticModifierFrame::enter(self);
        #[cfg(test)]
        PROJECTED_MANA_WORLDS.with(|count| count.set(count.get() + 1));
        let shadow = self;
        let player = shadow
            .state
            .players
            .get(player_index)
            .ok_or_else(|| EngineError::new("ordered mana projection player is missing"))?;
        let fixed_world = shadow
            .ordered_production_world_is_fixed(player_index)
            .then(|| shadow.permanent_types_are_fixed());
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
        let mut paid = mana_postcost_preview::PaidActivationShadow::default();
        let classes = if fixed_world.is_some() {
            shadow.interchangeable_permanents(player, &plans)
        } else {
            BTreeMap::new()
        };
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
                &classes,
                &context,
                &mut seen,
                &mut paid,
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
        // `mana_abilities_are_once_per_source`, per permanent, and the
        // outputs of its plan.
        let mana_costs = shadow.activation_costs_are_printed();
        let scope = FixedProduction::OncePerSource {
            mana_costs,
            root: true,
        };
        let mut open_producers = Vec::new();
        let mut planned_outputs = Vec::new();
        for permanent in &player.battlefield {
            let plan = plans
                .get(&permanent.instance_id)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let usable = |choice: &&ManaChoice| {
                !(permanent.tapped && choice_taps_its_source(choice, permanent))
            };
            if let Some(types_fixed) = fixed_world
                && (!mana_abilities_are_once_per_source_of(permanent, mana_costs, types_fixed)
                    || !plan
                        .iter()
                        .filter(usable)
                        .all(|choice| fixed_production(choice, permanent, scope, types_fixed)))
            {
                open_producers.push(permanent.instance_id.clone());
            }
            planned_outputs.extend(plan.iter().filter(usable).map(|choice| PlannedOutput {
                source_id: permanent.instance_id.clone(),
                spent: mana_payment::mana_units_spent(&choice.activation_requirement),
                pays_life: choice.life_cost > 0,
                pays_mana: !choice.activation_requirement.is_empty(),
                taps_source: choice_taps_its_source(choice, permanent),
                sacrifices_source: choice.sacrifices_source,
                cost_tier: mana_payment::mana_cost_tier(
                    choice,
                    automatically_pure(choice, permanent),
                ),
                choice: choice.clone(),
            }));
        }
        Ok(OrderedWorldProjection {
            departed: BTreeSet::new(),
            planned_outputs,
            pool: player.mana_pool.clone(),
            life: player.life,
            fixed_world: fixed_world.is_some(),
            tapping_is_neutral: fixed_world.is_some() && shadow.tapping_is_neutral(),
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
        fixed_world: Option<bool>,
        action: &LegalAction,
        source_id: &str,
        plans: &BTreeMap<String, Vec<ManaChoice>>,
        classes: &BTreeMap<String, usize>,
        context: &mana_projection_context::ManaProjectionContext<'_>,
        seen: &mut BTreeSet<String>,
        paid: &mut mana_postcost_preview::PaidActivationShadow,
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
        let postcost = match shadow.postcost_choices_for_declared_action(
            action,
            &declaration_choice,
            paid,
        )? {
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
                let commuting_rank = (p == player_index
                    && fixed_world.is_some_and(|types_fixed| {
                        fixed_production(&result, source, FixedProduction::Commuting, types_fixed)
                    }))
                .then_some(c);
                let once_per_source = p == player_index
                    && fixed_production(
                        &result,
                        source,
                        FixedProduction::OncePerSource {
                            mana_costs: true,
                            root: true,
                        },
                        fixed_world == Some(true),
                    );
                let symmetry = classes.get(source_id).and_then(|class| {
                    // An output alternative of the same program, whatever
                    // object holds it; a declared target or choice is no
                    // property of the source alone.
                    (declaration.targets.is_empty()
                        && !result
                            .program(source)
                            .is_some_and(|rule| rule.get("declaration").is_some()))
                    .then(|| format!("{class}:{}", plan_choice_key(&result, source)))
                });
                entries.push(ProjectedManaEntry::Choice {
                    source_id: source_id.to_string(),
                    symmetry,
                    cost_tier: mana_payment::mana_cost_tier(
                        &result,
                        automatically_pure(&result, source),
                    ),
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

/// Whether automatic payment treats the producer of `choice` as pure
/// production (`mana_ability_execution::automatic_payment_capability`).
fn automatically_pure(choice: &ManaChoice, source: &CardInstance) -> bool {
    choice
        .program(source)
        .is_none_or(|rule| mana_ability_execution::automatic_payment_capability(rule).is_safe())
}

/// One planned output without the identity of its holder: two permanents
/// whose plans have equal keys produce alike.
fn plan_choice_key(choice: &ManaChoice, source: &CardInstance) -> String {
    json!([
        choice.native_rule_index(),
        choice.program(source),
        choice.intrinsic_symbols,
        choice.symbols,
        choice.snow,
        choice.life_cost,
        choice.spend_restriction,
        format!("{:?}", choice.activation_requirement),
        choice.sacrifices_source,
    ])
    .to_string()
}

impl GameEngine {
    /// For each permanent of the player that has a twin, the battlefield
    /// index of the first of them. Twins have the same card, status, counters
    /// and marks (their object identities aside) and the same producer plan,
    /// nothing is attached to either, and no effect in force names either, so
    /// exchanging them gives the same game.
    pub(super) fn interchangeable_permanents(
        &self,
        player: &EnginePlayer,
        plans: &BTreeMap<String, Vec<ManaChoice>>,
    ) -> BTreeMap<String, usize> {
        let marks = |permanent: &CardInstance| {
            permanent
                .flags
                .iter()
                .filter(|(flag, _)| !flag.starts_with("trackedZoneObject:"))
                .map(|(flag, value)| (flag.clone(), *value))
                .collect::<Vec<_>>()
        };
        let plan = |permanent: &CardInstance| {
            plans
                .get(&permanent.instance_id)
                .into_iter()
                .flatten()
                .map(|choice| plan_choice_key(choice, permanent))
                .collect::<Vec<_>>()
        };
        let named = std::cell::OnceCell::new();
        let singled_out = |permanent: &CardInstance| {
            permanent.attached_to.is_some()
                || self
                    .state
                    .players
                    .iter()
                    .flat_map(|player| &player.battlefield)
                    .any(|other| other.attached_to.as_deref() == Some(&*permanent.instance_id))
                || named
                    .get_or_init(|| {
                        json!([self.state.rule_modifiers, self.state.permissions]).to_string()
                    })
                    .contains(&permanent.instance_id)
        };
        let mut classes = BTreeMap::<String, usize>::new();
        for (index, permanent) in player.battlefield.iter().enumerate() {
            if plans.get(&permanent.instance_id).is_none_or(Vec::is_empty) || singled_out(permanent)
            {
                continue;
            }
            let twin = player.battlefield[..index]
                .iter()
                .enumerate()
                .find(|(_, other)| {
                    other.definition.name == permanent.definition.name
                        && other.tapped == permanent.tapped
                        && other.summoning_sick == permanent.summoning_sick
                        && other.damage_marked == permanent.damage_marked
                        && other.power_modifier == permanent.power_modifier
                        && other.toughness_modifier == permanent.toughness_modifier
                        && other.counters == permanent.counters
                        && other.owner == permanent.owner
                        && other.controller == permanent.controller
                        && other.battle_protector == permanent.battle_protector
                        && other.definition == permanent.definition
                        && other.printed_definition == permanent.printed_definition
                        && marks(other) == marks(permanent)
                        && plan(other) == plan(permanent)
                        && !singled_out(other)
                })
                .map(|(index, other)| (index, other.instance_id.clone()));
            if let Some((first, id)) = twin {
                classes.insert(id, first);
                classes.insert(permanent.instance_id.clone(), first);
            }
        }
        classes
    }
}

/// An output of a permanent's producer plan, declared or not.
#[derive(Clone, Debug)]
struct PlannedOutput {
    source_id: String,
    choice: ManaChoice,
    spent: usize,
    pays_life: bool,
    /// Its activation pays mana, Phyrexian mana included.
    pays_mana: bool,
    taps_source: bool,
    sacrifices_source: bool,
    cost_tier: u8,
}

/// The payment an ordered projection is read for.
pub(super) struct OrderedSpending<'s> {
    pub(super) excluded_sources: &'s CostReservations,
    pub(super) spending_card: Option<&'s CardDefinition>,
    pub(super) ability_source: Option<&'s CardDefinition>,
    pub(super) spending_source_zone: Option<&'s str>,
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
    /// The producers of the state itself, by player, as counted without a copy
    /// of the game (`None`: they cannot be).
    counted: BTreeMap<usize, Option<std::rc::Rc<arithmetic::CountedMana>>>,
    /// Each payment (ordered or not) searched in the state itself.
    payments: BTreeMap<OrderedPaymentKey, Result<Option<ManaPayment>, EngineError>>,
    /// The same for those that tap permanents for the cost of a mana ability.
    pub(super) tapping_others: BTreeMap<OrderedPaymentKey, Option<ManaPayment>>,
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
    excluded_sources: CostReservations,
    spending_card: Option<String>,
    ability_source: Option<String>,
    spending_source_zone: Option<String>,
}

impl OrderedPaymentKey {
    pub(super) fn new(
        player_index: usize,
        requirement: &ManaRequirement,
        excluded_sources: &CostReservations,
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

#[derive(Clone, Debug)]
enum ProjectedManaEntry {
    Choice {
        source_id: String,
        choice: ManaChoice,
        declaration: LegalAction,
        commuting_rank: Option<usize>,
        once_per_source: bool,
        cost_tier: u8,
        symmetry: Option<String>,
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
    /// Whether no effect in force reads that a permanent is tapped (read in a
    /// fixed world only).
    tapping_is_neutral: bool,
    /// Sources whose producer plan failed, in battlefield order.
    source_failures: Vec<(String, EngineError)>,
    entries: Vec<ProjectedManaEntry>,
    /// Permanents with a mana ability that is not a fixed once-per-source
    /// producer of an untapped permanent (read in a fixed world only).
    open_producers: Vec<String>,
    /// Every output the player's plans may still make (in a fixed world).
    planned_outputs: Vec<PlannedOutput>,
    /// The player's permanents this world's activations took off the
    /// battlefield.
    departed: BTreeSet<String>,
}

#[cfg(test)]
impl OrderedWorldProjection {
    /// Everything a payment reads of it. A symmetry label only tells which
    /// entries are alike.
    fn comparable(&self) -> String {
        let label = |entry: &ProjectedManaEntry| match entry {
            ProjectedManaEntry::Choice { symmetry, .. } => symmetry.clone(),
            _ => None,
        };
        let labels = self.entries.iter().map(label).collect::<Vec<_>>();
        let entries = self
            .entries
            .iter()
            .map(|entry| {
                let alike = |known: &Option<String>| known.is_some() && *known == label(entry);
                let first = labels.iter().position(alike);
                // A label no other entry carries is no label.
                let shared = labels.iter().filter(|known| alike(known)).count() > 1;
                let mut entry = entry.clone();
                if let ProjectedManaEntry::Choice { symmetry, .. } = &mut entry {
                    *symmetry = first.filter(|_| shared).map(|first| first.to_string());
                }
                entry
            })
            .collect::<Vec<_>>();
        format!(
            "{:#?}",
            (
                (&self.pool, self.life, self.fixed_world),
                (self.tapping_is_neutral, &self.source_failures),
                (entries, &self.open_producers, &self.planned_outputs),
            )
        )
    }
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
        // An activation took a permanent another cost of the same spell or
        // ability needs (Sandstone Needle, sacrificed by its own last
        // counter): nothing is paid in this world.
        if spending
            .excluded_sources
            .kept()
            .any(|kept| self.departed.contains(kept))
        {
            return Ok(OrderedManaState::unpayable());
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
                    symmetry,
                } => {
                    let kept = spending.excluded_sources.keeps(source_id);
                    if kept && choice.sacrifices_source {
                        continue;
                    }
                    every_choice_once_per_source &= *once_per_source;
                    let spendable = produced_mana_can_pay(
                        &choice.spend_restriction,
                        spending.spending_card,
                        spending.ability_source,
                        spending.spending_source_zone,
                    );
                    choices.push(OrderedManaChoice {
                        source_id: source_id.clone(),
                        spendable_symbols: if spendable {
                            choice.symbols.len()
                        } else {
                            choice.triggered.len()
                        },
                        cost_tier: *cost_tier,
                        // A twin no other cost needs may leave.
                        symmetry: symmetry.clone().filter(|_| !kept),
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
        let mut every_unit_spendable = available_mana.len() == self.pool.len();
        let mut order_free = closed_production;
        let mut pool_order_matters = false;
        let mut dormant_outputs = Vec::new();
        for output in self.planned_outputs.iter().filter(|output| {
            admitted(&output.source_id)
                && !(output.sacrifices_source && spending.excluded_sources.keeps(&output.source_id))
        }) {
            let spendable = produced_mana_can_pay(
                &output.choice.spend_restriction,
                spending.spending_card,
                spending.ability_source,
                spending.spending_source_zone,
            );
            every_unit_spendable &= spendable;
            order_free &= !output.pays_life && output.spent == 0;
            pool_order_matters |= output.spent > 0;
            if output.spent > 0 && spendable {
                dormant_outputs.push(DormantOutput {
                    source_id: output.source_id.clone(),
                    symbols: output.choice.symbols.clone(),
                    spent: output.spent,
                    cost_tier: output.cost_tier,
                    choice: output.choice.clone(),
                });
            }
        }
        let mut pool = self
            .pool
            .iter()
            .map(|mana| format!("{}{:?}", mana.symbol, mana.spend_restriction))
            .collect::<Vec<_>>();
        if !pool_order_matters {
            pool.sort();
        }
        Ok(OrderedManaState {
            available_mana,
            available_mana_cant_be_countered_indices,
            available_mana_spent_keywords,
            available_life: self.life,
            choices,
            deferred_branch_error,
            pool_key: pool.join(","),
            closed_production,
            dormant_outputs,
            every_unit_spendable,
            order_free,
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
        provider: Option<&mut dyn DecisionProvider>,
    ) -> Result<Vec<CardInstance>, EngineError> {
        let mut chooser = mana_postcost_preview::ReceiptPaymentChooser(provider);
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
                    self.apply_mana_ability_action(player_index, &declaration, &mut chooser)?;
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
        self.publish_pool_mana_provenance(player_index, action, &indices);
        let mut removal = indices;
        removal.sort_unstable();
        for index in removal.into_iter().rev() {
            self.state.players[player_index].mana_pool.remove(index);
        }
        if phyrexian_life > 0 {
            self.pay_life(
                player_index,
                phyrexian_life,
                action.card_instance_id.as_deref(),
                "phyrexianMana",
            );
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
