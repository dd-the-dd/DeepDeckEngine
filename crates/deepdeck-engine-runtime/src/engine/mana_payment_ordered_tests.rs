use super::*;

#[test]
fn projection_budget_counts_all_branches_and_accepts_its_last_payable_state() {
    for payable_projection in [4096, 4097] {
        let mut calls = 0;
        let mut project = |prefix: &[ManaActivation]| {
            calls += 1;
            if prefix.is_empty() {
                return Ok(world(
                    &[],
                    (0..4096)
                        .map(|i| option(&format!("branch-{i}"), &[]))
                        .collect(),
                ));
            }
            if calls == payable_projection {
                Ok(world(&[(0, "G", false)], vec![]))
            } else {
                Ok(world(&[], vec![]))
            }
        };
        let result =
            GameEngine::try_plan_ordered_mana_requirement(&requirement("{G}"), &mut project);
        assert_eq!(calls, 4096);
        if payable_projection == 4096 {
            assert!(result.unwrap().is_some());
        } else {
            assert!(result.is_err());
        }
    }
}

#[test]
fn duplicate_physical_pool_indices_are_not_double_counted() {
    let mut project = |_: &[ManaActivation]| Ok(world(&[(3, "G", false), (3, "G", false)], vec![]));
    assert!(
        GameEngine::try_plan_ordered_mana_requirement(&requirement("{G}{G}"), &mut project,)
            .is_err()
    );
}

fn requirement(text: &str) -> ManaRequirement {
    parse_mana_requirement(text).expect("test mana requirement")
}

fn option(source: &str, declared_output: &[&str]) -> OrderedManaChoice {
    OrderedManaChoice {
        source_id: source.into(),
        choice: ManaChoice {
            intrinsic_symbols: None,
            origin: Some(ManaProgramOrigin::Native { rule_index: 0 }),
            symbols: declared_output.iter().map(|s| (*s).into()).collect(),
            triggered: Vec::new(),
            snow: false,
            life_cost: 0,
            spend_restriction: None,
            activation_requirement: ManaRequirement::default(),
            sacrifices_source: false,
        },
        declaration: serde_json::from_value(json!({
            "id": source, "kind": "activateAbility", "playerId": "player-0",
            "label": source, "cardInstanceId": source,
        }))
        .expect("declared test activation"),
        commuting_rank: None,
        spendable_symbols: declared_output.len(),
        cost_tier: 0,
        symmetry: None,
    }
}

fn world(pool: &[(usize, &str, bool)], choices: Vec<OrderedManaChoice>) -> OrderedManaState {
    OrderedManaState {
        available_mana: pool.iter().map(|(i, s, n)| (*i, (*s).into(), *n)).collect(),
        available_mana_cant_be_countered_indices: Vec::new(),
        available_mana_spent_keywords: BTreeMap::new(),
        available_life: 20,
        choices,
        pool_key: String::new(),
        deferred_branch_error: None,
        closed_production: false,
        dormant_outputs: Vec::new(),
        every_unit_spendable: true,
        order_free: false,
    }
}

#[test]
fn empty_requirement_does_not_project_or_inspect_sources() {
    let mut project = |_: &[ManaActivation]| -> Result<OrderedManaState, EngineError> {
        panic!("zero payment must not inspect unsupported producers");
    };
    let payment =
        GameEngine::try_plan_ordered_mana_requirement(&ManaRequirement::default(), &mut project)
            .unwrap()
            .unwrap();
    assert!(payment.activations.is_empty());
    assert!(payment.pool_indices.is_empty());
}

#[test]
fn gross_preview_mana_is_not_spendable_after_a_sacrifice() {
    let mut project = |prefix: &[ManaActivation]| {
        Ok(world(
            &[],
            if prefix.is_empty() {
                vec![option("sacrifice", &["G"])]
            } else {
                vec![]
            },
        ))
    };
    assert!(
        GameEngine::try_plan_ordered_mana_requirement(&requirement("{G}"), &mut project,)
            .unwrap()
            .is_none()
    );
}

