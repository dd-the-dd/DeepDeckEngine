//! Lowering of the performers whose members an earlier action of the
//! program determines (CR 608.2c): a population restricted by its members'
//! performance of the immediately preceding population action (`Each player
//! may shuffle ... . Each player who does draws seven cards.`).
//!
//! The effect-sequence lowering delegates to [`lower_derived_performer`]
//! before its own performer lowering; every other performer keeps that
//! lowering. The producer's player loop records which members performed its
//! instruction (`forEachPlayer.record`, measured by the engine's
//! performance witnesses, CR 609.3), and the consumer's loop iterates the
//! members of its population that the record keeps (`recordedPlayers`).
use super::super::*;

/// The binding the producer's player loop records its performing members
/// under.
pub(in crate::oracle::canonical) fn performance_record_id(producer: usize) -> String {
    format!("performedPlayers{producer}")
}

/// Lowers the performer of the action whose primitives start at `start` of
/// `effects` when this module owns it; `None` for every other performer.
/// The caller wraps a failure as its own unsupported support limit.
pub(in crate::oracle::canonical) fn lower_derived_performer(
    cursor: &mut OracleTokenCursor<'_>,
    effects: &mut Vec<Value>,
    start: usize,
    effect_index: usize,
    performer: &PerformerNode,
) -> Option<MachineResult<()>> {
    let PerformerNode::FilteredPopulation(query) = performer else {
        return None;
    };
    let (producer, outcome) = match &query.predicate {
        Some(PlayerRelativePredicate::Performance {
            producer,
            performed,
        }) => (*producer, ObservedOutcome::Performed(*performed)),
        // `each opponent who didn't discard a nonland card this way`: the
        // member's own restated objects of the same producer.
        Some(PlayerRelativePredicate::ActionResult(result)) => {
            (result.producer, ObservedOutcome::RestatedResult(result))
        }
        _ => return None,
    };
    Some(lower_performance_population(
        cursor,
        effects,
        PerformanceConsumer {
            start,
            effect_index,
            query,
            producer,
            outcome,
        },
    ))
}

/// What the consumer observes of each member's performance of the producer:
/// whether it performed the instruction, or how many restated objects its
/// performance affected.
#[derive(Clone, Copy)]
enum ObservedOutcome<'a> {
    Performed(bool),
    RestatedResult(&'a MemberActionResult),
}

/// The action restricted by its members' performance, and the producer it
/// observes.
struct PerformanceConsumer<'a> {
    start: usize,
    effect_index: usize,
    query: &'a PlayerPopulationQueryNode,
    producer: usize,
    outcome: ObservedOutcome<'a>,
}

/// The record a producer loop keeps of each member's restated result for
/// the relative of the action at `consumer`.
fn member_result_record_id(producer: usize, consumer: usize) -> String {
    format!("memberResult{producer}:{consumer}")
}

/// The comparison a member's recorded count must satisfy: the threshold, or
/// its complement for a negated relative (`who didn't discard a nonland
/// card`: fewer than one).
fn restated_count_comparison(result: &MemberActionResult) -> (&'static str, i64) {
    let value = result.threshold.value;
    let operator = match (result.threshold.operator, result.negated) {
        (ThresholdOperator::AtLeast, false) => ">=",
        (ThresholdOperator::AtLeast, true) => "<",
        (ThresholdOperator::AtMost, false) => "<=",
        (ThresholdOperator::AtMost, true) => ">",
        (ThresholdOperator::Exactly, false) => "==",
        (ThresholdOperator::Exactly, true) => "!=",
    };
    (operator, value)
}

