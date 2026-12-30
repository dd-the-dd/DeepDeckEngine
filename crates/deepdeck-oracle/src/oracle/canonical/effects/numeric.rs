use super::super::*;

pub(in crate::oracle::canonical) fn numeric_atom_uses_x(atom: &NumericAtom) -> bool {
    atom == &NumericAtom::VariableX
}

pub(in crate::oracle::canonical) fn lower_numeric_atom(atom: NumericAtom) -> Value {
    match atom {
        NumericAtom::Integer(value) => integer(value),
        NumericAtom::VariableX => decision_result("xValue"),
    }
}

/// Target declarations historically encode literal bounds as scalar JSON,
/// while `X` remains a casting decision result. Keep that stable shape while
/// allowing the recognizer to retain one typed bound representation.
pub(in crate::oracle::canonical) fn lower_target_cardinality_bound(atom: NumericAtom) -> Value {
    match atom {
        NumericAtom::Integer(value) => json!(value),
        NumericAtom::VariableX => decision_result("xValue"),
    }
}

/// Stack value bound when the producing cost is paid (`bindPowerAs` /
/// `bindToughnessAs` on that cost). Card composition installs the binding
/// on the same-face cost that produces it (`cost_paid_object.rs`).
pub(in crate::oracle::canonical) fn sacrificed_cost_object_binding(
    property: CostPaidObjectProperty,
) -> &'static str {
    property.binding()
}

/// Compiler-assigned identifier of the objects action `effect_index` of a
/// program affected. The program lowering installs it as that action's `bind`.
/// The pending reference to an earlier action's quantity, rewritten into a
/// `boundValue` by the program lowering that owns the producing action.
pub(in crate::oracle::canonical) const ACTION_RESULT_QUANTITY: &str = "pendingActionResultQuantity";

pub(in crate::oracle::canonical) fn action_result_binding(effect_index: usize) -> String {
    format!("actionResult:{effect_index}")
}

/// The pending count of the objects the action before a condition affected
/// (`a land card was milled this way`), rewritten by
/// `bind_action_result_objects` where the program lowers that condition.
pub(in crate::oracle::canonical) const ACTION_RESULT_OBJECTS: &str = "pendingActionResultObjects";

/// The pending count of a restated `OBJECTS VERBed this way`. A restated
/// noun is re-read on the bound objects only when the verb's action keeps
/// card characteristics; otherwise only the generic noun is accepted.
pub(in crate::oracle::canonical) fn lower_action_result_objects(
    reference: &ActionResultReferenceNode,
) -> Result<Value, &'static str> {
    // `another NOUN` (CR 109.1): the count of the same restated objects
    // without the ability's source, which only an identity count states.
    if reference.exclude_source {
        let mut with_source = reference.clone();
        with_source.exclude_source = false;
        let mut pending = lower_action_result_objects(&with_source)?;
        if pending["kind"] != ACTION_RESULT_OBJECTS || pending.get(LAST_KNOWN_FIELD).is_some() {
            return Err("another restated object counted by its identity");
        }
        pending[EXCLUDE_SOURCE_FIELD] = json!(true);
        return Ok(pending);
    }
    // An origin, a past controller or a death are slots of the producer's
    // record (`action_result_lowering.rs`). A performer alone filters
    // nothing: the noun is read as without it, and the slot is proved
    // against the producer's performer where the program binds it.
    let mut unperformed = reference.clone();
    let performer = unperformed.adjuncts.performer.take();
    if !unperformed.adjuncts.is_empty() || reference.verb == ActionResultVerb::Died {
        return lower_restated_result_objects(reference);
    }
    if let Some(performer) = performer {
        let mut pending = lower_action_result_objects(&unperformed)?;
        pending["performer"] = match performer {
            ResultPlayer::Controller => json!("controller"),
            ResultPlayer::ActingPlayer => {
                return Err(
                    "a performer this program records the result of (`you`, or a single performer)",
                );
            }
        };
        return Ok(pending);
    }
    let generic = matches!(
        reference.predicate,
        ObjectPredicate::ObjectKind(ObjectKind::Card | ObjectKind::Permanent)
    );
    let filter = if generic {
        Value::Null
    } else if reference.verb.preserves_card_characteristics()
        && (reference.predicate.is_in_domain(ObjectKind::Card)
            // A bare subtype noun (`another Desert`) names cards of that
            // subtype (CR 205.3).
            || (reference.predicate.has_nominal_head()
                && reference.predicate.supports_domain(ObjectKind::Card)))
    {
        lower_card_object_predicate(&reference.predicate)
    } else if reference.verb.preserves_permanents()
        && reference.predicate.is_in_domain(ObjectKind::Permanent)
    {
        lower_permanent_object_predicate(&reference.predicate)
    } else if removes_permanents(reference.verb)
        && reference.predicate.is_in_domain(ObjectKind::Permanent)
    {
        // `if an artifact was destroyed this way` (CR 608.2c, 608.2h): the
        // permanents are tested as they last existed on the battlefield,
        // by the type line and state their departure recorded.
        let filter = lower_permanent_object_predicate(&reference.predicate);
        if filter.is_null() {
            return Err("a restated noun the producing action guarantees or keeps readable");
        }
        let mut pending = json!({
            "kind": ACTION_RESULT_OBJECTS,
            "verb": reference.verb.ir_name(),
            "where": filter,
        });
        pending[LAST_KNOWN_FIELD] = json!(true);
        return Ok(pending);
    } else {
        return Err("a restated noun the producing action guarantees or keeps readable");
    };
    Ok(json!({
        "kind": ACTION_RESULT_OBJECTS,
        "verb": reference.verb.ir_name(),
        "where": filter,
    }))
}

/// The field of a pending restated result whose noun is tested on the
/// permanents' last known information (they left the battlefield).
const LAST_KNOWN_FIELD: &str = "lastKnown";

/// The field of a pending restated result that leaves out the ability's
/// source (`another Desert was returned this way`).
const EXCLUDE_SOURCE_FIELD: &str = "excludeSource";

/// The restated verbs whose action removes the permanents it affects from
/// the battlefield and records their departure (CR 701.8, 701.21a).
fn removes_permanents(verb: ActionResultVerb) -> bool {
    matches!(
        verb,
        ActionResultVerb::Destroyed | ActionResultVerb::Sacrificed
    )
}

/// The objects one producing runtime action affected, as a stable object
/// expression: its existing `bind`, the already stable card set a reveal
/// names (`revealCards` of bound, chosen or targeted cards), or a `bind`
/// installed now under the compiler-assigned identifier of `effect_index`.
/// A reveal of a set that is re-evaluated later (the library's top cards)
/// has no stable result and is refused.
pub(in crate::oracle::canonical) fn action_result_objects(
    producer: &mut Value,
    effect_index: usize,
) -> Result<Value, &'static str> {
    if let Some(existing) = producer.get("bind").and_then(Value::as_str) {
        return Ok(json!({ "kind": "boundObjects", "binding": existing }));
    }
    if producer["kind"].as_str() == Some("revealCards") {
        return matches!(
            producer["cards"]["kind"].as_str(),
            Some("boundObjects" | "decisionResult" | "chosenTargets")
        )
        .then(|| producer["cards"].clone())
        .ok_or("a revealed card set the program bound or chose");
    }
    let binding = action_result_binding(effect_index);
    producer["bind"] = json!(binding);
    Ok(json!({ "kind": "boundObjects", "binding": binding }))
}

