//! Whether a cost can be paid, told by counting instead of by playing.
//!
//! In a world of fixed producers an activation only uses its source up, pays
//! its printed cost and adds its printed mana. The worlds the ordered search
//! visits are then a list of the producers left and a pool: this module makes
//! them without a copy of the game, and the same search
//! (`try_plan_ordered_mana_requirement`) reads them in the same order.
//!
//! A producer it cannot follow exactly is left out and the answer marked
//! `undecided`: a payment found without it is still one, but its absence
//! proves nothing, and the ordered search on real worlds decides.

use super::mana_payment_flow::{ReadPayment, read_payment};
use super::*;

/// One producer of the state itself, legal to activate now or as soon as mana
/// pays its cost.
struct Producer {
    source_id: String,
    choice: ManaChoice,
    declaration: LegalAction,
    commuting_rank: Option<usize>,
    cost_tier: u8,
    symmetry: Option<String>,
    /// Its output or its condition counts permanents, so it is known only
    /// until one leaves.
    counts: bool,
    /// The source leaves the battlefield.
    departs: bool,
    /// The life its followup takes.
    damage: i32,
    /// The source has another mana ability this activation leaves usable.
    leaves_another: bool,
}

/// The producers of one player, read once per discovery frame.
pub(in crate::engine) struct CountedMana {
    producers: Vec<Producer>,
    /// Sources with a mana ability that cannot be followed.
    unfollowed: BTreeSet<String>,
    pool: Vec<FloatingMana>,
    life: i32,
}

/// What one activation of a producer does besides adding its mana; `None`
/// when that cannot be followed.
struct Effects {
    counts: bool,
    damage: i32,
}

/// `choice` passed `fixed_production`: only what that admits is told apart.
fn followed_effects(choice: &ManaChoice, source: &CardInstance) -> Option<Effects> {
    let requirement = &choice.activation_requirement;
    if choice.snow
        || choice.spend_restriction.is_some()
        || requirement.snow != 0
        || !requirement.hybrid.is_empty()
        || !requirement.phyrexian.is_empty()
    {
        return None;
    }
    let Some(rule) = choice.program(source) else {
        return Some(Effects {
            counts: false,
            damage: 0,
        });
    };
    let costs = rule["costs"].as_array()?;
    if !costs.iter().all(|cost| {
        matches!(
            value_kind(cost),
            Some("tap" | "sacrificePermanent" | "payLife" | "payMana")
        )
    }) {
        return None;
    }
    let (add, followups) = rule["effects"].as_array()?.split_first()?;
    let mut damage = 0;
    for effect in followups {
        if value_kind(effect) != Some("dealDamage") {
            return None;
        }
        damage += integer_value(&effect["amount"])?;
    }
    Some(Effects {
        counts: rule.get("activationCondition").is_some()
            || matches!(
                value_kind(&add["mana"]),
                Some("fixedMana" | "conditionalMana")
            ),
        damage: i32::try_from(damage).ok()?,
    })
}

/// How something enters the battlefield: nothing does while a cost is paid.
fn only_as_it_enters(rule: &Value) -> bool {
    value_kind(rule) == Some("replacementEffect")
        && value_kind(&rule["event"]) == Some("wouldEnterBattlefield")
}

/// The pool units that pay `requirement`, chosen as the payment of an
/// activation cost chooses them (`try_plan_mana_requirement` with no source):
/// each color from the first units of it, then generic from the first left.
fn first_units(pool: &[FloatingMana], requirement: &ManaRequirement) -> Option<Vec<usize>> {
    let mut taken = Vec::new();
    let amount = |amount: i32| usize::try_from(amount).unwrap_or(0);
    for (symbol, required) in &requirement.colored {
        let first = taken.len();
        taken.extend(
            (0..pool.len())
                .filter(|index| pool[*index].symbol == *symbol)
                .take(amount(*required)),
        );
        if taken.len() - first < amount(*required) {
            return None;
        }
    }
    let first = taken.len();
    let left = (0..pool.len())
        .filter(|index| !taken.contains(index))
        .take(amount(requirement.generic))
        .collect::<Vec<_>>();
    taken.extend(left);
    (taken.len() - first == amount(requirement.generic)).then_some(taken)
}