#[test]
fn same_source_can_activate_twice_when_projected_world_allows_it() {
    let mut project = |prefix: &[ManaActivation]| {
        let pool = (0..prefix.len())
            .map(|i| (i, "G", false))
            .collect::<Vec<_>>();
        let mut state = world(
            &pool,
            if prefix.len() < 2 {
                vec![option("reusable", &["G"])]
            } else {
                vec![]
            },
        );
        state.available_life = 20 - prefix.len() as i32;
        Ok(state)
    };
    let payment =
        GameEngine::try_plan_ordered_mana_requirement(&requirement("{G}{G}"), &mut project)
            .unwrap()
            .unwrap();
    assert_eq!(
        payment
            .activations
            .iter()
            .map(|a| a.source_id.as_str())
            .collect::<Vec<_>>(),
        ["reusable", "reusable"]
    );
    assert_eq!(payment.pool_indices, [0, 1]);
    assert!(payment.ordered);
}

#[test]
fn zero_output_cost_can_unlock_a_new_source_in_the_next_world() {
    let mut project = |prefix: &[ManaActivation]| {
        Ok(match prefix.len() {
            0 => world(&[], vec![option("unlock", &[])]),
            1 => world(&[], vec![option("new-source", &["G"])]),
            _ => world(&[(9, "G", false)], vec![]),
        })
    };
    let payment = GameEngine::try_plan_ordered_mana_requirement(&requirement("{G}"), &mut project)
        .unwrap()
        .unwrap();
    assert_eq!(
        payment
            .activations
            .iter()
            .map(|a| a.source_id.as_str())
            .collect::<Vec<_>>(),
        ["unlock", "new-source"]
    );
    assert_eq!(payment.pool_indices, [9]);
}

#[test]
fn actual_order_is_preserved_and_a_failed_order_does_not_hide_a_good_one() {
    let mut project = |prefix: &[ManaActivation]| {
        Ok(match prefix.len() {
            0 => world(
                &[],
                vec![
                    option("sacrifice-red", &["R"]),
                    option("query-colors", &["G", "R"]),
                ],
            ),
            1 if prefix[0].source_id == "sacrifice-red" => {
                world(&[(0, "R", false)], vec![option("query-colors", &["G"])])
            }
            1 => world(
                &[(0, "G", false), (1, "R", false)],
                vec![option("sacrifice-red", &["R"])],
            ),
            _ if prefix[0].source_id == "sacrifice-red" => {
                world(&[(0, "R", false), (1, "G", false)], vec![])
            }
            _ => world(&[(0, "G", false), (1, "R", false), (2, "R", false)], vec![]),
        })
    };
    let payment =
        GameEngine::try_plan_ordered_mana_requirement(&requirement("{R}{R}{G}"), &mut project)
            .unwrap()
            .unwrap();
    assert_eq!(
        payment
            .activations
            .iter()
            .map(|a| a.source_id.as_str())
            .collect::<Vec<_>>(),
        ["query-colors", "sacrifice-red"]
    );
}

#[test]
fn final_pool_indices_and_only_spent_counter_protection_are_preserved() {
    for protected in [5, 7] {
        let mut project = |_: &[ManaActivation]| {
            let mut state = world(&[(5, "G", false), (7, "R", false)], vec![]);
            state.available_mana_cant_be_countered_indices = vec![protected];
            Ok(state)
        };
        let payment =
            GameEngine::try_plan_ordered_mana_requirement(&requirement("{G}"), &mut project)
                .unwrap()
                .unwrap();
        assert_eq!(payment.pool_indices, [5]);
        assert_eq!(payment.pool_symbols, ["G"]);
        assert_eq!(payment.cant_be_countered, protected == 5);
    }
}