/// Replaces every `boundObjects` reference to `binding` under `value`.
pub(in crate::oracle::canonical) fn rewrite_bound_objects(
    value: &mut Value,
    binding: &str,
    replacement: &Value,
) {
    match value {
        Value::Object(map)
            if map.get("kind").and_then(Value::as_str) == Some("boundObjects")
                && map.get("binding").and_then(Value::as_str) == Some(binding) =>
        {
            *value = replacement.clone();
        }
        Value::Object(map) => map
            .values_mut()
            .for_each(|child| rewrite_bound_objects(child, binding, replacement)),
        Value::Array(items) => items
            .iter_mut()
            .for_each(|child| rewrite_bound_objects(child, binding, replacement)),
        _ => {}
    }
}

/// Binds every pending `OBJECTS VERBed this way` count under `value` to the
/// action immediately before action `reader` (CR 608.2c): its lowering must
/// contain exactly one top-level runtime action of the restated verb, whose
/// `bind` records the affected objects (an existing binding is reused).
/// Anything else is an explicit failure, never a count of zero.
pub(in crate::oracle::canonical) fn bind_action_result_objects(
    action_starts: &[(usize, usize)],
    effects: &mut [Value],
    reader: usize,
    value: &mut Value,
) -> Result<(), &'static str> {
    bind_pending_action_result_objects(action_starts, effects, Some(reader), value)
}

/// Binds every pending `the number of OBJECTS VERBed this way` that records
/// its own reader action (a count inside an action's arguments). Each
/// top-level action is rebound on a copy, so the producer it binds (always
/// an earlier action) is updated in place.
pub(in crate::oracle::canonical) fn install_action_result_object_counts(
    action_starts: &[(usize, usize)],
    effects: &mut [Value],
) -> Result<(), &'static str> {
    for position in 0..effects.len() {
        let mut effect = effects[position].clone();
        bind_pending_action_result_objects(action_starts, effects, None, &mut effect)?;
        effects[position] = effect;
    }
    Ok(())
}

fn bind_pending_action_result_objects(
    action_starts: &[(usize, usize)],
    effects: &mut [Value],
    reader: Option<usize>,
    value: &mut Value,
) -> Result<(), &'static str> {
    match value {
        Value::Object(map)
            if map.get("kind").and_then(Value::as_str) == Some(ACTION_RESULT_OBJECTS) =>
        {
            let verb = map
                .get("verb")
                .and_then(Value::as_str)
                .and_then(ActionResultVerb::from_ir_name)
                .ok_or("a known restated verb")?;
            // A sentence condition may restate the optional instruction just
            // before it (`action_result_lowering.rs`), whether its count has
            // no reader of its own or is a total that records its reader
            // (`If the total mana value of the cards exiled this way`, read
            // over a chosen repetition, CR 608.2d).
            let condition = reader.is_some();
            let reader = map
                .get("reader")
                .and_then(Value::as_u64)
                .and_then(|reader| usize::try_from(reader).ok())
                .or(reader)
                .ok_or("the action that reads the restated objects")?;
            // The nearest earlier action whose lowering runs the verb.
            let producer = (0..reader).rev().find_map(|index| {
                let (from, _) = *action_starts.get(index)?;
                // The last lowered action ends with the program lowered so far.
                let to = action_starts
                    .get(index + 1)
                    .map_or(effects.len(), |(to, _)| *to);
                let producers = (from..to)
                    .filter(|position| records_restated_result(verb, &effects[*position]))
                    .collect::<Vec<_>>();
                (!producers.is_empty()).then_some((index, producers))
            });
            let Some((previous, producers)) = producer else {
                // `You may reveal that card. If an instant card is revealed
                // this way`: the program lowering absorbs the condition into
                // that optional instruction, or fails there.
                if condition && optional_result_may_precede(action_starts, effects, reader, verb) {
                    return Ok(());
                }
                return Err("an earlier action of this program that the phrase restates");
            };
            let [position] = producers.as_slice() else {
                return Err(
                    "one preceding top-level runtime action recording the restated objects",
                );
            };
            let bound = restated_producer_objects(&mut effects[*position], previous, verb)?;
            let bound = bind_restated_slots(map, bound, effects, *position)?;
            let filter = map.get("where").cloned().unwrap_or(Value::Null);
            let exclude_source =
                map.get(EXCLUDE_SOURCE_FIELD).and_then(Value::as_bool) == Some(true);
            if exclude_source
                && (map.get(ACTION_RESULT_AGGREGATE_FIELD).is_some()
                    || map.get(ACTION_RESULT_TOTAL_FIELD).is_some()
                    || map.get(LAST_KNOWN_FIELD).is_some())
            {
                return Err("another restated object counted by its identity");
            }
            // `the greatest mana value among cards discarded this way`: the
            // shared aggregate over the bound objects (`object_predicate.rs`).
            if let Some(aggregate) = map.get(ACTION_RESULT_AGGREGATE_FIELD).cloned() {
                *value = bound_action_result_aggregate(&aggregate, bound, filter);
                return Ok(());
            }
            // `the total PROPERTY of OBJECTS VERBed this way`: the sum over
            // the bound objects, each read as last known information once
            // it left the battlefield (CR 608.2h).
            if let Some(property) = map.get(ACTION_RESULT_TOTAL_FIELD).cloned() {
                let binding = match (bound["kind"].as_str(), bound["binding"].as_str()) {
                    (Some("boundObjects"), Some(binding)) => binding.to_owned(),
                    _ => return Err("a producing action that binds the objects it affected"),
                };
                let mut total = json!({
                    "kind": "sumBoundObjectProperty",
                    "binding": binding,
                    "property": property,
                });
                if !filter.is_null() {
                    total["where"] = filter;
                }
                *value = total;
                return Ok(());
            }
            // A restated noun of departed permanents: counted on their last
            // known information.
            if map.get(LAST_KNOWN_FIELD).and_then(Value::as_bool) == Some(true) {
                let binding = match (bound["kind"].as_str(), bound["binding"].as_str()) {
                    (Some("boundObjects"), Some(binding)) => binding.to_owned(),
                    _ => return Err("a producing action that binds the objects it affected"),
                };
                *value = json!({
                    "kind": "countBoundObjectsLastKnown",
                    "binding": binding,
                    "where": filter,
                });
                return Ok(());
            }
            let objects = if filter.is_null() {
                bound
            } else {
                json!({ "kind": "filterObjects", "objects": bound, "where": filter })
            };
            *value = json!({
                "kind": "countObjects",
                "objects": if exclude_source {
                    json!({ "kind": "setDifference", "left": objects, "right": self_ref() })
                } else {
                    objects
                },
            });
            Ok(())
        }
        Value::Object(map) => map.values_mut().try_for_each(|child| {
            bind_pending_action_result_objects(action_starts, effects, reader, child)
        }),
        Value::Array(items) => items.iter_mut().try_for_each(|child| {
            bind_pending_action_result_objects(action_starts, effects, reader, child)
        }),
        _ => Ok(()),
    }
}

