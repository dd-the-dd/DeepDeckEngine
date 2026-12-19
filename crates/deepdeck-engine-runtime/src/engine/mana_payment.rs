//! One payment search with an explicit fallible mana-source boundary.
//! Unsupported production and impossible payment are distinct outcomes.
use super::*;

impl GameEngine {
    /// Historical adapter stays independent until the complete Result route
    /// replaces its consumers. Infallible is eliminated exhaustively.
    pub(super) fn payment_for_mana_costs_with_context(
        &self,
        player_index: usize,
        mana_costs: &[String],
        excluded_sources: &BTreeSet<String>,
        spending_card: Option<&CardDefinition>,
        ability_source: Option<&CardDefinition>,
        spending_source_zone: Option<&str>,
    ) -> Option<ManaPayment> {
        let mut resolve = |permanent: &CardInstance, spending_card: Option<&CardDefinition>| {
            Ok::<_, std::convert::Infallible>(self.mana_choices_for_permanent(
                permanent,
                spending_card,
                false,
                false,
            ))
        };
        match self.try_plan_mana_payment(
            player_index,
            mana_costs,
            excluded_sources,
            spending_card,
            ability_source,
            spending_source_zone,
            &mut resolve,
        ) {
            Ok(payment) => payment,
            Err(never) => match never {},
        }
    }

    pub(super) fn try_plan_mana_payment<E, F>(
        &self,
        player_index: usize,
        mana_costs: &[String],
        excluded_sources: &BTreeSet<String>,
        spending_card: Option<&CardDefinition>,
        ability_source: Option<&CardDefinition>,
        spending_source_zone: Option<&str>,
        resolve: &mut F,
    ) -> Result<Option<ManaPayment>, E>
    where
        F: FnMut(&CardInstance, Option<&CardDefinition>) -> Result<Vec<ManaChoice>, E>,
    {
        let started = Instant::now();
        let mut requirement = ManaRequirement::default();
        for mana_cost in mana_costs {
            let Some(parsed) = parse_mana_requirement(mana_cost) else {
                return Ok(None);
            };
            requirement.add(&parsed);
        }
        self.try_plan_mana_requirement(
            player_index,
            requirement,
            excluded_sources,
            spending_card,
            ability_source,
            spending_source_zone,
            resolve,
            started,
        )
    }

