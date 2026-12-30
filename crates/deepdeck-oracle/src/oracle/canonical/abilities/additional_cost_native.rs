//! Lowers a spell's additional cost (`automata/additional_cost.rs`) onto the
//! casting declaration: the objects each action names are chosen while
//! casting (CR 601.2h, `chooseObjects`), each action is one primitive cost,
//! alternatives are one announced mode (CR 601.2b) whose branch costs are
//! conditional on it, and an optional cost is a `decline`/`pay` mode the
//! spell's effects may read (`additionalCostMode`).
use super::super::*;
use crate::oracle::syntax::AbilityInput;

/// The decision naming the announced alternative or the optional payment.
pub(in crate::oracle::canonical) const ADDITIONAL_COST_MODE: &str = "additionalCostMode";

pub(in crate::oracle::canonical) fn claims_additional_cost_frame(input: &AbilityInput<'_>) -> bool {
    additional_cost_frame_starts(input.tokens)
}

/// Distinct decision ids for the chosen objects of every action of the
/// frame: the first choice of a kind keeps the kind's plain id, later ones
/// are numbered. Blight keeps its numbered declaration id.
#[derive(Default)]
struct ChoiceIds {
    used: std::collections::BTreeMap<&'static str, usize>,
}

impl ChoiceIds {
    fn next(&mut self, base: &'static str) -> String {
        let used = self.used.entry(base).or_default();
        *used += 1;
        if *used == 1 {
            base.to_string()
        } else {
            format!("{base}{used}")
        }
    }

    fn numbered(&mut self, base: &'static str) -> String {
        let used = self.used.entry(base).or_default();
        *used += 1;
        format!("{base}{used}")
    }
}

/// The engine keys a multi-object choice as `id:index`.
fn chosen_ids(id: &str, count: i64) -> Vec<String> {
    (0..count)
        .map(|index| {
            if count == 1 {
                id.to_string()
            } else {
                format!("{id}:{index}")
            }
        })
        .collect()
}

fn chosen_object(id: &str) -> Value {
    json!({ "kind": "chosenObject", "id": id })
}

fn caster_permanents(object: &ObjectQueryNode) -> Value {
    json!({
        "kind": "permanents",
        "controller": controller(),
        "where": lower_permanent_object_predicate(&object.predicate),
    })
}

fn caster_cards(zone: Value, filter: &ObjectPredicate) -> Value {
    json!({
        "kind": "cards",
        "zone": zone,
        "where": lower_card_object_predicate(filter),
    })
}

fn exactly(count: i64) -> Value {
    json!({ "kind": "exactly", "value": integer(count) })
}

fn payment_zone(zone: PaymentOriginZone) -> Value {
    json!({
        "kind": match zone {
            PaymentOriginZone::Hand => "hand",
            PaymentOriginZone::Graveyard => "graveyard",
        },
        "player": controller(),
    })
}

/// The candidates of a variable chosen-objects cost and the number of them
/// that can pay it (the bound of an announced number, CR 118.3). A spell
/// cast from its caster's hand is not one of the cards in that hand that
/// pay its cost (CR 601.2a: it moved to the stack).
fn variable_candidates(candidates: &ChosenCostCandidates) -> (Value, Value) {
    match candidates {
        ChosenCostCandidates::Permanents(object) => (
            caster_permanents(object),
            json!({
                "kind": "countPermanents",
                "player": controller(),
                "where": lower_permanent_object_predicate(&object.predicate),
            }),
        ),
        ChosenCostCandidates::Cards { filter, zone } => {
            let mut cards = caster_cards(payment_zone(*zone), filter);
            if *zone == PaymentOriginZone::Hand {
                cards["excludeSource"] = json!(true);
            }
            (
                cards,
                json!({
                    "kind": "countCards",
                    "zone": payment_zone(*zone),
                    "where": lower_card_object_predicate(filter),
                }),
            )
        }
    }
}