/// Lowers expressions that do not require a target-property binding. The
/// caller retains ownership of binding-aware forms such as `PowerOf`.
pub(in crate::oracle::canonical) fn lower_numeric_expression(
    expression: &NumericExpression,
) -> Option<Value> {
    lower_numeric_expression_in_context(
        expression,
        None,
        None,
        NumericQueryLoweringSupport::Unavailable,
    )
}

/// A parent may lower event quantities only with the binding it produced.
/// The default lowering path cannot emit an unbound eventQuantity leaf.
pub(in crate::oracle::canonical) fn lower_numeric_expression_for_event(
    expression: &NumericExpression,
    binding: EventNumericBinding,
) -> Option<Value> {
    lower_numeric_expression_in_context(
        expression,
        Some(binding),
        None,
        NumericQueryLoweringSupport::Unavailable,
    )
}

/// The single projection of a `for each` permanent count. Static continuous
/// modifiers and every action quantity share it, so the same typed count
/// always lowers to the same runtime expression.
pub(in crate::oracle::canonical) fn lower_permanent_count(
    count: &PermanentCountNode,
) -> Option<Value> {
    let predicate = lower_permanent_object_predicate(&count.predicate);
    let mut lowered = match count.measure {
        PermanentCountMeasure::Objects => {
            match count.controller {
                None => {
                    json!({ "kind": "countPermanents", "where": predicate, "allPlayers": true })
                }
                Some(ObjectControllerScope::AbilityController) => {
                    json!({ "kind": "countPermanents", "where": predicate, "player": controller() })
                }
                // `your opponents control`: the engine's opponents-controlled
                // count, which has no source exclusion.
                Some(ObjectControllerScope::OpponentOfAbilityController)
                    if !count.exclude_source =>
                {
                    return Some(json!({
                        "kind": "countPermanentsControlledByOpponents",
                        "player": controller(),
                        "where": predicate,
                    }));
                }
                // `lands defending player controls` in the amount of the
                // attacking source (CR 506.2, 611.3a).
                Some(ObjectControllerScope::Player(RelatedPlayer::Bound(
                    BoundPlayerReference::DefendingPlayer,
                ))) => {
                    return (!count.exclude_source).then(|| {
                        json!({
                            "kind": "countDefendingPlayerPermanents",
                            "attacker": self_ref(),
                            "where": predicate,
                        })
                    });
                }
                // `target opponent controls`, `its controller controls`:
                // the permanents of that one player.
                Some(ObjectControllerScope::Player(player)) => json!({
                    "kind": "countPermanents",
                    "where": predicate,
                    "player": lower_related_player(player),
                }),
                // `Swamps they control` after an event naming a player: the
                // player the triggering event records (CR 603.2).
                Some(ObjectControllerScope::EventPlayer) => json!({
                    "kind": "countPermanents",
                    "where": predicate,
                    "player": { "kind": "triggeringPlayer" },
                }),
                // `you don't control`: no engine aggregate counts for that
                // player relation yet.
                Some(_) => return None,
            }
        }
        PermanentCountMeasure::DistinctColors => {
            if count.controller != Some(ObjectControllerScope::AbilityController) {
                return None;
            }
            json!({ "kind": "countDistinctColors", "player": controller(), "where": predicate })
        }
        PermanentCountMeasure::DistinctNames => {
            // The engine's name count has no source exclusion.
            if count.controller != Some(ObjectControllerScope::AbilityController)
                || count.exclude_source
            {
                return None;
            }
            json!({ "kind": "countDistinctPermanentNames", "player": controller(), "where": predicate })
        }
        PermanentCountMeasure::DistinctBasicLandTypes => {
            // The engine's Domain count reads every land its player controls:
            // the ability controller's, or the triggering event's player's
            // (`basic land types among lands they control`).
            let player = match count.controller {
                Some(ObjectControllerScope::AbilityController) => controller(),
                Some(ObjectControllerScope::EventPlayer) => json!({ "kind": "triggeringPlayer" }),
                // `lands they control` of an action's acting player.
                Some(ObjectControllerScope::Player(RelatedPlayer::Bound(
                    BoundPlayerReference::ActingPlayer,
                ))) => json!({ "kind": ACTING_PLAYER }),
                _ => return None,
            };
            if count.exclude_source
                || count.predicate != ObjectPredicate::CardType(ObjectCardType::Land)
            {
                return None;
            }
            return Some(json!({ "kind": "domainCount", "player": player }));
        }
    };
    if count.exclude_source {
        lowered["excludeSource"] = json!(true);
    }
    Some(lowered)
}

/// Explicit consumer capability, not a new numeric-expression grammar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum NumericQueryLoweringSupport {
    Unavailable,
    CastingCost,
}

/// Lowers an expression at an effect-program position whose target
/// properties read the declarations `resolve` names (a condition reading
/// `that creature's power` after the action that declared it).
pub(in crate::oracle::canonical) fn lower_numeric_expression_with_bound_targets(
    expression: &NumericExpression,
    resolve: &dyn Fn(TargetBinding) -> Option<Value>,
) -> Option<Value> {
    lower_numeric_expression_in_context(
        expression,
        None,
        Some(resolve),
        NumericQueryLoweringSupport::Unavailable,
    )
}

pub(in crate::oracle::canonical) fn lower_numeric_expression_with_query_support(
    expression: &NumericExpression,
    support: NumericQueryLoweringSupport,
) -> Option<Value> {
    lower_numeric_expression_in_context(expression, None, None, support)
}