    /// Shared typed search kernel. The start instant keeps the legacy string
    /// adapter's existing budget boundary; typed callers start at this search.
    pub(super) fn try_plan_mana_requirement<E, F>(
        &self,
        player_index: usize,
        requirement: ManaRequirement,
        excluded_sources: &BTreeSet<String>,
        spending_card: Option<&CardDefinition>,
        ability_source: Option<&CardDefinition>,
        spending_source_zone: Option<&str>,
        resolve: &mut F,
        started: Instant,
    ) -> Result<Option<ManaPayment>, E>
    where
        F: FnMut(&CardInstance, Option<&CardDefinition>) -> Result<Vec<ManaChoice>, E>,
    {
        if requirement.is_empty() {
            return Ok(Some(ManaPayment::default()));
        }
        let player = &self.state.players[player_index];
        let eligible_pool_indices = player
            .mana_pool
            .iter()
            .enumerate()
            .filter(|(_, mana)| {
                mana_postcost_ordered::mana_pool_entry_can_pay(
                    mana,
                    spending_card,
                    ability_source,
                    spending_source_zone,
                )
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        let mut pool_indices = Vec::new();
        let mut mana = Vec::new();
        if requirement.snow == 0 {
            for (symbol, required) in &requirement.colored {
                let matching_pool_indices = eligible_pool_indices
                    .iter()
                    .copied()
                    .filter(|pool_index| {
                        !pool_indices.contains(pool_index)
                            && player.mana_pool[*pool_index].symbol == *symbol
                    })
                    .take((*required).max(0) as usize)
                    .collect::<Vec<_>>();
                for pool_index in matching_pool_indices {
                    pool_indices.push(pool_index);
                    mana.push((
                        player.mana_pool[pool_index].symbol.clone(),
                        player.mana_pool[pool_index]
                            .spend_restriction
                            .as_ref()
                            .and_then(|restriction| restriction["producedBySnowSource"].as_bool())
                            == Some(true),
                    ));
                }
            }
            let generic_pool_indices = eligible_pool_indices
                .iter()
                .copied()
                .filter(|pool_index| !pool_indices.contains(pool_index))
                .take(requirement.generic.max(0) as usize)
                .collect::<Vec<_>>();
            for pool_index in generic_pool_indices {
                pool_indices.push(pool_index);
                mana.push((
                    player.mana_pool[pool_index].symbol.clone(),
                    player.mana_pool[pool_index]
                        .spend_restriction
                        .as_ref()
                        .and_then(|restriction| restriction["producedBySnowSource"].as_bool())
                        == Some(true),
                ));
            }
        }
        let mut sources = Vec::new();
        for permanent in self.state.players[player_index]
            .battlefield
            .iter()
            .filter(|permanent| {
                !(excluded_sources.contains(&permanent.instance_id)
                    || self.permanent_cannot_pay_tap_symbol(permanent))
            })
        {
            let choices = resolve(permanent, spending_card)?
                .into_iter()
                .filter(|choice| {
                    choice.spend_restriction.as_ref().is_none_or(|restriction| {
                        value_kind(restriction) != Some("castSpellFromZone")
                            || super::mana_spending_policy::cast_from_zone_permits(
                                restriction,
                                spending_card,
                                spending_source_zone,
                            )
                    })
                })
                .collect::<Vec<_>>();
            if !choices.is_empty() {
                sources.push((permanent.instance_id.clone(), choices));
            }
        }
        // Among sources of the same kind, spend first those whose colors the
        // rest of the hand needs least (see `mana_hand_preference`).
        let demand = self.hand_color_demand(player_index, spending_card);
        let source_colors = |choices: &[ManaChoice]| {
            mana_hand_preference::produced_colors(
                choices.iter().flat_map(|choice| choice.symbols.iter()),
            )
        };
        let mut supply = [0_u32; 5];
        for (_, choices) in &sources {
            mana_hand_preference::add_supply(&mut supply, &source_colors(choices));
        }
        let weights = mana_hand_preference::color_weights(&demand, &supply);
        sources.sort_by_cached_key(|(source_id, choices)| {
            let permanent = self.state.players[player_index]
                .battlefield
                .iter()
                .find(|candidate| candidate.instance_id == *source_id)
                .expect("mana source came from the battlefield");
            let restricted_for_spell = choices
                .iter()
                .any(|choice| choice.spend_restriction.is_some());
            let produces_only_colorless = choices.iter().all(|choice| {
                !choice.symbols.is_empty() && choice.symbols.iter().all(|symbol| symbol == "C")
            });
            let is_basic = permanent
                .definition
                .type_line
                .to_ascii_lowercase()
                .contains("basic land");
            let is_multicolor = choices
                .iter()
                .flat_map(|choice| choice.symbols.iter())
                .filter(|symbol| ["W", "U", "B", "R", "G"].contains(&symbol.as_str()))
                .collect::<BTreeSet<_>>()
                .len()
                > 1;
            let animated_land =
                is_land(&permanent.definition) && self.permanent_is_creature(permanent);
            // Sources whose every output costs more than a tap (sacrifice,
            // life, extra mana) are spent only when nothing cheaper can pay.
            let extra_cost = choices.iter().all(mana_choice_has_extra_cost);
            let priority = if extra_cost {
                6
            } else if animated_land {
                5
            } else if restricted_for_spell {
                0
            } else if produces_only_colorless {
                1
            } else if is_basic {
                2
            } else if is_multicolor {
                4
            } else {
                3
            };
            // Restricted, ordinary, animated-land and extra-cost sources stay
            // in that order; within the ordinary ones the hand decides first.
            let class = match priority {
                0 => 0,
                1..=4 => 1,
                other => other,
            };
            let hand_cost =
                mana_hand_preference::preference_cost(&weights, &source_colors(choices));
            (class, hand_cost, priority, source_id.clone())
        });

        let pool_options = eligible_pool_indices
            .iter()
            .map(|index| {
                (
                    *index,
                    player.mana_pool[*index].symbol.clone(),
                    player.mana_pool[*index]
                        .spend_restriction
                        .as_ref()
                        .and_then(|restriction| restriction["producedBySnowSource"].as_bool())
                        == Some(true),
                )
            })
            .collect::<Vec<_>>();
        let mut used_pool = pool_options
            .iter()
            .map(|(index, _, _)| pool_indices.contains(index))
            .collect::<Vec<_>>();
        let mut used = vec![false; sources.len()];
        let mut selected = Vec::new();
        let mut phyrexian_life_paid = 0;
        let mut failed_states = BTreeSet::new();
        let found = search_payment(
            &pool_options,
            &sources,
            &requirement,
            &mut used_pool,
            &mut used,
            &mut pool_indices,
            &mut selected,
            &mut mana,
            self.state.players[player_index].life,
            &mut phyrexian_life_paid,
            &mut failed_states,
        );
        if selected
            .iter()
            .any(|activation| !activation.activation_requirement.is_empty())
        {
            selected.reverse();
        }
        let elapsed = started.elapsed();
        if elapsed >= Duration::from_millis(250) {
            eprintln!(
                "[engine-slow] mana-payment elapsedMs={} player={} requirement={:?} card={:?} sources={} choices={} selected={} found={}",
                elapsed.as_millis(),
                player.id,
                requirement,
                spending_card.map(|card| card.name.as_str()),
                sources.len(),
                sources
                    .iter()
                    .map(|(_, choices)| choices.len())
                    .sum::<usize>(),
                selected.len(),
                found,
            );
        }
        let cant_be_countered = selected.iter().any(|activation| {
            sources
                .iter()
                .find(|(source_id, _)| *source_id == activation.source_id)
                .and_then(|(_, choices)| {
                    choices.iter().find(|choice| {
                        choice.origin == activation.origin && choice.symbols == activation.symbols
                    })
                })
                .and_then(|choice| choice.spend_restriction.as_ref())
                .is_some_and(|restriction| {
                    super::mana_retention::makes_spell_uncounterable(restriction, spending_card)
                })
        }) || pool_indices.iter().any(|pool_index| {
            player.mana_pool[*pool_index]
                .spend_restriction
                .as_ref()
                .is_some_and(|restriction| {
                    super::mana_retention::makes_spell_uncounterable(restriction, spending_card)
                })
        });
        Ok(found.then_some(ManaPayment {
            activations: selected,
            phyrexian_life_paid,
            pool_symbols: pool_indices
                .iter()
                .map(|pool_index| player.mana_pool[*pool_index].symbol.clone())
                .collect(),
            pool_indices,
            cant_be_countered,
            ordered: false,
        }))
    }
}

/// Whether producing this output costs anything beyond tapping its source:
/// sacrificing it (Lotus Petal, Treasure), life, or additional mana
/// (Chromatic Sphere). Automatic payment uses such outputs last.
pub(super) fn mana_choice_has_extra_cost(choice: &ManaChoice) -> bool {
    mana_cost_tier(choice, true) > 0
}

/// 0: only taps. 1: life or a side effect beyond the mana (Ancient Tomb).
/// 2: sacrifices its source or costs extra mana (Lotus Petal, Chromatic
/// Sphere, Treasure). Lower tiers are preferred by automatic payment.
pub(super) fn mana_cost_tier(choice: &ManaChoice, pure_production: bool) -> u8 {
    if choice.sacrifices_source || !choice.activation_requirement.is_empty() {
        2
    } else if choice.life_cost > 0 || !pure_production {
        1
    } else {
        0
    }
}

fn missing_colored_symbol(
    mana: &[(String, bool)],
    requirement: &ManaRequirement,
) -> Option<String> {
    requirement.colored.iter().find_map(|(symbol, required)| {
        let available = mana
            .iter()
            .filter(|(candidate, _)| candidate == symbol)
            .count() as i32;
        (available < *required).then(|| symbol.clone())
    })
}

fn search_payment(
    pool_options: &[(usize, String, bool)],
    sources: &[(String, Vec<ManaChoice>)],
    requirement: &ManaRequirement,
    used_pool: &mut [bool],
    used: &mut [bool],
    selected_pool: &mut Vec<usize>,
    selected: &mut Vec<ManaActivation>,
    mana: &mut Vec<(String, bool)>,
    remaining_life: i32,
    phyrexian_life_paid: &mut i32,
    failed_states: &mut BTreeSet<ManaPaymentSearchState>,
) -> bool {
    let available_phyrexian_payment = phyrexian_life_payment(mana, requirement, remaining_life);
    if available_phyrexian_payment == Some(0) {
        *phyrexian_life_paid = 0;
        return true;
    }

    let symbol_counts = mana
        .iter()
        .fold(BTreeMap::new(), |mut counts, (symbol, _)| {
            *counts.entry(symbol.clone()).or_default() += 1;
            counts
        });
    let search_state = ManaPaymentSearchState {
        requirement_colored: requirement.colored.clone(),
        requirement_generic: requirement.generic,
        requirement_hybrid: requirement.hybrid.clone(),
        requirement_phyrexian: requirement.phyrexian.clone(),
        requirement_snow: requirement.snow,
        remaining_life,
        symbols: symbol_counts.clone(),
        snow_mana: mana.iter().filter(|(_, snow)| *snow).count(),
        used_pool: used_pool.to_vec(),
        used_sources: used.to_vec(),
    };
    if failed_states.contains(&search_state) {
        return false;
    }

    let available_pool = pool_options
        .iter()
        .enumerate()
        .filter(|(index, _)| !used_pool[*index])
        .count();
    let available_source_mana = sources
        .iter()
        .enumerate()
        .filter(|(index, _)| !used[*index])
        .map(|(_, (_, choices))| {
            choices
                .iter()
                .filter(|choice| choice.life_cost <= remaining_life)
                .map(|choice| choice.symbols.len())
                .max()
                .unwrap_or(0)
        })
        .sum::<usize>();
    let phyrexian_symbols = requirement
        .phyrexian
        .values()
        .map(|amount| (*amount).max(0))
        .sum::<i32>();
    let phyrexian_mana_required = (phyrexian_symbols - remaining_life.max(0) / 2).max(0);
    let required_mana = requirement.generic.max(0) as usize
        + requirement.snow.max(0) as usize
        + requirement
            .colored
            .values()
            .map(|amount| (*amount).max(0))
            .sum::<i32>() as usize
        + requirement.hybrid.len();
    let required_mana = required_mana + phyrexian_mana_required as usize;
    if mana.len() + available_pool + available_source_mana < required_mana {
        failed_states.insert(search_state);
        return false;
    }
    for (required_symbol, required) in &requirement.colored {
        let available_from_pool = pool_options
            .iter()
            .enumerate()
            .filter(|(index, (_, symbol, _))| !used_pool[*index] && symbol == required_symbol)
            .count();
        let available_from_sources = sources
            .iter()
            .enumerate()
            .filter(|(index, _)| !used[*index])
            .map(|(_, (_, choices))| {
                choices
                    .iter()
                    .filter(|choice| choice.life_cost <= remaining_life)
                    .map(|choice| {
                        choice
                            .symbols
                            .iter()
                            .filter(|symbol| *symbol == required_symbol)
                            .count()
                    })
                    .max()
                    .unwrap_or(0)
            })
            .sum::<usize>();
        if symbol_counts.get(required_symbol).copied().unwrap_or(0)
            + available_from_pool
            + available_from_sources
            < (*required).max(0) as usize
        {
            failed_states.insert(search_state);
            return false;
        }
    }

    let available_snow = mana.iter().filter(|(_, snow)| *snow).count()
        + pool_options
            .iter()
            .enumerate()
            .filter(|(index, (_, _, snow))| !used_pool[*index] && *snow)
            .count()
        + sources
            .iter()
            .enumerate()
            .filter(|(index, _)| !used[*index])
            .map(|(_, (_, choices))| {
                choices
                    .iter()
                    .filter(|choice| choice.life_cost <= remaining_life && choice.snow)
                    .map(|choice| choice.symbols.len())
                    .max()
                    .unwrap_or(0)
            })
            .sum::<usize>();
    if available_snow < requirement.snow.max(0) as usize {
        failed_states.insert(search_state);
        return false;
    }

    let missing_color = missing_colored_symbol(mana, requirement);
    for (pool_option_index, (pool_index, symbol, snow)) in pool_options.iter().enumerate() {
        if used_pool[pool_option_index]
            || missing_color
                .as_ref()
                .is_some_and(|missing| missing != symbol)
        {
            continue;
        }

        used_pool[pool_option_index] = true;
        selected_pool.push(*pool_index);
        mana.push((symbol.clone(), *snow));
        if search_payment(
            pool_options,
            sources,
            requirement,
            used_pool,
            used,
            selected_pool,
            selected,
            mana,
            remaining_life,
            phyrexian_life_paid,
            failed_states,
        ) {
            return true;
        }
        mana.pop();
        selected_pool.pop();
        used_pool[pool_option_index] = false;
    }

    for (source_index, (source_id, choices)) in sources.iter().enumerate() {
        if used[source_index] {
            continue;
        }
        for choice in choices {
            if choice.life_cost > remaining_life {
                continue;
            }
            if missing_color
                .as_ref()
                .is_some_and(|symbol| !choice.symbols.contains(symbol))
            {
                continue;
            }

            used[source_index] = true;
            let symbol_count = mana.len();
            mana.extend(
                choice
                    .symbols
                    .iter()
                    .cloned()
                    .map(|symbol| (symbol, choice.snow)),
            );
            selected.push(ManaActivation {
                source_id: source_id.clone(),
                origin: choice.origin.clone(),
                symbols: choice.symbols.clone(),
                life_cost: choice.life_cost,
                activation_requirement: choice.activation_requirement.clone(),
                sacrifices_source: choice.sacrifices_source,
                declaration: None,
            });
            let mut branch_requirement = requirement.clone();
            branch_requirement.add(&choice.activation_requirement);

            if search_payment(
                pool_options,
                sources,
                &branch_requirement,
                used_pool,
                used,
                selected_pool,
                selected,
                mana,
                remaining_life - choice.life_cost,
                phyrexian_life_paid,
                failed_states,
            ) {
                return true;
            }

            selected.pop();
            mana.truncate(symbol_count);
            used[source_index] = false;
        }
    }
    if let Some(life_paid) = available_phyrexian_payment {
        *phyrexian_life_paid = life_paid;
        return true;
    }
    failed_states.insert(search_state);
    false
}

impl GameEngine {
    /// Searches actual activation order. The projection pays each activation's
    /// declared costs and produces its mana before exposing the next state.
    /// Pool indices in the result refer to that final projected pool.
    #[cfg(test)]
    pub(super) fn try_plan_ordered_mana_requirement<P>(
        requirement: &ManaRequirement,
        project: &mut P,
    ) -> Result<Option<ManaPayment>, EngineError>
    where
        P: FnMut(&[ManaActivation]) -> Result<OrderedManaState, EngineError>,
    {
        Self::try_plan_ordered_mana_requirement_for_hand(requirement, [0; 5], project)
    }

    /// `try_plan_ordered_mana_requirement` for a payer whose rest of the
    /// hand asks for `demand` (see `mana_hand_preference`). At each node the
    /// search tries first the activations whose source's colors the hand
    /// needs least; every activation is still tried, so only the payment
    /// found first changes. The payment found then gives up each activation
    /// it can still pay without (see `trim_ordered_payment`).
    pub(super) fn try_plan_ordered_mana_requirement_for_hand<P>(
        requirement: &ManaRequirement,
        demand: mana_hand_preference::HandColorDemand,
        project: &mut P,
    ) -> Result<Option<ManaPayment>, EngineError>
    where
        P: FnMut(&[ManaActivation]) -> Result<OrderedManaState, EngineError>,
    {
        if requirement.is_empty() {
            return Ok(Some(ManaPayment {
                ordered: true,
                ..ManaPayment::default()
            }));
        }
        fn visit<P>(
            requirement: &ManaRequirement,
            project: &mut P,
            prefix: &mut Vec<ManaActivation>,
            ranks: &mut Vec<Option<(u32, usize)>>,
            projections: &mut usize,
            max_tier: u8,
            skipped: &mut bool,
            preference: &mut OrderedPreference,
        ) -> Result<Option<ManaPayment>, EngineError>
        where
            P: FnMut(&[ManaActivation]) -> Result<OrderedManaState, EngineError>,
        {
            // Exhaustion is an explicit unsupported search, never a proof that
            // no legal payment exists. The pure production path has no such DFS.
            const MAX_PROJECTIONS: usize = 4096;
            const MAX_ACTIVATIONS: usize = 128;
            if *projections >= MAX_PROJECTIONS {
                return Err(EngineError::new(
                    "ordered mana payment search exceeded its projection budget",
                ));
            }
            *projections += 1;
            let state = project(prefix)?;
            let distinct_indices = state
                .available_mana
                .iter()
                .map(|(index, _, _)| *index)
                .collect::<BTreeSet<_>>();
            if distinct_indices.len() != state.available_mana.len() {
                return Err(EngineError::new(
                    "ordered mana projection contains a duplicate physical pool index",
                ));
            }

            if prefix.is_empty() {
                preference.root_pool = Some((state.available_mana.clone(), state.available_life));
            }
            if let Some(payment) = payment_from_world(requirement, prefix, &state) {
                return Ok(Some(payment));
            }

            let mut unresolved_branch = state.deferred_branch_error;
            if state.choices.is_empty() {
                return match unresolved_branch {
                    Some(error) => Err(error),
                    None => Ok(None),
                };
            }
            // Closed production: every continuation activates some of these
            // fixed-output producers, at most once per source. A pass limited
            // to cheaper cost tiers only reaches its admitted producers; it
            // records the skipped ones so the next pass still runs.
            if state.closed_production
                && closed_production_cannot_pay(
                    requirement,
                    state
                        .available_mana
                        .iter()
                        .map(|(_, symbol, _)| symbol.as_str()),
                    state
                        .choices
                        .iter()
                        .filter(|option| {
                            option.spendable_symbols > 0 && option.cost_tier <= max_tier
                        })
                        .map(|option| {
                            (
                                option.source_id.as_str(),
                                option.choice.symbols.as_slice(),
                                mana_units_spent(&option.choice.activation_requirement),
                            )
                        }),
                )
            {
                if state
                    .choices
                    .iter()
                    .any(|option| option.cost_tier > max_tier)
                {
                    *skipped = true;
                }
                return Ok(None);
            }
            if prefix.len() >= MAX_ACTIVATIONS {
                return Err(EngineError::new(
                    "ordered mana payment search exceeded its activation depth",
                ));
            }
            let last_rank = ranks.last().copied().flatten();
            let choices = preference.order(state.choices);
            for (cost, option) in choices {
                if option.cost_tier > max_tier {
                    *skipped = true;
                    continue;
                }
                // Commuting activations are explored in one order only, the
                // hand's preference then battlefield order: a permutation
                // reaches the same world and is visited after its ordered
                // twin, so it cannot be the first payment found.
                let key = option.commuting_rank.map(|rank| (cost, rank));
                if let (Some(last), Some(key)) = (last_rank, key)
                    && key < last
                {
                    continue;
                }
                ranks.push(key);
                prefix.push(ManaActivation {
                    source_id: option.source_id,
                    origin: option.choice.origin.clone(),
                    symbols: option.choice.symbols,
                    life_cost: option.choice.life_cost,
                    activation_requirement: option.choice.activation_requirement,
                    sacrifices_source: option.choice.sacrifices_source,
                    declaration: Some(Box::new(option.declaration)),
                });
                let outcome = visit(
                    requirement,
                    project,
                    prefix,
                    ranks,
                    projections,
                    max_tier,
                    skipped,
                    preference,
                );
                prefix.pop();
                ranks.pop();
                match outcome {
                    Ok(Some(payment)) => return Ok(Some(payment)),
                    Ok(None) => {}
                    Err(error) => {
                        // Other complete branches can still prove a payment.
                        // An unexamined/unsupported branch precludes Ok(None).
                        if unresolved_branch.is_none() {
                            unresolved_branch = Some(error);
                        }
                        if *projections >= MAX_PROJECTIONS {
                            break;
                        }
                    }
                }
            }
            match unresolved_branch {
                Some(error) => Err(error),
                None => Ok(None),
            }
        }

        // Prefer a payment that only taps, then one with side effects or
        // life (Ancient Tomb), and only then sources that sacrifice
        // themselves or cost extra mana (Lotus Petal). A cheaper pass that
        // skipped a source falls back to the next one with a fresh budget.
        let mut preference = OrderedPreference {
            demand,
            weights: None,
            source_colors: BTreeMap::new(),
            root_pool: None,
        };
        for max_tier in 0..=2 {
            let mut skipped = false;
            let outcome = visit(
                requirement,
                project,
                &mut Vec::new(),
                &mut Vec::new(),
                &mut 0,
                max_tier,
                &mut skipped,
                &mut preference,
            );
            if let Ok(Some(payment)) = outcome {
                return Ok(Some(trim_ordered_payment(
                    requirement,
                    payment,
                    project,
                    &preference,
                )));
            }
            // A pass that skipped nothing explored the whole search.
            if !skipped || max_tier == 2 {
                return outcome;
            }
        }
        unreachable!("the last pass admits every cost tier")
    }
}

/// The payment `state`, the world after `prefix`, can make from its pool
/// (the ordinary allocator with no hypothetical sources: it handles
/// hybrid, snow and Phyrexian requirements from the actual final pool and
/// remaining life; activation costs are already paid).
fn payment_from_world(
    requirement: &ManaRequirement,
    prefix: &[ManaActivation],
    state: &OrderedManaState,
) -> Option<ManaPayment> {
    let mut used_pool = vec![false; state.available_mana.len()];
    let mut used_sources = Vec::new();
    let mut selected_pool = Vec::new();
    let mut selected_sources = Vec::new();
    let mut mana = Vec::new();
    let mut phyrexian_life_paid = 0;
    let mut failed_states = BTreeSet::new();
    if !search_payment(
        &state.available_mana,
        &[],
        requirement,
        &mut used_pool,
        &mut used_sources,
        &mut selected_pool,
        &mut selected_sources,
        &mut mana,
        state.available_life,
        &mut phyrexian_life_paid,
        &mut failed_states,
    ) {
        return None;
    }
    let pool_symbols = selected_pool
        .iter()
        .map(|index| {
            state
                .available_mana
                .iter()
                .find(|(pool_index, _, _)| pool_index == index)
                .expect("allocator selected an index from its pool options")
                .1
                .clone()
        })
        .collect();
    let cant_be_countered = selected_pool.iter().any(|index| {
        state
            .available_mana_cant_be_countered_indices
            .contains(index)
    });
    Some(ManaPayment {
        activations: prefix.to_vec(),
        phyrexian_life_paid,
        pool_indices: selected_pool,
        pool_symbols,
        cant_be_countered,
        ordered: true,
    })
}

/// `payment` without the activations it does not need. The depth-first
/// search stops at the first payable world, so it can pass through
/// sources that add nothing the cost uses (four Forests before the Plains
/// that pays {W}). Only a payment whose activations add more mana than it
/// spends can hold such an activation. Each is dropped, the one the hand
/// needs most first, when the root pool plus the outputs of the activations
/// kept still pays the cost and those activations' own costs: arithmetic,
/// without a projection. The trimmed activations are then projected once
/// for real. Only if that world does not pay (an activation's order
/// mattered) is each removal projected in turn; a payment no trial
/// improves is kept unchanged.
fn trim_ordered_payment<P>(
    requirement: &ManaRequirement,
    payment: ManaPayment,
    project: &mut P,
    preference: &OrderedPreference,
) -> ManaPayment
where
    P: FnMut(&[ManaActivation]) -> Result<OrderedManaState, EngineError>,
{
    let produced = payment
        .activations
        .iter()
        .map(|activation| activation.symbols.len())
        .sum::<usize>();
    if produced <= payment.pool_indices.len() || requirement.snow > 0 {
        return payment;
    }
    let Some((root_pool, root_life)) = &preference.root_pool else {
        return payment;
    };
    let next_index = root_pool
        .iter()
        .map(|(index, _, _)| index + 1)
        .max()
        .unwrap_or(0);
    let activations = payment.activations.clone();
    let kept_activations = |kept: &[bool]| {
        activations
            .iter()
            .zip(kept)
            .filter(|(_, kept)| **kept)
            .map(|(activation, _)| activation.clone())
            .collect::<Vec<_>>()
    };
    let projected = |project: &mut P, trial: &[ManaActivation]| {
        project(trial)
            .ok()
            .filter(|state| {
                state
                    .available_mana
                    .iter()
                    .map(|(index, _, _)| *index)
                    .collect::<BTreeSet<_>>()
                    .len()
                    == state.available_mana.len()
            })
            .and_then(|state| payment_from_world(requirement, trial, &state))
    };
    let pays = |kept: &[bool]| {
        let mut pool = root_pool.clone();
        let mut total = requirement.clone();
        for (activation, _) in activations.iter().zip(kept).filter(|(_, kept)| **kept) {
            total.add(&activation.activation_requirement);
            for symbol in &activation.symbols {
                pool.push((next_index + pool.len(), symbol.clone(), false));
            }
        }
        let mut used_pool = vec![false; pool.len()];
        search_payment(
            &pool,
            &[],
            &total,
            &mut used_pool,
            &mut Vec::new(),
            &mut Vec::new(),
            &mut Vec::new(),
            &mut Vec::new(),
            *root_life,
            &mut 0,
            &mut BTreeSet::new(),
        )
    };
    let mut candidates = payment
        .activations
        .iter()
        .enumerate()
        .map(|(index, activation)| (preference.cost(&activation.source_id), index))
        .collect::<Vec<_>>();
    candidates.sort_by(|left, right| right.cmp(left));
    let mut kept = vec![true; payment.activations.len()];
    for (_, index) in &candidates {
        kept[*index] = false;
        if !pays(&kept) {
            kept[*index] = true;
        }
    }
    if kept.iter().all(|kept| *kept) {
        return payment;
    }
    if let Some(trimmed) = projected(project, &kept_activations(&kept)) {
        return trimmed;
    }
    let mut payment = payment;
    let mut kept = vec![true; activations.len()];
    for (_, index) in candidates {
        kept[index] = false;
        match projected(project, &kept_activations(&kept)) {
            Some(trimmed) => payment = trimmed,
            None => kept[index] = true,
        }
    }
    payment
}

/// The order in which the ordered search tries one node's activations.
struct OrderedPreference {
    demand: mana_hand_preference::HandColorDemand,
    /// Read from the root world's producers, the sources still untapped.
    weights: Option<mana_hand_preference::ColorWeights>,
    /// Every color each root producer can add: spending it for one of its
    /// outputs gives up the others.
    source_colors: BTreeMap<String, [bool; 5]>,
    /// The root world's pool and life, read by `trim_ordered_payment`.
    root_pool: Option<(Vec<(usize, String, bool)>, i32)>,
}

impl OrderedPreference {
    /// What spending `source_id` takes from the rest of the hand.
    fn cost(&self, source_id: &str) -> u32 {
        match (&self.weights, self.source_colors.get(source_id)) {
            (Some(weights), Some(colors)) => mana_hand_preference::preference_cost(weights, colors),
            _ => 0,
        }
    }

    /// `choices`, each with its cost, those whose source's colors the hand
    /// needs least first, the projection's order breaking ties. A
    /// permutation: every activation stays, and with nothing in hand the
    /// order is unchanged.
    fn order(
        &mut self,
        choices: Vec<mana_postcost_ordered::OrderedManaChoice>,
    ) -> Vec<(u32, mana_postcost_ordered::OrderedManaChoice)> {
        if self.weights.is_none() {
            for option in &choices {
                let colors = self
                    .source_colors
                    .entry(option.source_id.clone())
                    .or_default();
                for (held, added) in colors.iter_mut().zip(mana_hand_preference::produced_colors(
                    option.choice.symbols.iter(),
                )) {
                    *held |= added;
                }
            }
            let mut supply = [0_u32; 5];
            for colors in self.source_colors.values() {
                mana_hand_preference::add_supply(&mut supply, colors);
            }
            self.weights = Some(mana_hand_preference::color_weights(&self.demand, &supply));
        }
        if self.demand.iter().all(|demand| *demand == 0) {
            return choices.into_iter().map(|option| (0, option)).collect();
        }
        let mut keyed = choices
            .into_iter()
            .map(|option| (self.cost(&option.source_id), option))
            .collect::<Vec<_>>();
        if !keyed.windows(2).all(|pair| pair[0].0 <= pair[1].0) {
            keyed.sort_by_key(|(cost, _)| *cost);
        }
        keyed
    }
}

/// Whether no selection of at most one output per source, added to the
/// pool, can hold the requirement's mana: fewer units than its colored,
/// generic, snow and hybrid symbols (Phyrexian symbols can be paid with
/// life, CR 107.4f), or fewer of one colored symbol than it requires.
/// `outputs` are the spendable outputs, several per source when it has
/// alternatives, each with the mana units its own activation cost spends
/// (a filter such as `{1}, {T}: Add one mana of any color` spends one).
/// That mana comes from the same pool and producers, so a source adds at
/// most its output less what it spends to the total; for one set of
/// colors it may still add its whole output there.
/// The mana units a mana ability's own cost spends at least: every
/// symbol but Phyrexian ones, which life can pay (CR 107.4f).
pub(super) fn mana_units_spent(requirement: &ManaRequirement) -> usize {
    let positive = |amount: i32| usize::try_from(amount.max(0)).unwrap_or(0);
    positive(requirement.generic)
        + positive(requirement.snow)
        + requirement
            .colored
            .values()
            .copied()
            .map(positive)
            .sum::<usize>()
        + requirement.hybrid.len()
}

pub(super) fn closed_production_cannot_pay<'a>(
    requirement: &ManaRequirement,
    pool: impl Iterator<Item = &'a str>,
    outputs: impl Iterator<Item = (&'a str, &'a [String], usize)>,
) -> bool {
    let positive = |amount: i32| usize::try_from(amount.max(0)).unwrap_or(0);
    let pool = pool.collect::<Vec<_>>();
    let mut choices_by_source = BTreeMap::<&str, Vec<(&[String], usize)>>::new();
    for (source, symbols, spent) in outputs {
        choices_by_source
            .entry(source)
            .or_default()
            .push((symbols, spent));
    }
    let total = pool.len()
        + choices_by_source
            .values()
            .map(|choices| {
                choices
                    .iter()
                    .map(|(symbols, spent)| symbols.len().saturating_sub(*spent))
                    .max()
                    .unwrap_or(0)
            })
            .sum::<usize>();
    let required = positive(requirement.generic)
        + positive(requirement.snow)
        + requirement
            .colored
            .values()
            .copied()
            .map(positive)
            .sum::<usize>()
        + requirement.hybrid.len();
    if total < required {
        return true;
    }
    // Hall's condition: every set of required colored symbols needs at
    // least as many units able to pay one of them, counting each source's
    // best single output for that set (a source activates at most once).
    // Singleton sets are the per-symbol bound.
    let colors = requirement
        .colored
        .iter()
        .filter(|(_, amount)| positive(**amount) > 0)
        .collect::<Vec<_>>();
    (1_usize..(1 << colors.len())).any(|mask| {
        let selected = |symbol: &str| {
            colors
                .iter()
                .enumerate()
                .any(|(index, (color, _))| mask & (1 << index) != 0 && color.as_str() == symbol)
        };
        let needed = colors
            .iter()
            .enumerate()
            .filter(|(index, _)| mask & (1 << index) != 0)
            .map(|(_, (_, amount))| positive(**amount))
            .sum::<usize>();
        let available = pool.iter().filter(|symbol| selected(symbol)).count()
            + choices_by_source
                .values()
                .map(|choices| {
                    choices
                        .iter()
                        .map(|(symbols, _)| {
                            symbols.iter().filter(|symbol| selected(symbol)).count()
                        })
                        .max()
                        .unwrap_or(0)
                })
                .sum::<usize>();
        available < needed
    })
}

/// The mana a cast record distinguishes (CR 106.1, 601.2h): the five colors
/// and colorless mana.
const SPENT_MANA_SYMBOLS: [&str; 6] = ["W", "U", "B", "R", "G", "C"];

/// The record a permanent keeps of the mana spent to cast it (CR 601.2h):
/// threshold flags `manaSpent:SYMBOL:N` and `manaSpent:total:N`, and the
/// marker `manaSpentRecorded` that distinguishes zero from an absent record.
pub(super) fn record_mana_spent_flags(
    flags: &mut BTreeMap<String, bool>,
    decisions: &BTreeMap<String, Value>,
) {
    for symbol in SPENT_MANA_SYMBOLS {
        let count = mana_symbol_spent_count(decisions, symbol);
        for threshold in 1..=count {
            flags.insert(format!("manaSpent:{symbol}:{threshold}"), true);
        }
    }
    let total = usize::try_from(mana_spent_from_cast_decisions(decisions)).unwrap_or(0);
    for threshold in 1..=total {
        flags.insert(format!("manaSpent:total:{threshold}"), true);
    }
    flags.insert("manaSpentRecorded".to_string(), true);
}

/// `manaSpentToCast { spell, symbol? }`: the mana of one symbol, or all the
/// mana, spent to cast a spell. `spell` is the ability's own source or the
/// spell a cast trigger observed.
pub(super) fn mana_spent_to_cast_supported(expression: &Value) -> bool {
    matches!(
        value_kind(&expression["spell"]),
        Some("self" | "triggeringSpell")
    ) && expression.get("symbol").is_none_or(|symbol| {
        symbol
            .as_str()
            .is_some_and(|symbol| SPENT_MANA_SYMBOLS.contains(&symbol))
    })
}

/// The amount a cast record answers: one symbol's count, or the total.
fn counted_from_cast_decisions(decisions: &BTreeMap<String, Value>, symbol: Option<&str>) -> i32 {
    match symbol {
        Some(symbol) => {
            i32::try_from(mana_symbol_spent_count(decisions, symbol)).unwrap_or(i32::MAX)
        }
        None => mana_spent_from_cast_decisions(decisions),
    }
}

/// The amount a permanent's record answers. A permanent that was not cast
/// had no mana spent to cast it; a cast permanent without a record is
/// unknown (`None`), never zero.
fn counted_from_permanent_record(card: &CardInstance, symbol: Option<&str>) -> Option<i32> {
    if !card.flags.get("wasCast").copied().unwrap_or(false) {
        return Some(0);
    }
    if !card
        .flags
        .get("manaSpentRecorded")
        .copied()
        .unwrap_or(false)
    {
        return None;
    }
    let key = symbol.unwrap_or("total");
    let mut count = 0_i32;
    while card
        .flags
        .get(&format!("manaSpent:{key}:{}", count + 1))
        .copied()
        .unwrap_or(false)
    {
        count += 1;
    }
    Some(count)
}

/// The per-symbol record of the spell a cast trigger observed, written in
/// the trigger's decisions when the spell became cast.
pub(super) fn triggering_spell_mana_spent_record(
    cast_decisions: &BTreeMap<String, Value>,
) -> Value {
    let mut record = serde_json::Map::new();
    for symbol in SPENT_MANA_SYMBOLS {
        record.insert(
            symbol.to_string(),
            Value::from(counted_from_cast_decisions(cast_decisions, Some(symbol))),
        );
    }
    record.insert(
        "total".to_string(),
        Value::from(mana_spent_from_cast_decisions(cast_decisions)),
    );
    Value::Object(record)
}

impl GameEngine {
    /// The source's own record: its cast decisions while it is the spell
    /// being resolved, else the record of its battlefield incarnation.
    fn source_mana_spent(
        &self,
        source: &CardInstance,
        cast_decisions: Option<&BTreeMap<String, Value>>,
        symbol: Option<&str>,
    ) -> Option<i32> {
        if let Some(decisions) = cast_decisions {
            return Some(counted_from_cast_decisions(decisions, symbol));
        }
        let card = self
            .permanent_position(&source.instance_id)
            .map(|(player, index)| &self.state.players[player].battlefield[index])
            .unwrap_or(source);
        counted_from_permanent_record(card, symbol)
    }