#[test]
fn final_pool_reuses_snow_hybrid_and_phyrexian_allocation() {
    let mut project = |_: &[ManaActivation]| {
        let mut state = world(&[(4, "G", true), (8, "U", false)], vec![]);
        state.available_life = 2;
        Ok(state)
    };
    let payment =
        GameEngine::try_plan_ordered_mana_requirement(&requirement("{S}{G/U}{W/P}"), &mut project)
            .unwrap()
            .unwrap();
    assert_eq!(
        payment
            .pool_indices
            .iter()
            .copied()
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([4, 8])
    );
    assert_eq!(payment.phyrexian_life_paid, 2);
}

#[test]
fn incomplete_branch_is_error_unless_a_complete_sibling_proves_payment() {
    for has_success in [false, true] {
        let mut project = |prefix: &[ManaActivation]| {
            if let Some(first) = prefix.first() {
                if first.source_id == "unsupported" {
                    return Err(EngineError::new("unsupported branch"));
                }
                return Ok(world(&[(0, "G", false)], vec![]));
            }
            let mut choices = vec![option("unsupported", &[])];
            if has_success {
                choices.push(option("supported", &["G"]));
            }
            Ok(world(&[], choices))
        };
        let result =
            GameEngine::try_plan_ordered_mana_requirement(&requirement("{G}"), &mut project);
        if has_success {
            assert!(result.unwrap().is_some());
        } else {
            assert!(result.is_err());
        }
    }
}

#[test]
fn depth_exhaustion_is_explicit_but_a_payable_boundary_is_accepted() {
    for payable_at_boundary in [false, true] {
        let mut project = |prefix: &[ManaActivation]| {
            if payable_at_boundary && prefix.len() == 128 {
                return Ok(world(&[(0, "G", false)], vec![]));
            }
            Ok(world(&[], vec![option("unbounded", &[])]))
        };
        let result =
            GameEngine::try_plan_ordered_mana_requirement(&requirement("{G}"), &mut project);
        if payable_at_boundary {
            assert!(result.unwrap().is_some());
        } else {
            assert!(result.is_err());
        }
    }
}

#[test]
fn deferred_branch_does_not_hide_available_pool_or_a_complete_sibling() {
    for scenario in 0..3 {
        let mut project = |prefix: &[ManaActivation]| {
            if !prefix.is_empty() {
                return Ok(world(&[(0, "G", false)], vec![]));
            }
            let pool = if scenario == 0 {
                vec![(0, "G", false)]
            } else {
                vec![]
            };
            let choices = if scenario == 1 {
                vec![option("complete", &["G"])]
            } else {
                vec![]
            };
            let mut state = world(&pool, choices);
            state.deferred_branch_error = Some(EngineError::new("unresolved cost choice"));
            Ok(state)
        };
        let result =
            GameEngine::try_plan_ordered_mana_requirement(&requirement("{G}"), &mut project);
        if scenario == 2 {
            assert!(result.is_err());
        } else {
            assert!(result.unwrap().is_some());
        }
    }
}

/// Fixed tap producers in battlefield order: each activated source adds its
/// output to the pool (in activation order) and leaves the choices.
fn fixed_producer_world(
    prefix: &[ManaActivation],
    sources: &[(&str, &[&str])],
    commuting: bool,
    closed_production: bool,
) -> OrderedManaState {
    let pool = prefix
        .iter()
        .flat_map(|activation| activation.symbols.iter())
        .enumerate()
        .map(|(index, symbol)| (index, symbol.as_str(), false))
        .collect::<Vec<_>>();
    let choices = sources
        .iter()
        .enumerate()
        .filter(|(_, (id, _))| !prefix.iter().any(|activation| activation.source_id == *id))
        .map(|(rank, (id, output))| {
            let mut choice = option(id, output);
            choice.commuting_rank = commuting.then_some(rank);
            choice
        })
        .collect();
    let mut state = world(&pool, choices);
    state.closed_production = closed_production;
    state
}

fn activation_order(payment: &ManaPayment) -> Vec<&str> {
    payment
        .activations
        .iter()
        .map(|activation| activation.source_id.as_str())
        .collect()
}