fn lower_numeric_expression_in_context(
    expression: &NumericExpression,
    event_binding: Option<EventNumericBinding>,
    target_binding: Option<&dyn Fn(TargetBinding) -> Option<Value>>,
    query_support: NumericQueryLoweringSupport,
) -> Option<Value> {
    match expression {
        NumericExpression::Atom(atom) => Some(lower_numeric_atom(atom.clone())),
        NumericExpression::CountQuery(query) => match query_support {
            NumericQueryLoweringSupport::CastingCost => lower_scoped_object_query_count(query),
            NumericQueryLoweringSupport::Unavailable => lower_scoped_object_query_amount(query),
        },
        NumericExpression::ObjectProperty {
            object: LocalObjectReference::SourceSelf,
            property,
        } => Some(json!({
            "kind": match property {
                NumericObjectProperty::Power => "powerOf",
                NumericObjectProperty::Toughness => "toughnessOf",
                // The source's own mana value has no source-relative
                // evaluator; it is never lowered as another object's.
                NumericObjectProperty::ManaValue => return None,
            },
            "object": self_ref(),
        })),
        NumericExpression::CountCounters {
            object: LocalObjectReference::SourceSelf,
            counter,
        } => Some(json!({
            "kind":"countCounters", "object":self_ref(), "counter":counter.as_str(),
        })),
        // A granted ability's grantor has no numeric reading yet.
        NumericExpression::ObjectProperty {
            object: LocalObjectReference::GrantingSource,
            ..
        }
        | NumericExpression::CountCounters {
            object: LocalObjectReference::GrantingSource,
            ..
        } => None,
        // Bound per recipient by the enclosing action; never standalone.
        NumericExpression::CountersOnRecipient { .. } => None,
        NumericExpression::PermanentCount(count) => lower_permanent_count(count),
        NumericExpression::SourceCastX => Some(json!({ "kind": "sourceCastXValue" })),
        NumericExpression::ColorsOfManaSpentToCastSource => {
            Some(json!({ "kind": "colorsOfManaSpentToCastSource" }))
        }
        NumericExpression::EventValue(EventNumericBinding::DamageAmount) => {
            Some(decision_result("damageAmount"))
        }
        // The damage a prevention replaces and the part it prevented, given
        // to the instructions it adds (CR 615.5).
        NumericExpression::EventValue(EventNumericBinding::PreventedDamage) => {
            Some(decision_result("damagePreventedAmount"))
        }
        // The amounts the runtime records with each triggering occurrence.
        NumericExpression::EventValue(EventNumericBinding::LifeGained) => {
            Some(decision_result("lifeGainedAmount"))
        }
        NumericExpression::EventValue(EventNumericBinding::LifeLost) => {
            Some(decision_result("lifeLostAmount"))
        }
        NumericExpression::EventValue(EventNumericBinding::CountersPut) => {
            Some(decision_result("counterCount"))
        }
        NumericExpression::EventValue(EventNumericBinding::EventObjectCount) => {
            Some(decision_result("eventObjectCount"))
        }
        NumericExpression::EventValue(EventNumericBinding::CastSpellManaValue) => {
            Some(json!({ "kind": "triggeringSpellManaValue" }))
        }
        NumericExpression::EventValue(EventNumericBinding::ReplacementQuantity) => (event_binding
            == Some(EventNumericBinding::ReplacementQuantity))
        .then(|| json!({ "kind": "eventQuantity" })),
        // Resolved and bound by the program lowering (see
        // `install_action_result_quantities`); left unresolved it is no
        // runtime expression and is refused.
        // `the number of cards revealed this way`: bound by the program
        // lowering to the nearest earlier action of the restated verb.
        NumericExpression::ActionResultQuantity {
            reader_effect,
            quantity: ActionResultQuantity::Objects(reference),
        } => {
            let mut pending = lower_action_result_objects(reference).ok()?;
            pending["reader"] = json!(reader_effect);
            Some(pending)
        }
        // `the greatest number of OBJECTS a player VERBed this way`: bound
        // by the population lowering to the preceding member action
        // (`bind_member_step_quantities`). Its noun is re-read on the bound
        // objects as a restated count's is; last known information of
        // departed permanents is not read per member.
        NumericExpression::ActionResultQuantity {
            reader_effect,
            quantity: quantity @ ActionResultQuantity::GreatestPerPlayer(reference),
        } => {
            let restated = lower_action_result_objects(reference).ok()?;
            if restated.get(LAST_KNOWN_FIELD).is_some() {
                return None;
            }
            Some(json!({
                "kind": ACTION_RESULT_QUANTITY,
                "reader": reader_effect,
                "quantity": quantity.ir_name(),
                "verb": restated["verb"].clone(),
                "where": restated["where"].clone(),
            }))
        }
        // The latest random or contested outcome: its definite binding.
        NumericExpression::ActionResultQuantity {
            quantity: ActionResultQuantity::RandomResult(outcome),
            ..
        } => Some(lower_random_result_quantity(*outcome)),
        NumericExpression::ActionResultQuantity {
            reader_effect,
            quantity,
        } => Some(json!({
            "kind": ACTION_RESULT_QUANTITY,
            "reader": reader_effect,
            "quantity": quantity.ir_name(),
        })),
        NumericExpression::Devotion(colors) => Some(json!({
            "kind": "devotion",
            "player": controller(),
            "colors": colors
                .iter()
                .map(|color| canonical_color_name(*color))
                .collect::<Vec<_>>(),
        })),
        NumericExpression::EventHistoryCount(node) => Some(lower_event_history_count(
            &node.pattern,
            node.scope,
            node.aggregate,
        )),
        NumericExpression::OpponentCount(OpponentFact::AttackedByControllerThisCombat) => {
            Some(json!({ "kind": "countOpponentsAttackedThisCombat", "player": controller() }))
        }
        NumericExpression::OpponentCount(OpponentFact::Any) => {
            Some(json!({ "kind": "countOpponents", "player": controller() }))
        }
        NumericExpression::OpponentCount(OpponentFact::AttackedByControllerThisTurn) => {
            Some(json!({ "kind": "countOpponentsAttackedThisTurn", "player": controller() }))
        }
        NumericExpression::Quantity(quantity) => match quantity.as_ref() {
            // The greater (or least) of several quantities, each lowered in
            // this context.
            NumericQuantity::Greatest(operands) | NumericQuantity::Least(operands) => Some(json!({
                "kind": if matches!(quantity.as_ref(), NumericQuantity::Greatest(_)) {
                    "maximum"
                } else {
                    "minimum"
                },
                "operands": operands
                    .iter()
                    .map(|operand| lower_numeric_expression_in_context(
                        operand,
                        event_binding,
                        target_binding,
                        query_support,
                    ))
                    .collect::<Option<Vec<_>>>()?,
            })),
            // The shared aggregate over an object set (`numeric_aggregate`
            // of the engine); a declared target it reads resolves here.
            NumericQuantity::Aggregate(node) => lower_object_aggregate(node, target_binding),
            // `for each of those creatures`: the members of one bound set,
            // counted by the shared runtime collection count.
            NumericQuantity::SetMembers(reference) => Some(json!({
                "kind": "countObjects",
                "objects": lower_bound_object_set(*reference, target_binding)?,
            })),
            NumericQuantity::Difference(left, right) => Some(json!({
                "kind": "absoluteDifference",
                "left": lower_numeric_expression_in_context(left, event_binding, target_binding, query_support)?,
                "right": lower_numeric_expression_in_context(right, event_binding, target_binding, query_support)?,
            })),
            // `counters on it` naming one object other than the source: a
            // declared target reads its slot; another singular reference
            // its bound runtime object. The engine reads the live
            // permanent, else its last known counters (CR 608.2h).
            NumericQuantity::Counters {
                counter,
                holder: CounterHolder::Object(reference),
            } => {
                let object = match reference {
                    PermanentEffectReference::Target(binding) => target_binding?(*binding)?,
                    PermanentEffectReference::TargetSet(_) => return None,
                    reference => bound_permanent_reference_value(*reference, &[])?,
                };
                let mut count = json!({ "kind": "countObjectCounters", "object": object });
                if let Some(counter) = counter {
                    count["counter"] = json!(counter.as_str());
                }
                Some(count)
            }
            // `the damage dealt to it this turn` naming a declared slot
            // reads it through this context's target resolver.
            NumericQuantity::DamageReceivedThisTurn(node) => {
                lower_damage_received(node, target_binding)
            }
            other => lower_numeric_quantity(other),
        },
        NumericExpression::CountDistinctCardTypes { zone, predicate } => {
            let mut count = json!({
                "kind": "countDistinctCardTypes",
                "zone": match zone {
                    GraveyardScope::Controller => graveyard(controller()),
                    GraveyardScope::AllPlayers => json!({ "kind": "anyGraveyard" }),
                },
            });
            let filter = lower_card_object_predicate(predicate);
            if !filter.is_null() {
                count["where"] = filter;
            }
            Some(count)
        }
        NumericExpression::Add { left, right } => Some(json!({
            "kind": "add",
            "left": lower_numeric_expression_in_context(left, event_binding, target_binding, query_support)?,
            "right": lower_numeric_expression_in_context(right, event_binding, target_binding, query_support)?,
        })),
        NumericExpression::Subtract { left, right } => Some(json!({
            "kind": "subtract",
            "left": lower_numeric_expression_in_context(left, event_binding, target_binding, query_support)?,
            "right": lower_numeric_expression_in_context(right, event_binding, target_binding, query_support)?,
        })),
        NumericExpression::Multiply { left, right } => Some(json!({
            "kind": "multiply",
            "left": lower_numeric_expression_in_context(left, event_binding, target_binding, query_support)?,
            "right": lower_numeric_expression_in_context(right, event_binding, target_binding, query_support)?,
        })),
        NumericExpression::CardsInZone {
            player: LocalPlayerReference::Controller,
            zone: LocalZone::Library,
        } => Some(json!({
            "kind": "countCards",
            "zone": { "kind": "library", "player": controller() },
            "where": Value::Null,
        })),
        NumericExpression::CardsInZone { .. } => None,
        NumericExpression::ActionResultCount {
            effect_index,
            filter,
        } => filter.lower_count(&action_result_binding(*effect_index)),
        NumericExpression::PlayerFact {
            player: LocalPlayerReference::Controller,
            fact,
        } => Some(lower_player_fact(fact, controller())),
        // `the life that player lost this turn`, `the poison counters they
        // have`: the fact of the player the binding environment proved. A
        // reference with no context-free value refuses instead of reading
        // another player.
        NumericExpression::PlayerFact {
            player: LocalPlayerReference::Bound(reference),
            fact,
        } => {
            let player = lower_related_player(RelatedPlayer::Bound(*reference));
            if player["kind"].as_str() == Some("unresolvedRelatedPlayer") {
                return None;
            }
            Some(lower_player_fact(fact, player))
        }
        NumericExpression::PlayerFact { .. } => None,
        NumericExpression::Divide {
            left,
            right,
            rounding,
        } => Some(json!({
            "kind": "divide",
            "left": lower_numeric_expression_in_context(left, event_binding, target_binding, query_support)?,
            "right": lower_numeric_expression_in_context(right, event_binding, target_binding, query_support)?,
            "round": match rounding {
                NumericRounding::Down => "down",
                NumericRounding::Up => "up",
            },
        })),
        NumericExpression::SacrificedCostObjectProperty(property) => {
            Some(decision_result(sacrificed_cost_object_binding(*property)))
        }
        NumericExpression::GreatestPropertyAmong {
            property,
            predicate,
            aggregate: PropertyAggregate::Sum,
        } => match property {
            // The engine sums the current power of the controller's
            // permanents; no other property has a sum aggregate yet.
            SelectorNumericProperty::Power => Some(json!({
                "kind": "sumPowers",
                "player": controller(),
                "where": lower_permanent_object_predicate(predicate),
            })),
            // The other properties: the shared permanent total of one
            // player's permanents (CR 107.1), zero when there are none.
            SelectorNumericProperty::Toughness | SelectorNumericProperty::ManaValue => {
                Some(json!({
                    "kind": "sumPermanentProperty",
                    "player": controller(),
                    "where": lower_permanent_object_predicate(predicate),
                    "property": selector_property_ir_name(*property),
                }))
            }
        },
        NumericExpression::GreatestPropertyAmong {
            property,
            predicate,
            aggregate: PropertyAggregate::Greatest,
        } => Some(json!({
            "kind": match property {
                SelectorNumericProperty::Power => "greatestPower",
                SelectorNumericProperty::Toughness => "greatestToughness",
                SelectorNumericProperty::ManaValue => "greatestManaValue",
            },
            "player": controller(),
            "where": lower_permanent_object_predicate(predicate),
        })),
        // Only references that need no declared slot have a value here.
        NumericExpression::BoundObjectProperty { object, property } => Some(json!({
            "kind": match property {
                SelectorNumericProperty::Power => "powerOf",
                SelectorNumericProperty::Toughness => "toughnessOf",
                SelectorNumericProperty::ManaValue => "manaValueOf",
            },
            "object": bound_permanent_reference_value(*object, &[])?,
        })),
        NumericExpression::PowerOf(binding) => Some(json!({
            "kind":"powerOf", "object":target_binding?(*binding)?,
        })),
        NumericExpression::ManaValueOf(binding) => Some(json!({
            "kind":"manaValueOf", "object":target_binding?(*binding)?,
        })),
        NumericExpression::QualifiedTargetProperty {
            object, property, ..
        } => Some(json!({
            "kind":match property {
                SelectorNumericProperty::Power => "powerOf",
                SelectorNumericProperty::Toughness => "toughnessOf",
                SelectorNumericProperty::ManaValue => "manaValueOf",
            }, "object":target_binding?(*object)?,
        })),
    }
}