    /// `manaSpentToCast` evaluated with a source and decisions (intervening
    /// `if`, static abilities): the source's permanent record, or the
    /// observed spell's record in the trigger's decisions.
    pub(super) fn mana_spent_to_cast(
        &self,
        expression: &Value,
        source: Option<&CardInstance>,
        decisions: &BTreeMap<String, Value>,
    ) -> Option<i32> {
        let symbol = expression["symbol"].as_str();
        match value_kind(&expression["spell"]) {
            Some("self") => self.source_mana_spent(source?, None, symbol),
            Some("triggeringSpell") => triggering_spell_mana_spent(decisions, symbol),
            _ => None,
        }
    }

    /// `manaSpentToCast` during resolution: a resolving spell reads its own
    /// cast decisions; an ability reads its source's permanent record.
    pub(super) fn runtime_mana_spent_to_cast(
        &self,
        expression: &Value,
        stack_object: &StackObject,
    ) -> Option<i32> {
        let symbol = expression["symbol"].as_str();
        match value_kind(&expression["spell"]) {
            Some("self") => self.source_mana_spent(
                &stack_object.card,
                stack_object_is_spell(stack_object).then_some(&stack_object.decisions),
                symbol,
            ),
            Some("triggeringSpell") => triggering_spell_mana_spent(&stack_object.decisions, symbol),
            _ => None,
        }
    }
}

fn triggering_spell_mana_spent(
    decisions: &BTreeMap<String, Value>,
    symbol: Option<&str>,
) -> Option<i32> {
    decisions
        .get("triggeringSpellManaSpentBySymbol")?
        .get(symbol.unwrap_or("total"))?
        .as_i64()
        .and_then(|value| i32::try_from(value).ok())
}

#[cfg(test)]
#[path = "mana_payment_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "mana_payment_ordered_tests.rs"]
mod ordered_tests;

#[derive(Clone, Debug)]
pub(in crate::engine) struct ManaActivation {
    /// Full declaration for an ordered world-sensitive activation. Legacy pure
    /// projections carry no shadow execution or invented decision.
    pub(in crate::engine) declaration: Option<Box<LegalAction>>,
    pub(in crate::engine) source_id: String,
    pub(in crate::engine) origin: Option<ManaProgramOrigin>,
    pub(in crate::engine) symbols: Vec<String>,
    pub(in crate::engine) life_cost: i32,
    pub(in crate::engine) activation_requirement: ManaRequirement,
    pub(in crate::engine) sacrifices_source: bool,
}

#[derive(Clone, Debug)]
pub(in crate::engine) struct ManaChoice {
    /// Intrinsic/granted base production before event transformations.
    /// Printed rule producers retain their rule-index program instead.
    pub(in crate::engine) intrinsic_symbols: Option<Vec<String>>,
    pub(in crate::engine) origin: Option<ManaProgramOrigin>,
    pub(in crate::engine) symbols: Vec<String>,
    pub(in crate::engine) snow: bool,
    pub(in crate::engine) life_cost: i32,
    pub(in crate::engine) spend_restriction: Option<Value>,
    pub(in crate::engine) activation_requirement: ManaRequirement,
    pub(in crate::engine) sacrifices_source: bool,
}

#[derive(Clone, Debug, Default)]
pub(in crate::engine) struct ManaPayment {
    pub(in crate::engine) ordered: bool,
    pub(in crate::engine) activations: Vec<ManaActivation>,
    pub(in crate::engine) phyrexian_life_paid: i32,
    pub(in crate::engine) pool_indices: Vec<usize>,
    pub(in crate::engine) pool_symbols: Vec<String>,
    pub(in crate::engine) cant_be_countered: bool,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(in crate::engine) struct ManaPaymentSearchState {
    pub(in crate::engine) requirement_colored: BTreeMap<String, i32>,
    pub(in crate::engine) requirement_generic: i32,
    pub(in crate::engine) requirement_hybrid: Vec<Vec<String>>,
    pub(in crate::engine) requirement_phyrexian: BTreeMap<String, i32>,
    pub(in crate::engine) requirement_snow: i32,
    pub(in crate::engine) remaining_life: i32,
    pub(in crate::engine) symbols: BTreeMap<String, usize>,
    pub(in crate::engine) snow_mana: usize,
    pub(in crate::engine) used_pool: Vec<bool>,
    pub(in crate::engine) used_sources: Vec<bool>,
}

pub(in crate::engine) fn mana_payment_decision(payment: &ManaPayment) -> Value {
    let mut decisions = payment
        .activations
        .iter()
        .map(|activation| {
            let mut receipt = json!({
                "lifePaid": activation.life_cost,
                "mana": activation.symbols,
                "ruleIndex": activation.origin.as_ref().and_then(ManaProgramOrigin::native_index),
                "sacrificesSource": activation.sacrifices_source,
                "sourceId": activation.source_id,
            });
            if let Some(origin @ ManaProgramOrigin::Granted { .. }) = &activation.origin {
                receipt["grantedManaProgram"] = json!(origin);
            }
            if let Some(declaration) = &activation.declaration {
                receipt["activationDeclaration"] = json!(declaration);
            }
            receipt
        })
        .collect::<Vec<_>>();
    if payment.phyrexian_life_paid > 0 {
        decisions.push(json!({
            "kind": "phyrexianManaPayment",
            "lifePaid": payment.phyrexian_life_paid,
            "mana": [],
            "ruleIndex": null,
            "sourceId": null,
        }));
    }
    if payment.cant_be_countered || !payment.pool_symbols.is_empty() || payment.ordered {
        let mut metadata = json!({
            "kind": "manaPaymentMetadata",
            "cantBeCountered": payment.cant_be_countered,
            "manaPoolSymbols": payment.pool_symbols,
        });
        if payment.ordered {
            metadata["orderedManaPayment"] = Value::Bool(true);
        }
        decisions.push(metadata);
    }
    Value::Array(decisions)
}

pub(in crate::engine) fn mana_spent_from_cast_decisions(
    decisions: &BTreeMap<String, Value>,
) -> i32 {
    if mana_postcost_ordered::is_ordered_payment(decisions) {
        return decisions
            .get("manaPoolPayment")
            .and_then(Value::as_array)
            .and_then(|indices| i32::try_from(indices.len()).ok())
            .unwrap_or(0);
    }
    let activated_mana = decisions
        .get("manaPayment")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|payment| value_kind(payment) != Some("phyrexianManaPayment"))
        .map(|payment| {
            payment["mana"]
                .as_array()
                .map(|symbols| symbols.len())
                .unwrap_or(0)
        })
        .sum::<usize>();
    let pooled_mana = decisions
        .get("manaPoolPayment")
        .and_then(Value::as_array)
        .map(|indices| indices.len())
        .unwrap_or(0);
    i32::try_from(activated_mana.saturating_add(pooled_mana)).unwrap_or(i32::MAX)
}

pub(in crate::engine) fn mana_colors_spent_from_cast_decisions(
    decisions: &BTreeMap<String, Value>,
) -> i32 {
    if mana_postcost_ordered::is_ordered_payment(decisions) {
        return decisions
            .get("manaPayment")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|entry| value_kind(entry) == Some("manaPaymentMetadata"))
            .flat_map(|entry| entry["manaPoolSymbols"].as_array().into_iter().flatten())
            .filter_map(Value::as_str)
            .filter(|symbol| matches!(*symbol, "W" | "U" | "B" | "R" | "G"))
            .collect::<BTreeSet<_>>()
            .len() as i32;
    }
    let colors = decisions
        .get("manaPayment")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|payment| {
            payment["mana"]
                .as_array()
                .into_iter()
                .flatten()
                .chain(payment["manaPoolSymbols"].as_array().into_iter().flatten())
        })
        .filter_map(Value::as_str)
        .filter(|symbol| matches!(*symbol, "W" | "U" | "B" | "R" | "G"))
        .collect::<BTreeSet<_>>()
        .len();
    i32::try_from(colors).unwrap_or(5)
}