#[test]
fn commuting_producers_are_explored_in_battlefield_order_only() {
    let sources: [(&str, &[&str]); 4] =
        [("a", &["C"]), ("b", &["C"]), ("c", &["C"]), ("d", &["C"])];
    // 1 + 4 + 12 + 24 + 24 orderings versus the 16 subsets of four sources.
    for (commuting, expected_projections) in [(false, 65), (true, 16)] {
        let mut projections = 0;
        let mut project = |prefix: &[ManaActivation]| {
            projections += 1;
            Ok(fixed_producer_world(prefix, &sources, commuting, false))
        };
        let result =
            GameEngine::try_plan_ordered_mana_requirement(&requirement("{5}"), &mut project);
        assert!(result.unwrap().is_none());
        assert_eq!(projections, expected_projections);
    }
}

#[test]
fn commuting_order_finds_the_same_first_payment() {
    let sources: [(&str, &[&str]); 4] = [
        ("red", &["R"]),
        ("green", &["G"]),
        ("colorless", &["C", "C"]),
        ("other-green", &["G"]),
    ];
    for cost in ["{G}{G}", "{R}{G}{1}", "{3}", "{G}{G}{R}{2}"] {
        let payments = [false, true].map(|commuting| {
            let mut project = |prefix: &[ManaActivation]| {
                Ok(fixed_producer_world(prefix, &sources, commuting, false))
            };
            GameEngine::try_plan_ordered_mana_requirement(&requirement(cost), &mut project)
                .unwrap()
                .unwrap()
        });
        let [unordered, ordered] = &payments;
        assert_eq!(
            activation_order(unordered),
            activation_order(ordered),
            "{cost}"
        );
        assert_eq!(unordered.pool_indices, ordered.pool_indices, "{cost}");
    }
}

#[test]
fn closed_production_stops_when_every_continuation_lacks_mana() {
    let sources: [(&str, &[&str]); 3] = [("a", &["C", "C"]), ("b", &["C"]), ("c", &["R"])];
    for (cost, payable) in [("{5}", false), ("{4}", true)] {
        let mut projections = 0;
        let mut project = |prefix: &[ManaActivation]| {
            projections += 1;
            Ok(fixed_producer_world(prefix, &sources, true, true))
        };
        let result =
            GameEngine::try_plan_ordered_mana_requirement(&requirement(cost), &mut project)
                .unwrap();
        assert_eq!(result.is_some(), payable, "{cost}");
        if !payable {
            assert_eq!(projections, 1, "{cost}");
        }
    }
    // A choice whose mana the payment cannot spend adds nothing to the bound.
    let mut projections = 0;
    let mut project = |prefix: &[ManaActivation]| {
        projections += 1;
        let mut state = fixed_producer_world(prefix, &sources, true, true);
        for choice in &mut state.choices {
            if choice.source_id == "a" {
                choice.spendable_symbols = 0;
            }
        }
        Ok(state)
    };
    assert!(
        GameEngine::try_plan_ordered_mana_requirement(&requirement("{3}"), &mut project)
            .unwrap()
            .is_none()
    );
    assert_eq!(projections, 1);
}

#[test]
fn closed_production_bound_counts_each_color_once_per_source() {
    let symbols = |symbols: &[&str]| symbols.iter().map(ToString::to_string).collect::<Vec<_>>();
    // Each dual source offers {G} or {R}, never both.
    let green = symbols(&["G"]);
    let red = symbols(&["R"]);
    let outputs = [("x", &green), ("x", &red), ("y", &green), ("y", &red)];
    let cannot_pay = |cost: &str, pool: &[&str]| {
        closed_production_cannot_pay(
            &requirement(cost),
            pool.iter().copied(),
            outputs
                .iter()
                .map(|(source, output)| (*source, output.as_slice(), 0)),
        )
    };
    assert!(!cannot_pay("{G}{G}", &[]));
    assert!(!cannot_pay("{R}{G}", &[]));
    assert!(cannot_pay("{G}{G}{1}", &[]));
    assert!(!cannot_pay("{G}{G}{1}", &["C"]));
    // Enough units, but neither a source nor the pool holds blue.
    assert!(cannot_pay("{U}", &["C", "C"]));
    assert!(!cannot_pay("{U}", &["U"]));
    // Phyrexian symbols can be paid with life (CR 107.4f).
    assert!(!cannot_pay("{G/P}{G/P}{G/P}", &[]));
}