/// One player fact of `player` (CR 119, 122.1): its life, the life it
/// gained or lost this turn, its counters of one kind, or its speed.
fn lower_player_fact(fact: &PlayerNumericFact, player: Value) -> Value {
    match fact {
        PlayerNumericFact::Counters(counter) => json!({
            "kind": "countPlayerCounters",
            "player": player,
            "counter": counter.as_str(),
        }),
        fact => json!({
            "kind": match fact {
                PlayerNumericFact::LifeGainedThisTurn => "lifeGainedThisTurn",
                PlayerNumericFact::LifeLostThisTurn => "lifeLostThisTurn",
                PlayerNumericFact::LifeTotal => "lifeTotal",
                PlayerNumericFact::StartingLifeTotal => "startingLifeTotal",
                PlayerNumericFact::Speed => "playerSpeed",
                PlayerNumericFact::PartySize => "partySize",
                PlayerNumericFact::Counters(_) => unreachable!("matched above"),
            },
            "player": player,
        }),
    }
}

/// The runtime expression of one record or collection aggregate
/// (`NumericQuantity`); `None` when no engine evaluator reads that shape.
fn lower_numeric_quantity(quantity: &NumericQuantity) -> Option<Value> {
    match quantity {
        NumericQuantity::ManaSpentToCast {
            spell,
            symbol,
            produced_by,
        } => {
            let mut amount = json!({
                "kind": "manaSpentToCast",
                "spell": match spell {
                    CastSpellReference::Source(LocalObjectReference::SourceSelf) => self_ref(),
                    CastSpellReference::EventSpell => json!({ "kind": "triggeringSpell" }),
                    CastSpellReference::Source(_)
                    | CastSpellReference::ObservedPermanent { .. }
                    | CastSpellReference::DeclaredTarget(_) => return None,
                },
            });
            if let Some(symbol) = symbol {
                amount["symbol"] = json!(symbol);
            }
            if let Some(subtype) = produced_by {
                amount["producedBySubtype"] = json!(subtype);
            }
            Some(amount)
        }
        NumericQuantity::CommanderCastsFromCommandZone => Some(json!({
            "kind": "commanderCastsFromCommandZone",
            "player": controller(),
        })),
        // The source's counters of one kind, or of every kind.
        NumericQuantity::Counters {
            counter,
            holder: CounterHolder::Source,
        } => {
            let mut count = json!({ "kind": "countCounters", "object": self_ref() });
            if let Some(counter) = counter {
                count["counter"] = json!(counter.as_str());
            }
            Some(count)
        }
        // The engine sums one counter kind over the permanents one player
        // controls; every kind, another player or a source exclusion has no
        // evaluator.
        NumericQuantity::Counters {
            counter: Some(counter),
            holder: CounterHolder::Permanents(query),
        } if query.controller == Some(ObjectControllerScope::AbilityController)
            && !query.exclude_source =>
        {
            Some(json!({
                "kind": "countCountersOnPermanents",
                "player": controller(),
                // The holders are permanents (`permanents you control`).
                "where": lower_permanent_object_predicate(&query.predicate),
                "counter": counter.as_str(),
            }))
        }
        NumericQuantity::Counters { .. } => None,
        NumericQuantity::DistinctCardValues {
            measure: DistinctCardMeasure::ManaValue,
            collection,
        } => {
            let mut count = lower_aggregate_collection(collection)?;
            count["kind"] = json!("countDistinctManaValues");
            Some(count)
        }
        NumericQuantity::ManaSymbolsAmongCards { color, collection } => {
            let mut count = lower_aggregate_collection(collection)?;
            count["kind"] = json!("countManaSymbolsAmongCards");
            count["color"] = json!(color.ir_symbol());
            Some(count)
        }
        // The acting player is a placeholder the singular action's own
        // player replaces (`bind_acting_player`); left in place it names no
        // player and the engine refuses the amount.
        NumericQuantity::ActingPlayerCards { zone } => Some(json!({
            "kind": "countCards",
            "zone": {
                "kind": match zone {
                    LocalZone::Library => "library",
                    LocalZone::Hand => "hand",
                },
                "player": { "kind": ACTING_PLAYER },
            },
            "where": Value::Null,
        })),
        // CR 102.1-102.3: the members of a restricted population, counted
        // by the engine's player count over the same `filterPlayers` node.
        NumericQuantity::Players(query) => {
            // `for each opponent who drew a card this way`: each member's
            // own result, recorded by the preceding action's player loop.
            if let Some(PlayerRelativePredicate::ActionResult(result)) = &query.predicate {
                return super::pending_member_result_count(query, result);
            }
            let players = lower_player_population_query(query, None).ok()?;
            // `players in the game` (CR 102.1): an unrestricted population of
            // every player is the bare player count.
            if players.as_object().is_some_and(|fields| fields.len() == 2)
                && players["players"]["kind"] == "eachPlayer"
            {
                return Some(json!({"kind": "countPlayers"}));
            }
            Some(json!({"kind": "countPlayers", "players": players}))
        }
        // Lowered in their expression context (`lower_numeric_expression_in_context`).
        NumericQuantity::Greatest(_)
        | NumericQuantity::Least(_)
        | NumericQuantity::Aggregate(_)
        | NumericQuantity::SetMembers(_)
        | NumericQuantity::Difference(..) => None,
        // CR 102.1-102.3: the members whose measure compares with the
        // controller's; each member is the measure's `quantifiedPlayer`.
        NumericQuantity::PlayersComparedWithController {
            players,
            measure,
            operator,
        } => Some(json!({
            "kind": "countPlayersComparedWithController",
            "player": controller(),
            "players": lower_player_set_reference(*players),
            "operator": operator.ir_operator(),
            "value": lower_player_measure(measure, json!({ "kind": "quantifiedPlayer" })),
        })),
        // CR 903.8: the greatest tax among the controller's commanders.
        NumericQuantity::HighestCommanderTax => Some(json!({
            "kind": "highestCommanderTax",
            "player": controller(),
        })),
        // CR 903.4: the colors of the commanders the controller owns.
        NumericQuantity::CommanderIdentityColors => Some(json!({
            "kind": "commanderColorIdentityCount",
            "player": controller(),
        })),
        // One named player's records of the turn.
        NumericQuantity::PlayerHistory(node) => {
            let player = super::lower_related_player(node.player);
            if player["kind"].as_str() == Some("unresolvedRelatedPlayer") {
                return None;
            }
            let mut count = lower_event_history_count(
                &node.pattern,
                HistoryScope::ThisTurn,
                HistoryAggregate::Total,
            );
            count["player"] = player;
            Some(count)
        }
        // One measure of the ability's controller.
        NumericQuantity::ControllerMeasure(measure) => {
            Some(lower_player_measure(measure, controller()))
        }
        // The players whose measure is the extremum of every player's.
        NumericQuantity::PlayersAtExtremum { measure, extremum } => Some(json!({
            "kind": "countPlayersAtExtremum",
            "extremum": match extremum {
                PlayerExtremum::Greatest => "greatest",
                PlayerExtremum::Least => "least",
            },
            "value": lower_player_measure(measure, json!({ "kind": "quantifiedPlayer" })),
        })),
        // The extremum of one measure across a player population: the same
        // `opponentExtremum` read a player comparison lowers to, widened to
        // every player (`among all players`) by its `players` field.
        NumericQuantity::PlayerMeasureExtremum {
            players,
            measure,
            extremum,
        } => {
            let mut read = json!({
                "kind": "opponentExtremum",
                "extremum": match extremum {
                    PlayerExtremum::Greatest => "greatest",
                    PlayerExtremum::Least => "least",
                },
                "player": controller(),
                "value": lower_player_measure(measure, json!({ "kind": "quantifiedPlayer" })),
            });
            match players {
                PlayerSetReferenceNode::OpponentsOfAbilityController => {}
                PlayerSetReferenceNode::EachPlayer => read["players"] = json!("eachPlayer"),
                _ => return None,
            }
            Some(read)
        }
        // The resolving ability's own record, counted by the runtime from
        // the resolutions and activations it records this turn.
        NumericQuantity::AbilityHistory(measure) => Some(json!({ "kind": measure.ir_kind() })),
        // `the total PROPERTY of OBJECTS VERBed this way`: the pending
        // restated result, bound by the program lowering to its producer
        // (`bind_pending_action_result_objects`), then summed.
        NumericQuantity::PropertyTotal(PropertyTotalNode {
            property,
            collection: PropertyTotalCollection::ActionResult { reader, reference },
        }) => {
            let mut pending = lower_action_result_objects(reference).ok()?;
            pending["reader"] = json!(reader);
            pending[ACTION_RESULT_TOTAL_FIELD] = json!(selector_property_ir_name(*property));
            Some(pending)
        }
        // The number the activation declared for its payer-chosen cost
        // (CR 601.2h via 602.2b); the card-level binding proves the rule
        // declares it (`contextual_binding.rs`).
        NumericQuantity::CostChosenAmount => Some(decision_result(COST_CHOSEN_AMOUNT)),
        // The source's kick record (CR 702.33e-f): every payment, or one
        // printed kicker cost.
        NumericQuantity::KickCount { cost } => {
            let mut count = json!({ "kind": "kickCount", "spell": self_ref() });
            if let Some(cost) = cost {
                count["cost"] = json!(cost);
            }
            Some(count)
        }
        // CR 702.33d: the kick record of the spell a cast event names; the
        // cast trigger records it with the event's other spell facts.
        NumericQuantity::EventSpellKickCount => Some(json!({ "kind": "triggeringSpellKickCount" })),
        // CR 208.1: the power the cast trigger recorded for the spell with
        // its other cast facts, read back as a recorded decision.
        NumericQuantity::EventSpellPower => Some(decision_result("triggeringSpellPower")),
        // CR 122.1: one player-counter kind summed over the opponents.
        NumericQuantity::OpponentCounters(counter) => Some(json!({
            "kind": "countOpponentCounters",
            "player": controller(),
            "counter": counter.as_str(),
        })),
        // CR 706.2: the dice of the program's latest roll with that parity.
        NumericQuantity::DieResultsOfParity { even } => Some(json!({
            "kind": "countDieResults",
            "binding": DIE_ROLL_BINDING,
            "parity": if *even { "even" } else { "odd" },
        })),
        // CR 508.1a: the source's attack declarations in that span.
        NumericQuantity::SourceAttackCount { scope } => Some(json!({
            "kind": "sourceAttackCount",
            "object": self_ref(),
            "scope": scope.ir_name(),
        })),
        // CR 702.157a: the payments of the repeatable additional cost.
        NumericQuantity::AdditionalCostPaymentCount => Some(json!({
            "kind": "additionalCostPaymentCount",
            "spell": self_ref(),
        })),
        // CR 607.2a: the cards exiled with the source, counted through the
        // shared object count; card composition links the reader to the
        // face's exiles (`cardsExiledWithSource`, every exile of the face).
        NumericQuantity::LinkedExileCards { predicate } => {
            let objects = lower_linked_exile_collection(predicate)?;
            Some(json!({ "kind": "countObjects", "objects": objects }))
        }
        // One integer drawn from the inclusive range when the program binds
        // it (`numeric_quantities.rs` of the engine); only a `bind` reads it.
        NumericQuantity::RandomInteger { minimum, maximum } => Some(json!({
            "kind": "randomInteger",
            "minimum": minimum,
            "maximum": maximum,
        })),
        // CR 106.4: the engine's pool readers, whole or of one mana type.
        NumericQuantity::UnspentMana { symbol: None } => Some(json!({
            "kind": "manaPoolSize",
            "player": controller(),
        })),
        NumericQuantity::UnspentMana {
            symbol: Some(symbol),
        } => Some(json!({
            "kind": "manaPoolSymbolCount",
            "player": controller(),
            "symbol": symbol,
        })),
        NumericQuantity::EntryChosenNumber => Some(json!({
            "kind": "chosenNumber",
            "decisionId": crate::oracle::contextual_binding::ENTRY_NUMBER_REFERENCE,
        })),
        // Locked at announcement: no resolving action re-reads it. Only the
        // declaration binder of the defining program lowers its inner
        // expression (`announced_value`).
        NumericQuantity::Announced(_) => None,
        // CR 701.38a: a reader of the program's vote tally.
        NumericQuantity::Vote(quantity) => Some(super::lower_vote_quantity(quantity)),
        // The operand's own object target, declared by the program pass
        // (`declare_embedded_object_targets`).
        NumericQuantity::DeclaredTargetProperty(node) => lower_declared_target_property(node),
        // Without a target resolver only a recipient with a context-free
        // value is lowered.
        NumericQuantity::DamageReceivedThisTurn(node) => lower_damage_received(node, None),
        // The set a casting cost of the spell paid with: pending until card
        // composition binds it to the same face's cost
        // (`cost_paid_set_binding.rs`), which reads the noun in the domain
        // of that cost's objects.
        NumericQuantity::CostPaidSet(node) => Some(lower_cost_paid_set(node)),
    }
}