pub(in crate::engine) fn mana_symbol_spent_count(
    decisions: &BTreeMap<String, Value>,
    wanted: &str,
) -> usize {
    decisions
        .get("manaPayment")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|payment| {
            payment["mana"]
                .as_array()
                .into_iter()
                .flatten()
                .chain(payment["manaPoolSymbols"].as_array().into_iter().flatten())
        })
        .filter_map(Value::as_str)
        .filter(|symbol| symbol.eq_ignore_ascii_case(wanted))
        .count()
}

pub(in crate::engine) fn phyrexian_life_payment(
    mana: &[(String, bool)],
    requirement: &ManaRequirement,
    remaining_life: i32,
) -> Option<i32> {
    #[derive(Clone)]
    enum Obligation {
        Symbol(String),
        Hybrid(Vec<String>),
        Snow,
        Any,
        Phyrexian(String),
    }

    let mut obligations = Vec::new();
    for (symbol, required) in &requirement.colored {
        for _ in 0..(*required).max(0) {
            obligations.push(Obligation::Symbol(symbol.clone()));
        }
    }
    for _ in 0..requirement.snow.max(0) {
        obligations.push(Obligation::Snow);
    }
    obligations.extend(requirement.hybrid.iter().cloned().map(Obligation::Hybrid));
    for _ in 0..requirement.generic.max(0) {
        obligations.push(Obligation::Any);
    }
    for (symbol, required) in &requirement.phyrexian {
        for _ in 0..(*required).max(0) {
            obligations.push(Obligation::Phyrexian(symbol.clone()));
        }
    }

    fn search(
        obligations: &[Obligation],
        obligation_index: usize,
        mana: &[(String, bool)],
        used: &mut [bool],
        life_paid: i32,
        remaining_life: i32,
    ) -> Option<i32> {
        if life_paid > remaining_life {
            return None;
        }
        let Some(obligation) = obligations.get(obligation_index) else {
            return Some(life_paid);
        };
        let mut best = None;
        let mut examined = BTreeSet::new();
        for (index, (symbol, snow)) in mana.iter().enumerate() {
            if used[index] || !examined.insert((symbol.clone(), *snow)) {
                continue;
            }
            let matches = match obligation {
                Obligation::Symbol(required) => symbol == required,
                Obligation::Hybrid(options) => options.contains(symbol),
                Obligation::Snow => *snow,
                Obligation::Any => true,
                Obligation::Phyrexian(required) => symbol == required,
            };
            if !matches {
                continue;
            }
            used[index] = true;
            if let Some(payment) = search(
                obligations,
                obligation_index + 1,
                mana,
                used,
                life_paid,
                remaining_life,
            ) {
                best = Some(best.map_or(payment, |current: i32| current.min(payment)));
            }
            used[index] = false;
        }
        if matches!(obligation, Obligation::Phyrexian(_))
            && let Some(payment) = search(
                obligations,
                obligation_index + 1,
                mana,
                used,
                life_paid.saturating_add(2),
                remaining_life,
            )
        {
            best = Some(best.map_or(payment, |current| current.min(payment)));
        }
        best
    }

    search(
        &obligations,
        0,
        mana,
        &mut vec![false; mana.len()],
        0,
        remaining_life,
    )
}