/// The decision counting the objects of a variable chosen-objects cost: the
/// payer-chosen number a later `this way` count restates (CR 601.2b, 601.2h),
/// declared under the shared cost-chosen id.
const ADDITIONAL_COST_CHOSEN_AMOUNT: &str = COST_CHOSEN_AMOUNT;

/// The declarations and primitive costs of one action.
fn lower_action(
    action: &AdditionalCostActionNode,
    ids: &mut ChoiceIds,
    decisions: &mut Vec<Value>,
    costs: &mut Vec<Value>,
) {
    match action {
        AdditionalCostActionNode::PayMana(mana) => costs.push(lower_resource_mana_payment(mana)),
        AdditionalCostActionNode::PayLife(amount) => costs.push(json!({
            "kind": "payLife",
            "player": controller(),
            "amount": integer(*amount),
        })),
        // CR 601.2b, 107.3a: X is announced as the spell is cast, at most
        // the life the caster can pay (CR 119.4); the spell's other rules
        // read it as the face's explicit X.
        AdditionalCostActionNode::PayAnnouncedXLife => {
            decisions.push(json!({
                "id": "xValue",
                "kind": "chooseNumber",
                "minimum": integer(0),
                "maximum": {"kind": "lifeTotal", "player": controller()},
            }));
            costs.push(json!({
                "kind": "payLife",
                "player": controller(),
                // The cast's announced X, as the casting payment reads it.
                "amount": {"kind": "sourceCastXValue"},
            }));
        }
        AdditionalCostActionNode::Sacrifice { count, object } => {
            let id = ids.next("additionalCostPermanent");
            decisions.push(object_choice(
                &id,
                caster_permanents(object),
                exactly(*count),
            ));
            costs.extend(chosen_ids(&id, *count).into_iter().map(
                |id| json!({ "kind": "sacrificePermanent", "permanent": chosen_object(&id) }),
            ));
        }
        AdditionalCostActionNode::Discard { count, filter } => {
            let id = ids.next("additionalCostCard");
            decisions.push(object_choice(
                &id,
                caster_cards(hand(controller()), filter),
                exactly(*count),
            ));
            costs.extend(
                chosen_ids(&id, *count)
                    .into_iter()
                    .map(|id| json!({ "kind": "discardCard", "card": chosen_object(&id) })),
            );
        }
        AdditionalCostActionNode::ExileCards {
            count,
            filter,
            zone,
        } => {
            let id = ids.next("additionalCostExile");
            let zone = json!({
                "kind": match zone {
                    PaymentOriginZone::Hand => "hand",
                    PaymentOriginZone::Graveyard => "graveyard",
                },
                "player": controller(),
            });
            decisions.push(object_choice(
                &id,
                caster_cards(zone, filter),
                exactly(*count),
            ));
            costs.extend(
                chosen_ids(&id, *count)
                    .into_iter()
                    .map(|id| json!({ "kind": "exileObject", "object": chosen_object(&id) })),
            );
        }
        AdditionalCostActionNode::Tap { count, object } => {
            let id = ids.next("additionalCostTap");
            decisions.push(object_choice(
                &id,
                caster_permanents(object),
                exactly(*count),
            ));
            costs.extend(
                chosen_ids(&id, *count)
                    .into_iter()
                    .map(|id| json!({ "kind": "tap", "object": chosen_object(&id) })),
            );
        }
        AdditionalCostActionNode::ReturnToHand { count, object } => {
            let id = ids.next("additionalCostReturn");
            decisions.push(object_choice(
                &id,
                caster_permanents(object),
                exactly(*count),
            ));
            costs.extend(chosen_ids(&id, *count).into_iter().map(|id| {
                json!({ "kind": "returnPermanentToOwnersHand", "permanent": chosen_object(&id) })
            }));
        }
        AdditionalCostActionNode::Reveal { count, filter } => {
            let id = ids.next("additionalCostReveal");
            decisions.push(object_choice(
                &id,
                caster_cards(hand(controller()), filter),
                exactly(*count),
            ));
            costs.extend(
                chosen_ids(&id, *count)
                    .into_iter()
                    .map(|id| json!({ "kind": "revealCard", "card": chosen_object(&id) })),
            );
        }
        AdditionalCostActionNode::PutCounters {
            counter,
            count,
            object,
        } => {
            let id = ids.next("additionalCostCounterHolder");
            decisions.push(object_choice(&id, caster_permanents(object), exactly(1)));
            costs.push(json!({
                "kind": "putCounters",
                "permanent": chosen_object(&id),
                "controller": controller(),
                "counter": counter.as_str(),
                "count": integer(*count),
            }));
        }
        // Blight N (CR 701.65a): N -1/-1 counters on one creature the
        // caster controls, chosen while casting.
        AdditionalCostActionNode::Blight { amount } => {
            let id = ids.numbered("blightCost");
            decisions.push(target_decision(
                &id,
                json!({
                    "kind": "permanents",
                    "controller": controller(),
                    "where": card_type("Creature"),
                    "ignoreTargetingRestrictions": true,
                }),
                1,
                1,
            ));
            costs.push(json!({
                "kind": "putCounters",
                "permanent": chosen_target(&id),
                "controller": controller(),
                "counter": "-1/-1",
                "count": integer(*amount),
            }));
        }
        // Blight X (CR 701.65a, 107.3a): X is announced as the spell is
        // cast (before the creature is chosen, CR 601.2b-c); a later
        // `X can't be greater than ...` sentence bounds this declaration.
        AdditionalCostActionNode::BlightAnnouncedX => {
            decisions.push(x_value());
            let id = ids.numbered("blightCost");
            decisions.push(target_decision(
                &id,
                json!({
                    "kind": "permanents",
                    "controller": controller(),
                    "where": card_type("Creature"),
                    "ignoreTargetingRestrictions": true,
                }),
                1,
                1,
            ));
            costs.push(json!({
                "kind": "putCounters",
                "permanent": chosen_target(&id),
                "controller": controller(),
                "counter": "-1/-1",
                "count": { "kind": "decisionResult", "decisionId": "xValue" },
            }));
        }
        // Behold N QUALITY (CR 701.4a): the caster announces whether they
        // choose permanents they control or reveal cards from their hand,
        // then chooses N objects with the quality there. Choosing has no
        // further cost; revealing is the reveal cost of each chosen card.
        AdditionalCostActionNode::Behold { count, quality, .. } => {
            let source = ids.next("beholdSource");
            let permanents = ids.next("additionalCostBehold");
            let cards = ids.next("additionalCostBeholdCard");
            decisions.push(json!({
                "id": source,
                "kind": "chooseOption",
                "options": [BEHOLD_PERMANENT, BEHOLD_CARD],
            }));
            let mut choose_permanents = object_choice(
                &permanents,
                json!({
                    "kind": "permanents",
                    "controller": controller(),
                    "where": lower_permanent_object_predicate(quality),
                }),
                exactly(*count),
            );
            choose_permanents["condition"] = selection(&source, BEHOLD_PERMANENT);
            decisions.push(choose_permanents);
            // The spell being cast is not a card in its caster's hand.
            let mut hand_cards = caster_cards(hand(controller()), quality);
            hand_cards["excludeSource"] = json!(true);
            let mut choose_cards = object_choice(&cards, hand_cards, exactly(*count));
            choose_cards["condition"] = selection(&source, BEHOLD_CARD);
            decisions.push(choose_cards);
            costs.push(conditional_cost(
                selection(&source, BEHOLD_CARD),
                chosen_ids(&cards, *count)
                    .into_iter()
                    .map(|id| json!({ "kind": "revealCard", "card": chosen_object(&id) }))
                    .collect(),
            ));
        }
        // The frame admits waterbend only as the whole additional cost,
        // lowered as the spell's waterbend keyword cost before any action.
        AdditionalCostActionNode::Waterbend { .. } => costs.push(json!({
            "kind": "keywordActionCost",
            "action": "waterbend",
        })),
        // Admitted only as the whole cost, lowered as the spell's casting
        // instruction before any action.
        AdditionalCostActionNode::SacrificeHalfControlledLands => costs.push(json!({
            "kind": "sacrificeHalfControlledLands",
        })),
        // X objects (the announced X, CR 107.3a) or an announced number of
        // them (CR 601.2b): one choice of exactly that many objects, paid by
        // one cost over the whole choice (CR 601.2h).
        AdditionalCostActionNode::VariableObjects {
            action,
            count,
            candidates,
        } => {
            let (candidate_set, payable) = variable_candidates(candidates);
            let amount = match count {
                // CR 601.2b, 107.3a: X is announced as the spell is cast;
                // this cost's declaration announces it, bounded by the
                // objects that can pay it. The mana cost's {X}, if any,
                // reads the same announcement; the spell's other rules
                // read it as the face's explicit X.
                // The frame admits one variable payment, in a mandatory
                // cost without alternatives: X is announced once.
                VariableCostCount::AnnouncedX => {
                    decisions.push(json!({
                        "id": "xValue",
                        "kind": "chooseNumber",
                        "minimum": integer(0),
                        "maximum": payable,
                    }));
                    decision_result("xValue")
                }
                VariableCostCount::CasterChosen { minimum, maximum } => {
                    let amount_id = ids.next(ADDITIONAL_COST_CHOSEN_AMOUNT);
                    decisions.push(json!({
                        "id": amount_id,
                        "kind": "chooseNumber",
                        "minimum": integer(*minimum),
                        "maximum": maximum.map_or(payable, integer),
                    }));
                    decision_result(&amount_id)
                }
            };
            let id = ids.next("additionalCostChoiceX");
            decisions.push(object_choice(
                &id,
                candidate_set,
                json!({ "kind": "exactly", "value": amount }),
            ));
            let mut cost = json!({
                "kind": "chosenObjectsCost",
                "action": action.engine_action(),
                "choice": id,
            });
            if let ChosenCostCandidates::Cards { zone, .. } = candidates {
                cost["from"] = payment_zone(*zone);
            }
            costs.push(cost);
        }
        // CR 701.9b: the cards are selected at random while paying.
        AdditionalCostActionNode::DiscardAtRandom { count, filter } => costs.push(json!({
            "kind": "discardCards",
            "player": controller(),
            "count": integer(*count),
            "where": lower_card_object_predicate(filter),
            "selection": { "kind": "random" },
        })),
        // CR 601.2h: every payable object when the cost is paid, with no
        // declaration (`casting/costs.rs` evaluates, pays and records it).
        AdditionalCostActionNode::FixedSet { action, objects } => {
            let (zone, filter) = match objects {
                ChosenCostCandidates::Permanents(object) => (
                    "battlefield",
                    lower_permanent_object_predicate(&object.predicate),
                ),
                ChosenCostCandidates::Cards { filter, zone } => (
                    match zone {
                        PaymentOriginZone::Hand => "hand",
                        PaymentOriginZone::Graveyard => "graveyard",
                    },
                    lower_card_object_predicate(filter),
                ),
            };
            costs.push(json!({
                "kind": "fixedSetCost",
                "action": action.engine_action(),
                "zone": zone,
                "where": filter,
            }));
        }
    }
}