impl GameEngine {
    /// Whether `requirement` can be paid, or `None` when counting does not
    /// tell. Read-only and equal to the ordered search's answer.
    pub(in crate::engine) fn counted_mana_pays(
        &self,
        player_index: usize,
        requirement: &ManaRequirement,
        spending: &OrderedSpending<'_>,
        memo: &std::cell::RefCell<OrderedProjectionMemo>,
    ) -> Option<bool> {
        self.counted_mana_payment(player_index, requirement, spending, memo)
            .map(|payment| payment.is_some())
    }

    /// The payment counting finds (its activations carry no declaration the
    /// game can execute), `Some(None)` when there is none.
    pub(in crate::engine) fn counted_mana_payment(
        &self,
        player_index: usize,
        requirement: &ManaRequirement,
        spending: &OrderedSpending<'_>,
        memo: &std::cell::RefCell<OrderedProjectionMemo>,
    ) -> Option<Option<ManaPayment>> {
        if requirement.snow != 0 {
            return None;
        }
        let cached = memo.borrow().counted.get(&player_index).cloned();
        let counted = match cached {
            Some(counted) => counted,
            None => {
                let counted = self.counted_mana(player_index, memo).map(std::rc::Rc::new);
                memo.borrow_mut()
                    .counted
                    .insert(player_index, counted.clone());
                counted
            }
        }?;
        let undecided = std::cell::Cell::new(
            counted
                .unfollowed
                .iter()
                .any(|source| !spending.excluded_sources.contains(source))
                // Life could pay these: here only mana does.
                || requirement.phyrexian.values().any(|amount| *amount > 0),
        );
        let whole = !undecided.get();
        let mut project = |prefix: &[ManaActivation]| {
            counted
                .world_after(prefix, spending, &undecided)
                .state_for(spending)
        };
        let payment = Self::try_plan_ordered_mana_requirement_within(
            requirement,
            mana_payment::PROJECTIONS_BEFORE_READING,
            &mut project,
        );
        if mana_payment::payment_search_exhausted(&payment) {
            // Only the world as it stands is read: it is whole unless it says
            // so itself or a source can be used twice.
            undecided.set(!whole);
            let mut state = project(&[]).ok()?;
            let whole = !undecided.get() && !counted.producers.iter().any(|one| one.leaves_another);
            // This model tells its life only when there is none left.
            state.available_life = counted.life;
            return match read_payment(requirement, &state) {
                // What leaves can only lower the outputs read here.
                ReadPayment::Unpayable if whole => Some(None),
                ReadPayment::Payable(plan) => {
                    Self::played_payment(requirement, plan, &|_| None, &mut project).map(Some)
                }
                ReadPayment::Unpayable | ReadPayment::Undecided => None,
            };
        }
        match payment {
            Ok(Some(payment)) => Some(Some(payment)),
            Ok(None) if !undecided.get() => Some(None),
            _ => None,
        }
    }