/// The pending read of a cost-paid set (`CostPaidSetNode`). The noun is
/// lowered in both object domains: the binder compares the one of the
/// producing cost's zone with the predicate that cost guarantees.
fn lower_cost_paid_set(node: &CostPaidSetNode) -> Value {
    let predicate = &node.reference.predicate;
    json!({
        "kind": crate::oracle::cost_paid_set_binding::PENDING_COST_PAID_SET,
        "verb": node.reference.verb.ir_name(),
        "generic": matches!(
            predicate,
            ObjectPredicate::ObjectKind(ObjectKind::Card | ObjectKind::Permanent)
        ),
        // Each domain's filter exists only when the restated noun names no
        // other object domain (`cards` has no permanent filter); the binder
        // treats a missing filter as a noun the cost does not guarantee.
        "permanentWhere": (!names_object_kind_other_than(predicate, ObjectKind::Permanent))
            .then(|| lower_permanent_object_predicate(predicate)),
        "cardWhere": (!names_object_kind_other_than(predicate, ObjectKind::Card))
            .then(|| lower_card_object_predicate(predicate)),
        "measure": match node.measure {
            CostPaidSetMeasure::Count => "count",
            CostPaidSetMeasure::Total(property) => selector_property_ir_name(property),
        },
    })
}