/// The options of a behold announcement (CR 701.4a).
const BEHOLD_PERMANENT: &str = "permanent";
const BEHOLD_CARD: &str = "card";

/// `As an additional cost to cast this spell, [you may] waterbend {N}.`
/// (CR 701.67a): the spell's waterbend keyword cost, optional when the
/// caster may decline it.
fn lone_waterbend_cost(frame: &AdditionalCostFrameNode) -> Option<Value> {
    let [branch] = frame.branches.as_slice() else {
        return None;
    };
    let [
        AdditionalCostActionNode::Waterbend {
            action: KeywordActionPaymentNode::Waterbend { mana, .. },
        },
    ] = branch.actions.as_slice()
    else {
        return None;
    };
    (!frame.repeatable).then(|| {
        json!({
            "kind": "keywordAbility",
            "source": self_ref(),
            "ability": {
                "kind": "waterbend",
                "cost": lower_resource_mana_payment(mana),
                "optional": frame.optional,
            },
        })
    })
}

/// The casting declarations and the one conditional cost of an optional
/// keyword cost written as ordinary additional-cost actions (`Buyback—
/// Discard two cards.`, CR 702.27a): each choice is declared only when the
/// keyword's mode (`condition`) is announced, like an optional frame.
pub(in crate::oracle::canonical) fn lower_conditional_additional_cost_actions(
    actions: &[AdditionalCostActionNode],
    condition: &Value,
) -> (Vec<Value>, Value) {
    let mut ids = ChoiceIds::default();
    let mut decisions = Vec::new();
    let mut costs = Vec::new();
    for action in actions {
        lower_action(action, &mut ids, &mut decisions, &mut costs);
    }
    for decision in &mut decisions {
        decision["condition"] = match decision.get("condition") {
            Some(own) => and(vec![condition.clone(), own.clone()]),
            None => condition.clone(),
        };
    }
    (decisions, conditional_cost(condition.clone(), costs))
}