    fn counted_mana(
        &self,
        player_index: usize,
        memo: &std::cell::RefCell<OrderedProjectionMemo>,
    ) -> Option<CountedMana> {
        let _static_modifier_frame = statics::StaticModifierFrame::enter(self);
        let player = self.state.players.get(player_index)?;
        if !self.ordered_production_world_is_fixed(player_index)
            || !self.activation_costs_are_printed()
            || !self.tapping_is_neutral()
        {
            return None;
        }
        let types_fixed = self.permanent_types_are_fixed();
        let context =
            mana_projection_context::ManaProjectionContext::for_value_interpretation(self);
        let mut unfollowed = BTreeSet::new();
        let mut plans = BTreeMap::new();
        for permanent in &player.battlefield {
            let id = &permanent.instance_id;
            if !mana_abilities_are_once_per_source_of(permanent, true, types_fixed) {
                unfollowed.insert(id.clone());
            }
            match self.root_mana_plan(player_index, permanent, &context, Some(memo)) {
                Some(plan) => {
                    plans.insert(id.clone(), plan);
                }
                None => {
                    unfollowed.insert(id.clone());
                }
            }
        }
        // Every activation legal now, the ones whose cost waits for mana
        // included.
        let declared = self
            .try_mana_activation_actions_with(
                player_index,
                &mut |source| Ok(plans.get(&source.instance_id).cloned().unwrap_or_default()),
                &mut |rule, controller, source| {
                    self.try_declarations_for_activated_rule_with_budget(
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
                &mut |_, _, _, _, _| Ok::<_, EngineError>(Some(ManaPayment::default())),
            )
            .ok()?;
        let classes = self.interchangeable_permanents(player, &plans);
        let departures_are_neutral = self.departures_are_neutral();
        let damage_is_printed = self.damage_is_printed();
        let once_per_source = FixedProduction::OncePerSource {
            mana_costs: true,
            root: true,
        };
        let mut producers = Vec::new();
        for (index, mut declaration) in declared.into_iter().enumerate() {
            let source_id = declaration.card_instance_id.clone()?;
            let position = player
                .battlefield
                .iter()
                .position(|permanent| permanent.instance_id == source_id)?;
            let source = &player.battlefield[position];
            let origin = granted_mana_program::declared_origin(&declaration).ok()?;
            let produced = &declaration.decisions["manaProduced"];
            let plan = &plans[&source_id];
            let Some(choice) = plan.iter().find(|choice| {
                choice.origin == origin
                    && json!(choice.symbols) == *produced
                    && choice.spend_restriction.as_ref()
                        == declaration.decisions.get("manaSpendRestriction")
            }) else {
                unfollowed.insert(source_id);
                continue;
            };
            if choice.symbols.is_empty() {
                continue; // It pays nothing: the search never plans one.
            }
            let taps = choice_taps_its_source(choice, source);
            let effects = fixed_production(choice, source, once_per_source, types_fixed)
                .then(|| followed_effects(choice, source))
                .flatten()
                .filter(|effects| {
                    declaration.targets.is_empty()
                        && (effects.damage == 0 && choice.life_cost == 0 || damage_is_printed)
                        && (!choice.sacrifices_source
                            || departures_are_neutral && Self::only_makes_mana(source))
                });
            let Some(effects) = effects else {
                unfollowed.insert(source_id);
                continue;
            };
            declaration.id = format!("counted:{index}");
            producers.push(Producer {
                commuting_rank: fixed_production(
                    choice,
                    source,
                    FixedProduction::Commuting,
                    types_fixed,
                )
                .then_some(position),
                cost_tier: mana_payment::mana_cost_tier(choice, automatically_pure(choice, source)),
                symmetry: classes
                    .get(&source_id)
                    .map(|class| format!("{class}:{}", plan_choice_key(choice, source))),
                counts: effects.counts,
                damage: effects.damage,
                departs: choice.sacrifices_source,
                leaves_another: !choice.sacrifices_source
                    && plan
                        .iter()
                        .any(|other| !(taps && choice_taps_its_source(other, source))),
                choice: choice.clone(),
                declaration,
                source_id,
            });
        }
        Some(CountedMana {
            producers,
            unfollowed,
            pool: player.mana_pool.clone(),
            life: player.life,
        })
    }

    /// The rules in force that no player activates or casts: static
    /// abilities, replacement effects and the like.
    fn standing_rules(&self) -> impl Iterator<Item = &Value> {
        self.state
            .players
            .iter()
            .flat_map(|player| &player.battlefield)
            .flat_map(|permanent| permanent.definition.printed_rules())
            .filter(|rule| {
                !matches!(
                    value_kind(rule),
                    Some("manaAbility" | "activatedAbility" | "triggeredAbility" | "spellAbility")
                ) && !only_as_it_enters(rule)
            })
            .chain(&self.state.rule_modifiers)
    }

    /// Whether no rule in force depends on a condition, which a permanent
    /// that leaves could change.
    fn departures_are_neutral(&self) -> bool {
        fn conditional(value: &Value) -> bool {
            match value {
                Value::Array(values) => values.iter().any(conditional),
                Value::Object(fields) => fields.iter().any(|(key, value)| match key.as_str() {
                    "condition" => !value.is_null(),
                    "activeWhile" => value_kind(value) != Some("inZone"),
                    _ => conditional(value),
                }),
                _ => false,
            }
        }
        !self.standing_rules().any(conditional)
    }

    /// Whether nothing in force speaks of damage or of losing life, so that
    /// no activation costs more life than it prints.
    fn damage_is_printed(&self) -> bool {
        fn speaks(value: &Value) -> bool {
            let names = |text: &str| {
                let text = text.to_ascii_lowercase();
                text.contains("damage") || text.contains("life")
            };
            match value {
                Value::String(text) => names(text),
                Value::Array(values) => values.iter().any(speaks),
                Value::Object(fields) => fields
                    .iter()
                    .any(|(key, value)| key != "text" && (names(key) || speaks(value))),
                _ => false,
            }
        }
        !self.standing_rules().any(speaks)
    }

    /// Whether the permanent has no other ability than making mana, so that
    /// its departure takes nothing else away.
    fn only_makes_mana(permanent: &CardInstance) -> bool {
        permanent.definition.printed_rules().iter().all(|rule| {
            matches!(
                value_kind(rule),
                Some("manaAbility" | "activatedAbility" | "triggeredAbility")
            ) || only_as_it_enters(rule)
        })
    }
}

impl CountedMana {
    /// The world after `prefix`, as `project_ordered_mana_world_for` reads it
    /// from a copy of the game. Whatever is left out of it raises `undecided`.
    fn world_after(
        &self,
        prefix: &[ManaActivation],
        spending: &OrderedSpending<'_>,
        undecided: &std::cell::Cell<bool>,
    ) -> OrderedWorldProjection {
        let mut pool = self.pool.clone();
        let mut life = self.life;
        let mut departed = false;
        let mut damaged = false;
        let mut used = BTreeSet::new();
        for activation in prefix {
            let producer = activation
                .declaration
                .as_deref()
                .and_then(|declaration| {
                    self.producers
                        .iter()
                        .find(|producer| producer.declaration.id == declaration.id)
                })
                .expect("the prefix is made of this world's producers");
            let mut paid = first_units(&pool, &producer.choice.activation_requirement)
                .expect("only a producer the pool pays is offered");
            paid.sort_unstable();
            for index in paid.into_iter().rev() {
                pool.remove(index);
            }
            pool.extend(producer.choice.symbols.iter().map(|symbol| FloatingMana {
                symbol: symbol.clone(),
                spend_restriction: None,
            }));
            life -= producer.choice.life_cost + producer.damage;
            damaged |= producer.damage > 0;
            departed |= producer.departs;
            used.insert(producer.source_id.as_str());
            if producer.leaves_another {
                undecided.set(true);
            }
        }
        // Restricted mana may pay an activation or not: that is not counted.
        let free_pool = pool.iter().all(|mana| mana.spend_restriction.is_none());
        let mut entries = Vec::new();
        let mut planned_outputs = Vec::new();
        for producer in self.producers.iter().filter(|producer| {
            !used.contains(producer.source_id.as_str())
                && !spending.excluded_sources.contains(&producer.source_id)
        }) {
            let choice = &producer.choice;
            let pays_mana = !choice.activation_requirement.is_empty();
            if producer.counts && departed || pays_mana && !free_pool {
                undecided.set(true);
                continue;
            }
            if life < choice.life_cost {
                // Prevented damage would have left enough.
                if damaged {
                    undecided.set(true);
                }
                continue;
            }
            planned_outputs.push(PlannedOutput {
                source_id: producer.source_id.clone(),
                choice: choice.clone(),
                spent: mana_payment::mana_units_spent(&choice.activation_requirement),
                pays_life: choice.life_cost > 0,
                pays_mana,
                taps_source: true,
                sacrifices_source: producer.departs,
                cost_tier: producer.cost_tier,
            });
            if first_units(&pool, &choice.activation_requirement).is_none() {
                continue;
            }
            entries.push(ProjectedManaEntry::Choice {
                source_id: producer.source_id.clone(),
                choice: choice.clone(),
                declaration: producer.declaration.clone(),
                commuting_rank: producer.commuting_rank,
                once_per_source: true,
                cost_tier: producer.cost_tier,
                symmetry: producer.symmetry.clone(),
            });
        }
        OrderedWorldProjection {
            // A producer that leaves is never offered for a payment that
            // keeps it (`state_for`).
            departed: BTreeSet::new(),
            pool,
            // Phyrexian symbols are paid with mana here (`counted_mana_payment`):
            // life only tells, as for the search, that nothing is paid below 0.
            life: life.min(0),
            fixed_world: true,
            tapping_is_neutral: true,
            source_failures: Vec::new(),
            entries,
            open_producers: Vec::new(),
            planned_outputs,
        }
    }
}