#[test]
fn closed_production_bound_counts_a_filter_net_of_the_mana_it_spends() {
    let symbols = |symbols: &[&str]| symbols.iter().map(ToString::to_string).collect::<Vec<_>>();
    let colorless = symbols(&["C"]);
    let blue = symbols(&["U"]);
    let green = symbols(&["G"]);
    // Two `{T}: Add {C}` lands and a `{1}, {T}: Add {U} or {G}` filter.
    let outputs = [
        ("land-a", &colorless, 0),
        ("land-b", &colorless, 0),
        ("filter", &blue, 1),
        ("filter", &green, 1),
    ];
    let cannot_pay = |cost: &str| {
        closed_production_cannot_pay(
            &requirement(cost),
            std::iter::empty(),
            outputs
                .iter()
                .map(|(source, output, spent)| (*source, output.as_slice(), *spent)),
        )
    };
    // The filter adds no unit: two mana at most.
    assert!(!cannot_pay("{1}{U}"));
    assert!(!cannot_pay("{C}{C}"));
    assert!(cannot_pay("{3}"));
    assert!(cannot_pay("{4}"));
    // It may still turn one unit blue, never two.
    assert!(cannot_pay("{U}{U}"));

    // A land with both outputs makes the color or the extra unit, not both.
    let outputs = [
        ("land", &colorless, 0),
        ("both", &colorless, 0),
        ("both", &green, 1),
    ];
    let cannot_pay = |cost: &str| {
        closed_production_cannot_pay(
            &requirement(cost),
            std::iter::once("C"),
            outputs
                .iter()
                .map(|(source, output, spent)| (*source, output.as_slice(), *spent)),
        )
    };
    assert!(!cannot_pay("{3}"));
    assert!(!cannot_pay("{1}{G}"));
    assert!(cannot_pay("{2}{G}"));
}

/// One source of a small model world: it makes one of its outputs, once,
/// after spending that many units of the pool, first units first.
type ModelSource = Vec<(usize, Vec<String>)>;

/// The world of `model_payment` after the activations of `prefix`.
fn model_world(
    sources: &[ModelSource],
    prefix: &[ManaActivation],
    closed: bool,
) -> OrderedManaState {
    let tier = |spent: usize| if spent > 0 { 2 } else { 0 };
    let mut pool = Vec::<String>::new();
    for activation in prefix {
        pool.drain(..mana_units_spent(&activation.activation_requirement));
        pool.extend(activation.symbols.iter().cloned());
    }
    let unused = sources
        .iter()
        .enumerate()
        .map(|(index, outputs)| (format!("source-{index}"), outputs))
        .filter(|(id, _)| prefix.iter().all(|done| done.source_id != *id))
        .collect::<Vec<_>>();
    let mut choices = Vec::new();
    let mut dormant_outputs = Vec::new();
    for (id, outputs) in unused {
        for (spent, symbols) in outputs {
            let texts = symbols.iter().map(String::as_str).collect::<Vec<_>>();
            let mut choice = option(&id, &texts);
            choice.choice.activation_requirement = requirement(&"{1}".repeat(*spent));
            choice.cost_tier = tier(*spent);
            if *spent > 0 {
                dormant_outputs.push(super::mana_postcost_ordered::DormantOutput {
                    source_id: id.clone(),
                    symbols: symbols.clone(),
                    spent: *spent,
                    cost_tier: tier(*spent),
                    choice: choice.choice.clone(),
                });
            }
            if *spent <= pool.len() {
                choices.push(choice);
            }
        }
    }
    let units = pool
        .iter()
        .enumerate()
        .map(|(index, symbol)| (index, symbol.as_str(), false))
        .collect::<Vec<_>>();
    let mut state = world(&units, choices);
    state.pool_key = pool.join(",");
    state.closed_production = closed;
    state.dormant_outputs = dormant_outputs;
    state
}