fn conditional_cost(condition: Value, costs: Vec<Value>) -> Value {
    json!({
        "kind": "conditional",
        "condition": condition,
        "then": costs,
        "else": [],
    })
}

/// The mode name of each branch: its first action's kind, numbered when two
/// branches start with the same kind (`sacrifice a creature or sacrifice a
/// modified creature`).
fn branch_modes(frame: &AdditionalCostFrameNode) -> Vec<String> {
    let mut seen = std::collections::BTreeMap::<&'static str, usize>::new();
    frame
        .branches
        .iter()
        .map(|branch| {
            let base = branch
                .actions
                .first()
                .map_or("pay", AdditionalCostActionNode::mode_name);
            let used = seen.entry(base).or_default();
            *used += 1;
            if *used == 1 {
                base.to_string()
            } else {
                format!("{base}{used}")
            }
        })
        .collect()
}

pub(in crate::oracle::canonical) fn parse_additional_cost_frame(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("additional-cost", input.tokens);
    let frame = recognize_additional_cost_frame(&mut cursor)?;
    if let Some(rule) = lone_waterbend_cost(&frame) {
        return Ok(draft(
            rule,
            &[
                "Recognize the shared additional-cost header from one token stream",
                "Read waterbend with the catalog keyword-action payment reader",
                "Pay it as the spell's waterbend keyword cost (CR 701.67a)",
            ],
        ));
    }
    if matches!(
        frame.branches.as_slice(),
        [branch] if matches!(
            branch.actions.as_slice(),
            [AdditionalCostActionNode::SacrificeHalfControlledLands]
        )
    ) {
        return Ok(draft(
            json!({
                "kind": "spellAbility",
                "source": self_ref(),
                "castingInstruction": { "kind": "sacrificeHalfControlledLands" },
                "effects": [],
            }),
            &[
                "Recognize the shared additional-cost header from one token stream",
                "Read half the controlled lands and the rounding",
                "Choose and sacrifice that many lands as the spell is cast (CR 601.2h)",
            ],
        ));
    }
    let mut ids = ChoiceIds::default();
    let mut decisions = Vec::new();
    let mut costs = Vec::new();
    if frame.repeatable {
        return lower_repeatable_additional_cost(&cursor, &frame, &mut ids);
    }
    let optional = frame.optional;
    let (options, conditioned) = match (optional, frame.branches.as_slice()) {
        // A mandatory cost without alternatives: every action is paid.
        (false, [branch]) => {
            for action in &branch.actions {
                lower_action(action, &mut ids, &mut decisions, &mut costs);
            }
            (None, false)
        }
        _ => {
            let options = if optional {
                vec!["decline".to_string(), "pay".to_string()]
            } else {
                branch_modes(&frame)
            };
            let paying = if optional {
                vec!["pay".to_string()]
            } else {
                options.clone()
            };
            for (branch, mode) in frame.branches.iter().zip(&paying) {
                let condition = selection(ADDITIONAL_COST_MODE, mode);
                let mut branch_decisions = Vec::new();
                let mut branch_costs = Vec::new();
                for action in &branch.actions {
                    lower_action(action, &mut ids, &mut branch_decisions, &mut branch_costs);
                }
                // A choice belongs to the branch that pays with it: it is
                // declared only when that branch is announced (and when its
                // own announcement inside the branch selects it).
                for mut decision in branch_decisions {
                    decision["condition"] = match decision.get("condition") {
                        Some(own) => and(vec![condition.clone(), own.clone()]),
                        None => condition.clone(),
                    };
                    decisions.push(decision);
                }
                costs.push(conditional_cost(condition, branch_costs));
            }
            (Some(options), true)
        }
    };
    if let Some(options) = options {
        decisions.insert(
            0,
            json!({
                "id": ADDITIONAL_COST_MODE,
                "kind": "chooseModes",
                "minimum": 1,
                "maximum": 1,
                "options": options,
            }),
        );
    }
    let trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");
    // The spell's own reduction (CR 601.2f), lowered by the shared own
    // casting-reduction lowering. A count restating the variable payment
    // reads its declared `costChosenAmount`.
    let reduction = frame
        .reduction
        .as_ref()
        .map(|node| lower_own_casting_reduction_modifier(&mut cursor, node))
        .transpose()?;
    let mut declaration = json!({
        "kind": "castingDeclaration",
        "decisions": decisions,
        "additionalCosts": costs,
    });
    if let Some(reduction) = reduction {
        declaration["costReductions"] = json!([reduction]);
    }
    Ok(draft(
        json!({
            "kind": "spellAbility",
            "source": self_ref(),
            "declaration": declaration,
            "effects": [],
        }),
        &[
            "Recognize the shared additional-cost header from one token stream",
            "Read every action with the shared payment-action reader",
            if conditioned {
                "Announce one alternative or the optional payment as a casting mode (CR 601.2b)"
            } else {
                "Pay every action of the one mandatory cost (CR 601.2h)"
            },
            "Choose each cost object while casting and pay one primitive cost per object",
            &trace,
        ],
    ))
}