/// `each player who does|doesn't|can't ACTION`: the producer's player loop
/// (`performer{producer}`, lowered earlier in this program) records its
/// performing members, and every member of the consumer's population whose
/// recorded performance is `performed` performs the action in turn order
/// (CR 101.4). `each player who discarded a card this way`: the producer's
/// loop records, in each member's own scope, the count of the restated
/// objects that member's performance affected (`recordMemberValues`), and
/// the consumer iterates the members whose count satisfies the relative
/// (`recordedMemberPlayers`). A producer the program did not lower as one
/// player loop, or whose member body records no restated object, is an
/// explicit failure.
fn lower_performance_population(
    cursor: &mut OracleTokenCursor<'_>,
    effects: &mut Vec<Value>,
    consumer: PerformanceConsumer<'_>,
) -> MachineResult<()> {
    let PerformanceConsumer {
        start,
        effect_index,
        query,
        producer,
        outcome,
    } = consumer;
    cursor.enter("lower.performer.performance-population");
    cursor.require(
        query.except.is_none() && !query.unique,
        "a population restricted only by its members' performance of the preceding action",
    )?;
    cursor.require(
        effects.len() > start,
        "an action that produces at least one primitive for its performer",
    )?;
    let record = match outcome {
        ObservedOutcome::Performed(_) => performance_record_id(producer),
        ObservedOutcome::RestatedResult(_) => member_result_record_id(producer, effect_index),
    };
    cursor.enter("lower.performer.performance-population.producer");
    // The producer is the action immediately before this one: its lowering
    // ends right before this action's primitives, with its player loop.
    cursor.require(
        producer + 1 == effect_index,
        "the population action immediately before the relative's action",
    )?;
    {
        let producer_loop = start
            .checked_sub(1)
            .and_then(|last| effects.get_mut(last))
            .filter(|effect| {
                effect["kind"] == "forEachPlayer"
                    && match outcome {
                        // The member record is kept per member binding.
                        ObservedOutcome::RestatedResult(_) => effect["bind"].is_string(),
                        ObservedOutcome::Performed(_) => effect
                            .get("record")
                            .is_none_or(|written| written.as_str() == Some(record.as_str())),
                    }
            });
        let producer_loop = cursor.require_value(
            producer_loop,
            "the lowered player loop of the population action whose performance the relative observes",
        )?;
        match outcome {
            ObservedOutcome::Performed(_) => producer_loop["record"] = json!(record),
            ObservedOutcome::RestatedResult(result) => {
                cursor.enter("lower.performer.performance-population.restated-result");
                let count = {
                    let body = producer_loop["effects"]
                        .as_array_mut()
                        .ok_or_else(|| cursor.fail("the member body of the producer's loop"))?;
                    super::member_restated_result_count(body, &result.reference)
                        .map_err(|expected| cursor.fail(expected))?
                };
                let entry = json!({ "as": record, "value": count });
                match producer_loop
                    .get_mut("recordMemberValues")
                    .and_then(Value::as_array_mut)
                {
                    Some(records) => records.push(entry),
                    None => producer_loop["recordMemberValues"] = json!([entry]),
                }
            }
        }
    }
    // CR 102.3: `each other player` is every player but the controller.
    let players = if query.excluding_controller {
        json!({"kind": "playersExcept", "player": controller()})
    } else {
        lower_player_set_reference(query.players)
    };
    let members = match outcome {
        ObservedOutcome::Performed(performed) => json!({
            "kind": "recordedPlayers",
            "players": players,
            "record": record,
            "performed": performed,
        }),
        ObservedOutcome::RestatedResult(result) => {
            let (operator, value) = restated_count_comparison(result);
            json!({
                "kind": "recordedMemberPlayers",
                "players": players,
                "record": record,
                "operator": operator,
                "value": value,
            })
        }
    };
    let bind = format!("performer{effect_index}");
    let member = json!({"kind": "boundValue", "id": bind});
    let body = effects
        .drain(start..)
        .map(|mut effect| {
            effect["performer"] = member.clone();
            effect
        })
        .collect::<Vec<_>>();
    let collect = super::resolution_object_choice::player_loop_collection(&body);
    let mut lowered = json!({
        "kind": "forEachPlayer",
        "bind": bind,
        "players": members,
        "effects": body,
    });
    if let Some(collect) = collect {
        lowered["collect"] = collect;
    }
    effects.push(lowered);
    Ok(())
}

/// `the exiled card's owner` (CR 607.2a, 108.3): the owner of the card the
/// paired exile of the source exiled, read when the action resolves (the
/// card stays in exile; once it left, its owner is read where it is now).
/// The reader carries the pair link, so card composition marks exactly one
/// exiling ability of the face to record the link (`card_composition.rs`).
pub(in crate::oracle::canonical) fn linked_exile_owner_performer() -> Value {
    json!({
        "kind": "ownerOf",
        "object": {"kind": "cardExiledWithSource", "link": "pair"},
    })
}

/// `that source's controller` (CR 120.1, 603.2): the player who controlled
/// the source of the triggering damage as it dealt that damage. The damage
/// event's record keeps it (`damageSourceControllerId`), so a source that
/// left the battlefield or the stack is still answered by its last known
/// controller (CR 608.2h); a trigger without that record has no performer.
pub(in crate::oracle::canonical) fn damage_source_controller_performer() -> Value {
    json!({"kind": "damageSourceController"})
}

/// `the active player`, `the attacking player` (CR 102.1, 506.2): the
/// player whose turn it is when the action resolves.
pub(in crate::oracle::canonical) fn turn_player_performer() -> Value {
    json!({"kind": "activePlayer"})
}

/// The player targets `declared` (one sequence's own declarations and the
/// ones it inherited) keyed as a sequence of an enclosed scope names them:
/// each binding `i` becomes the inherited binding `BASE + i`
/// (`player_antecedent::inherited_player_binding`, CR 608.2c). The enclosed
/// sequence starts with them; it never declares them again.
pub(in crate::oracle::canonical) fn inherited_player_target_ids(
    declared: &[(PlayerTargetBinding, String)],
) -> Vec<(PlayerTargetBinding, String)> {
    declared
        .iter()
        .map(|(binding, id)| {
            (
                PlayerTargetBinding {
                    effect_index: inherited_player_binding(binding.effect_index).0,
                },
                id.clone(),
            )
        })
        .collect()
}