/// The payment the search finds in the model, and how many worlds it read.
/// Out of closed production it reads every world: no bound applies.
fn model_payment(
    sources: &[ModelSource],
    cost: &str,
    closed: bool,
) -> (
    Result<Option<Vec<(String, Vec<String>)>>, EngineError>,
    usize,
) {
    let mut worlds = 0;
    let mut project = |prefix: &[ManaActivation]| {
        worlds += 1;
        Ok(model_world(sources, prefix, closed))
    };
    let payment = GameEngine::try_plan_ordered_mana_requirement(&requirement(cost), &mut project);
    let activations = payment.map(|payment| {
        payment.map(|payment| {
            payment
                .activations
                .into_iter()
                .map(|activation| (activation.source_id, activation.symbols))
                .collect()
        })
    });
    (activations, worlds)
}

fn outputs(outputs: &[(usize, &str)]) -> ModelSource {
    outputs
        .iter()
        .map(|(spent, symbols)| (*spent, symbols.chars().map(String::from).collect()))
        .collect()
}

/// Force of Negation from two Planar Nexuses and three Eldrazi Scions: each
/// Nexus must turn a Scion's mana blue. The search read 64 worlds, most of
/// them after a Nexus had made a color the cost has no use for.
#[test]
fn an_activation_after_which_nothing_pays_is_not_projected() {
    let nexus = outputs(&[(0, "C"), (1, "W"), (1, "U"), (1, "B"), (1, "R"), (1, "G")]);
    let scion = outputs(&[(0, "C")]);
    let sources = [nexus.clone(), nexus, scion.clone(), scion.clone(), scion];
    let (payment, worlds) = model_payment(&sources, "{1}{U}{U}", true);
    let (every, every_world) = model_payment(&sources, "{1}{U}{U}", false);
    assert_eq!(payment, every);
    assert_eq!(payment.unwrap().unwrap().len(), 5);
    assert!(worlds * 4 < every_world, "{worlds} worlds of {every_world}");
}

/// Whatever the sources and the cost, leaving out the hopeless activations
/// changes neither whether the cost is payable nor the payment found.
#[test]
fn hopeless_activations_never_hide_or_change_a_payment() {
    let kinds = [
        outputs(&[(0, "C")]),
        outputs(&[(0, "CC")]),
        outputs(&[(0, "U")]),
        outputs(&[(0, "U"), (0, "G")]),
        outputs(&[(0, "C"), (1, "U"), (1, "G")]),
        outputs(&[(1, "U"), (1, "R")]),
        outputs(&[(1, "UG")]),
        outputs(&[(2, "UUG")]),
    ];
    let costs = [
        "{U}",
        "{1}{U}",
        "{U}{U}",
        "{1}{U}{G}",
        "{3}",
        "{2}{U}",
        "{R}{U}",
    ];
    let mut random = 20_261_228_u64;
    let mut next = |bound: usize| {
        random = random
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        usize::try_from(random >> 33).unwrap() % bound
    };
    let (mut paid, mut unpaid, mut read, mut would_read) = (0, 0, 0, 0);
    for _ in 0..600 {
        let sources = (0..=next(4))
            .map(|_| kinds[next(kinds.len())].clone())
            .collect::<Vec<_>>();
        let cost = costs[next(costs.len())];
        let (every, every_world) = model_payment(&sources, cost, false);
        // Beyond its budget the unbounded search answers nothing.
        let Ok(every) = every else { continue };
        let (bounded, worlds) = model_payment(&sources, cost, true);
        assert_eq!(bounded.unwrap(), every, "{cost} from {sources:?}");
        if every.is_some() {
            paid += 1
        } else {
            unpaid += 1
        }
        read += worlds;
        would_read += every_world;
    }
    assert!(paid > 50 && unpaid > 50, "{paid} paid, {unpaid} not");
    assert!(read * 2 < would_read, "{read} worlds of {would_read}");
}

