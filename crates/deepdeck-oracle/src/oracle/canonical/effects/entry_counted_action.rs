//! Lowering of a counted entry body (CR 614.12): `As SOURCE enters, [you
//! may] sacrifice|reveal any number of OBJECTS. SOURCE enters with N KIND
//! counters on it for each NOUN VERBed this way.` (Devour, CR 702.82a;
//! Amplify, CR 702.38a).
//!
//! The action is one decision (`chooseEntryObjects`) and one replacement
//! operation that performs it and records how many objects it affected
//! (`sacrificeEntryChoices` / `revealEntryChoices`). The entering state's
//! `for each NOUN VERBed this way` is the shared action-result count; it
//! lowers to the recorded result, after the restated verb and noun are
//! proven to name this action.
use super::super::*;
use super::entry_frame::lower_entering_state_operations;
use crate::oracle::canonical::automata::entry_replacement::{
    EntryCountedActionNode, EntryCountedVerb,
};

const ENTRY_OBJECTS_DECISION: &str = "entryCountedObjects";
const ENTRY_OBJECTS_RESULT: &str = "entryCountedResult";

/// The decision, then the action and the entering-state operations.
pub(in crate::oracle::canonical) fn lower_entry_counted_action(
    cursor: &mut OracleTokenCursor<'_>,
    node: &EntryCountedFrameNode,
) -> MachineResult<(Value, Vec<Value>)> {
    cursor.enter("replacement.entry-action.lowering");
    let action = &node.action;
    cursor.require(
        domain_filter_is_representable(&action.objects),
        "a chosen-object predicate representable without erasing a Boolean branch",
    )?;
    let (zone, filter, operation) = match action.verb {
        EntryCountedVerb::Sacrifice => (
            "battlefield",
            lower_permanent_object_predicate(&action.objects),
            "sacrificeEntryChoices",
        ),
        EntryCountedVerb::Reveal => (
            "hand",
            lower_card_object_predicate(&action.objects),
            "revealEntryChoices",
        ),
    };
    cursor.require(
        !filter.is_null(),
        "a chosen-object predicate that constrains the objects",
    )?;
    let mut decision = json!({
        "id": ENTRY_OBJECTS_DECISION,
        "kind": "chooseEntryObjects",
        "zone": zone,
        "where": filter,
    });
    // CR 702.38a: the cards entering at the same time as the source are
    // not candidates; the runtime excludes the whole simultaneous batch.
    if action.excludes_entering_cards {
        decision["excludesSimultaneouslyEntering"] = Value::Bool(true);
    }
    let mut operations = vec![json!({
        "kind": operation,
        "decisionId": ENTRY_OBJECTS_DECISION,
        "result": ENTRY_OBJECTS_RESULT,
    })];
    cursor.enter("replacement.entry-action.counters");
    cursor.require(
        !node.state.counters.is_empty(),
        "counters scaled by the objects the entry action affected",
    )?;
    for counter in &node.state.counters {
        let count = lower_counted_entry_quantity(cursor, action, &counter.count)?;
        operations.push(json!({
            "kind": "putEnteringCounters",
            "counter": counter.counter.as_str(),
            "count": count,
        }));
    }
    // The rest of the entering state composes as in every entry frame.
    operations.extend(lower_entering_state_operations(
        cursor,
        node.state.tapped,
        &[],
        &node.state.keywords,
        &node.state.abilities,
    )?);
    Ok((decision, operations))
}

/// `for each NOUN VERBed this way` (the count itself) or `N ... for each`
/// (a literal multiple of it), read as the recorded result.
fn lower_counted_entry_quantity(
    cursor: &mut OracleTokenCursor<'_>,
    action: &EntryCountedActionNode,
    count: &NumericExpression,
) -> MachineResult<Value> {
    let result = json!({ "kind": "decisionResult", "decisionId": ENTRY_OBJECTS_RESULT });
    match count {
        NumericExpression::ActionResultQuantity { quantity, .. } => {
            restated_entry_action(cursor, action, quantity)?;
            Ok(result)
        }
        NumericExpression::Multiply { left, right } => {
            let NumericExpression::Atom(NumericAtom::Integer(factor)) = left.as_ref() else {
                return Err(cursor.fail("a literal multiple of the objects affected this way"));
            };
            let NumericExpression::ActionResultQuantity { quantity, .. } = right.as_ref() else {
                return Err(cursor.fail("a count of the objects affected this way"));
            };
            restated_entry_action(cursor, action, quantity)?;
            Ok(json!({ "kind": "multiply", "left": integer(*factor), "right": result }))
        }
        _ => Err(cursor.fail(
            "a counter quantity scaled by `for each NOUN VERBed this way` (the counted entry action)",
        )),
    }
}

/// The restated result names this action: its verb, its objects (or the
/// bare noun of its domain, `card revealed this way`), and no adjunct.
fn restated_entry_action(
    cursor: &mut OracleTokenCursor<'_>,
    action: &EntryCountedActionNode,
    quantity: &ActionResultQuantity,
) -> MachineResult<()> {
    cursor.enter("replacement.entry-action.restated-result");
    let ActionResultQuantity::Objects(reference) = quantity else {
        return Err(cursor.fail("the objects the entry action affected this way"));
    };
    let domain_noun = match action.verb {
        EntryCountedVerb::Sacrifice => ObjectPredicate::ObjectKind(ObjectKind::Permanent),
        EntryCountedVerb::Reveal => ObjectPredicate::ObjectKind(ObjectKind::Card),
    };
    cursor.require(
        reference.verb == action.verb.result_verb()
            && reference.adjuncts.is_empty()
            && (reference.predicate == action.objects || reference.predicate == domain_noun),
        "`NOUN VERBed this way` restating the entry action's verb and objects",
    )
}