/// The decision counting the payments of a repeatable additional cost
/// (the runtime's `casting_cost::ADDITIONAL_COST_REPETITIONS_DECISION`).
const ADDITIONAL_COST_REPETITIONS: &str = "additionalCostRepetitions";

/// `you may pay COST any number of times` (squad, CR 702.157a): the caster
/// announces a number of payments (CR 601.2b, zero declines) and the cost's
/// mana payments are repeated that many times (`repeat`). The spell and the
/// permanent it becomes keep the count (`additionalCostPaymentCount`).
fn lower_repeatable_additional_cost(
    cursor: &OracleTokenCursor<'_>,
    frame: &AdditionalCostFrameNode,
    ids: &mut ChoiceIds,
) -> MachineResult<CanonicalRuleDraft> {
    let mut decisions = Vec::new();
    let mut repeated = Vec::new();
    for action in frame.branches.iter().flat_map(|branch| &branch.actions) {
        lower_action(action, ids, &mut decisions, &mut repeated);
    }
    let trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");
    decisions.insert(
        0,
        json!({
            "id": ADDITIONAL_COST_REPETITIONS,
            "kind": "chooseNumber",
            "minimum": 0,
        }),
    );
    Ok(draft(
        json!({
            "kind": "spellAbility",
            "source": self_ref(),
            "declaration": {
                "kind": "castingDeclaration",
                "decisions": decisions,
                "additionalCosts": [{
                    "kind": "repeat",
                    "times": decision_result(ADDITIONAL_COST_REPETITIONS),
                    "costs": repeated,
                }],
            },
            "effects": [],
        }),
        &[
            "Recognize the shared additional-cost header from one token stream",
            "Read the optional mana payment with the shared payment-action reader",
            "Announce the number of payments of the repeatable cost (CR 601.2b, 702.157a)",
            &trace,
        ],
    ))
}

#[cfg(test)]
#[path = "additional_cost_native_tests.rs"]
mod tests;