/// Reads the cost in the root world, then plays what is read: whether it is
/// payable, `None` when undecided, and the worlds looked at.
fn read_model(sources: &[ModelSource], cost: &str, closed: bool) -> (Option<bool>, usize) {
    use super::mana_payment_flow::{ReadPayment, read_payment};
    let requirement = requirement(cost);
    match read_payment(&requirement, &model_world(sources, &[], closed)) {
        ReadPayment::Unpayable => (Some(false), 1),
        ReadPayment::Undecided => (None, 1),
        ReadPayment::Payable(plan) => {
            let mut worlds = 1;
            let played = GameEngine::played_payment(&requirement, plan, &|_| None, &mut |prefix| {
                worlds += 1;
                Ok(model_world(sources, prefix, closed))
            });
            assert!(played.is_some(), "{cost} from {sources:?}: the plan pays");
            (Some(true), worlds)
        }
    }
}

/// Reading the needs of a cost answers as trying every order does.
#[test]
fn reading_the_needs_agrees_with_every_order() {
    let kinds = [
        outputs(&[(0, "C")]),
        outputs(&[(0, "CC")]),
        outputs(&[(0, "U")]),
        outputs(&[(0, "U"), (0, "G")]),
        outputs(&[(0, "C"), (1, "U"), (1, "G")]),
        outputs(&[(1, "U"), (1, "R")]),
        outputs(&[(1, "UG")]),
        outputs(&[(2, "UUG")]),
    ];
    let costs = [
        "{U}",
        "{1}{U}",
        "{U}{U}",
        "{1}{U}{G}",
        "{3}",
        "{R}{U}",
        "{G/U}{U}",
        "{G/U}{G/U}{U}",
        "{1}{R/G}",
        "{2}{W/R}",
    ];
    let mut random = 20_261_230_u64;
    let mut next = |bound: usize| {
        random = random
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        usize::try_from(random >> 33).unwrap() % bound
    };
    let (mut paid, mut unpaid) = (0, 0);
    for _ in 0..600 {
        let sources = (0..=next(4))
            .map(|_| kinds[next(kinds.len())].clone())
            .collect::<Vec<_>>();
        let cost = costs[next(costs.len())];
        let Ok(every) = model_payment(&sources, cost, false).0 else {
            continue;
        };
        let (read, _) = read_model(&sources, cost, true);
        assert_eq!(read, Some(every.is_some()), "{cost} from {sources:?}");
        if every.is_some() {
            paid += 1;
        } else {
            unpaid += 1;
        }
    }
    assert!(paid > 50 && unpaid > 50, "{paid} paid, {unpaid} not");
}

/// Twelve sources of any color: the search gives up after thousands of
/// worlds, where reading the needs takes one, and one per activation played.
#[test]
fn many_sources_of_any_color_are_read_at_once() {
    let any = outputs(&[(0, "W"), (0, "U"), (0, "B"), (0, "R"), (0, "G")]);
    let sources = vec![any; 12];
    let payable = "{2}{W}{W}{U}{U}{B}{B}{R}{R}{G}{G}";
    let (searched, worlds) = model_payment(&sources, payable, false);
    assert!(searched.is_err());
    assert!(worlds >= 4096, "{worlds} worlds");
    let (read, worlds) = read_model(&sources, payable, false);
    assert_eq!(read, Some(true));
    assert!(worlds <= 14, "{worlds} worlds");
    let unpayable = "{3}{W}{W}{U}{U}{B}{B}{R}{R}{G}{G}";
    assert_eq!(read_model(&sources, unpayable, true), (Some(false), 1));
    // An output that can still grow: nothing is proved.
    assert_eq!(read_model(&sources, unpayable, false), (None, 1));
}