/// The kind of a population count whose members' own restated results the
/// program lowering still has to bind to the producer's player loop.
const PENDING_MEMBER_RESULT: &str = "pendingMemberResultPlayers";

/// `for each opponent who drew a card this way` (CR 608.2c) before its
/// producer is known in lowered form: the restated objects and the
/// population, bound by [`bind_member_result_counts`]. Only the positive
/// existence of a restated object is counted; any other relative has no
/// lowered count.
pub(in crate::oracle::canonical) fn pending_member_result_count(
    query: &PlayerPopulationQueryNode,
    result: &MemberActionResult,
) -> Option<Value> {
    if query.except.is_some() || query.unique || restated_count_comparison(result) != (">=", 1) {
        return None;
    }
    let players = if query.excluding_controller {
        json!({"kind": "playersExcept", "player": controller()})
    } else {
        lower_player_set_reference(query.players)
    };
    Some(json!({
        "kind": "countPlayers",
        "players": {
            "kind": PENDING_MEMBER_RESULT,
            "producer": result.producer,
            "players": players,
            "result": lower_action_result_objects(&result.reference).ok()?,
        },
    }))
}

/// Binds the member-result counts of every action to the player loop of the
/// action immediately before it: the loop records, in each member's own
/// scope, one for a member whose performance affected a restated object and
/// zero for any other (`recordMemberValues`), and the count is the total of
/// that record. The counted population is the producer's own, so no member
/// outside the count adds to the total.
pub(in crate::oracle::canonical) fn bind_member_result_counts(
    cursor: &mut OracleTokenCursor<'_>,
    action_starts: &[(usize, usize)],
    effects: &mut [Value],
) -> MachineResult<()> {
    for (effect_index, bounds) in action_starts.windows(2).enumerate() {
        let (start, end) = (bounds[0].0, bounds[1].0);
        let mut pending = Vec::new();
        for effect in &effects[start..end] {
            collect_member_result_counts(effect, &mut pending);
        }
        for (ordinal, count) in pending.iter().enumerate() {
            cursor.enter("lower.member-result-count.producer");
            let record = format!(
                "{}.{ordinal}",
                member_result_record_id(effect_index.saturating_sub(1), effect_index)
            );
            let players = &count["players"];
            let producer = start
                .checked_sub(1)
                .and_then(|last| effects.get_mut(last))
                .filter(|effect| {
                    players["producer"].as_u64().map(|index| index + 1) == Some(effect_index as u64)
                        && effect["kind"] == "forEachPlayer"
                        && effect["bind"].is_string()
                        && effect["players"] == players["players"]
                });
            let producer = cursor.require_value(
                producer,
                "the player loop of the same population immediately before the count",
            )?;
            let body = producer["effects"]
                .as_array_mut()
                .ok_or_else(|| cursor.fail("the member body of the producer's loop"))?;
            let affected = super::member_pending_result_count(body, &players["result"])
                .map_err(|expected| cursor.fail(expected))?;
            let entry = json!({ "as": record, "value": minimum(vec![integer(1), affected]) });
            match producer
                .get_mut("recordMemberValues")
                .and_then(Value::as_array_mut)
            {
                Some(records) => records.push(entry),
                None => producer["recordMemberValues"] = json!([entry]),
            }
            let total = json!({ "kind": "totalRecordedMemberValue", "record": record });
            for effect in &mut effects[start..end] {
                rewrite_member_result_count(effect, count, &total);
            }
        }
    }
    Ok(())
}

/// The distinct pending member-result counts under `value`.
fn collect_member_result_counts(value: &Value, found: &mut Vec<Value>) {
    if value["players"]["kind"] == PENDING_MEMBER_RESULT {
        if !found.contains(value) {
            found.push(value.clone());
        }
        return;
    }
    match value {
        Value::Object(map) => map
            .values()
            .for_each(|child| collect_member_result_counts(child, found)),
        Value::Array(items) => items
            .iter()
            .for_each(|child| collect_member_result_counts(child, found)),
        _ => {}
    }
}

fn rewrite_member_result_count(value: &mut Value, count: &Value, total: &Value) {
    if value == count {
        *value = total.clone();
        return;
    }
    match value {
        Value::Object(map) => map
            .values_mut()
            .for_each(|child| rewrite_member_result_count(child, count, total)),
        Value::Array(items) => items
            .iter_mut()
            .for_each(|child| rewrite_member_result_count(child, count, total)),
        _ => {}
    }
}