/// The field of a pending restated result that asks for the sum of one
/// property of the bound objects instead of their number.
const ACTION_RESULT_TOTAL_FIELD: &str = "total";

/// The runtime name of a summed numeric property.
fn selector_property_ir_name(property: SelectorNumericProperty) -> &'static str {
    match property {
        SelectorNumericProperty::Power => "power",
        SelectorNumericProperty::Toughness => "toughness",
        SelectorNumericProperty::ManaValue => "manaValue",
    }
}

/// The zone and filter of an aggregate's collection: the scoped card query's
/// zone, or the battlefield of the ability's controller.
fn lower_aggregate_collection(collection: &AggregateCollection) -> Option<Value> {
    match collection {
        AggregateCollection::Cards(cards) => lower_scoped_object_query_amount(cards),
        AggregateCollection::Permanents(query) => Some(json!({
            "zone": { "kind": "battlefield", "player": controller() },
            "where": lower_permanent_object_predicate(&query.predicate),
        })),
    }
}

/// The player an acting-player quantity (`half their library`) reads until
/// the enclosing singular action supplies it.
pub(in crate::oracle::canonical) const ACTING_PLAYER: &str = "pendingActingPlayer";

/// Replaces every acting-player placeholder under `value` by the single
/// player that performs the enclosing action (CR 109.5: `their` names it).
pub(in crate::oracle::canonical) fn bind_acting_player(value: &mut Value, player: &Value) {
    match value {
        Value::Object(map) if map.get("kind").and_then(Value::as_str) == Some(ACTING_PLAYER) => {
            *value = player.clone();
        }
        Value::Object(map) => map
            .values_mut()
            .for_each(|child| bind_acting_player(child, player)),
        Value::Array(items) => items
            .iter_mut()
            .for_each(|child| bind_acting_player(child, player)),
        _ => {}
    }
}

pub(in crate::oracle::canonical) fn lower_selector_numeric_comparison(
    left: SelectorNumericProperty,
    operator: NumericComparisonOperator,
    right: &NumericExpression,
) -> Option<Value> {
    let left = match left {
        SelectorNumericProperty::ManaValue => json!({
            "kind": "manaValueOf",
            "object": { "kind": "candidate" },
        }),
        SelectorNumericProperty::Power => json!({
            "kind": "powerOf",
            "object": { "kind": "candidate" },
        }),
        SelectorNumericProperty::Toughness => json!({
            "kind": "toughnessOf",
            "object": { "kind": "candidate" },
        }),
    };
    Some(compare(
        operator.ir_operator(),
        left,
        lower_numeric_expression(right)?,
    ))
}

#[cfg(test)]
#[path = "numeric_tests.rs"]
mod tests;

/// Context supplied only by a parent that owns the original typed target slot.
#[derive(Clone)]
pub(in crate::oracle::canonical) struct NumericTargetSlot {
    pub binding: TargetBinding,
    pub target_id: String,
    pub selector: TargetSelector,
    pub requires_post_zone_change_lki: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum TargetNumericLoweringError {
    MissingBinding,
    NominalMismatch,
    UnprovedCharacteristicDomain,
    PostZoneChangeLki,
    UnsupportedExpression,
}

/// A target slot whose power and toughness are a creature's: the slot is
/// guaranteed to be a creature, or every branch names a creature subtype
/// head (`target Dinosaur you control`), whose permanent is a creature or a
/// Kindred permanent without power (CR 208.3) — never another value.
pub(in crate::oracle::canonical) fn selector_reads_creature_power_toughness(
    selector: &TargetSelector,
) -> bool {
    if selector_implies_nominal(
        selector,
        &ObjectPredicate::CardType(ObjectCardType::Creature),
    ) {
        return true;
    }
    match selector {
        TargetSelector::Object(predicate) | TargetSelector::ControlledObject { predicate, .. } => {
            predicate.has_creature_subtype_head()
                && predicate.supports_domain(ObjectKind::Permanent)
        }
        TargetSelector::Union(branches) => {
            !branches.is_empty() && branches.iter().all(selector_reads_creature_power_toughness)
        }
        TargetSelector::Any | TargetSelector::Player(_) | TargetSelector::StackItem(_) => false,
    }
}

/// Preflight validates references without changing the arithmetic recursion.
/// Post-zone reads are proved only for the original battlefield permanent
/// incarnation. Stack/mixed/card domains remain capped; P/T additionally
/// requires the unchanged Creature characteristic-domain guard below.
fn validate_numeric_targets(
    expression: &NumericExpression,
    targets: &[NumericTargetSlot],
) -> Result<(), TargetNumericLoweringError> {
    match expression {
        NumericExpression::PowerOf(binding) | NumericExpression::ManaValueOf(binding) => {
            let target = targets
                .iter()
                .find(|target| target.binding == *binding)
                .ok_or(TargetNumericLoweringError::MissingBinding)?;
            if target.requires_post_zone_change_lki
                && !selector_implies_nominal(
                    &target.selector,
                    &ObjectPredicate::ObjectKind(ObjectKind::Permanent),
                )
            {
                return Err(TargetNumericLoweringError::PostZoneChangeLki);
            }
            if matches!(expression, NumericExpression::PowerOf(_))
                && !selector_reads_creature_power_toughness(&target.selector)
            {
                return Err(TargetNumericLoweringError::UnprovedCharacteristicDomain);
            }
            Ok(())
        }
        NumericExpression::QualifiedTargetProperty {
            object,
            required_nominal,
            property,
        } => {
            let target = targets
                .iter()
                .find(|target| target.binding == *object)
                .ok_or(TargetNumericLoweringError::MissingBinding)?;
            if !selector_implies_nominal(&target.selector, required_nominal) {
                return Err(TargetNumericLoweringError::NominalMismatch);
            }
            if target.requires_post_zone_change_lki
                && !selector_implies_nominal(
                    &target.selector,
                    &ObjectPredicate::ObjectKind(ObjectKind::Permanent),
                )
            {
                return Err(TargetNumericLoweringError::PostZoneChangeLki);
            }
            if matches!(
                property,
                SelectorNumericProperty::Power | SelectorNumericProperty::Toughness
            ) && !selector_reads_creature_power_toughness(&target.selector)
            {
                return Err(TargetNumericLoweringError::UnprovedCharacteristicDomain);
            }
            Ok(())
        }
        NumericExpression::Add { left, right }
        | NumericExpression::Subtract { left, right }
        | NumericExpression::Multiply { left, right }
        | NumericExpression::Divide { left, right, .. } => {
            validate_numeric_targets(left, targets)?;
            validate_numeric_targets(right, targets)
        }
        NumericExpression::Atom(NumericAtom::Integer(value)) if i32::try_from(*value).is_err() => {
            Err(TargetNumericLoweringError::UnsupportedExpression)
        }
        _ => Ok(()),
    }
}

pub(in crate::oracle::canonical) fn lower_numeric_expression_for_targets(
    expression: &NumericExpression,
    targets: &[NumericTargetSlot],
) -> Result<Value, TargetNumericLoweringError> {
    validate_numeric_targets(expression, targets)?;
    let resolve = |binding| {
        targets
            .iter()
            .find(|target| target.binding == binding)
            .map(|target| chosen_target(&target.target_id))
    };
    lower_numeric_expression_in_context(
        expression,
        None,
        Some(&resolve),
        NumericQueryLoweringSupport::Unavailable,
    )
    .ok_or(TargetNumericLoweringError::UnsupportedExpression)
}

#[cfg(test)]
#[path = "numeric_target_context_tests.rs"]
mod target_context_tests;

#[cfg(test)]
#[path = "numeric_target_review_tests.rs"]
mod independent_review_tests;
