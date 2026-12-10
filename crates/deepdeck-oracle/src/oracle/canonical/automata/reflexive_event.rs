//! Reflexive event connectors read by the shared event grammar (CR 603.12).
//!
//! ```text
//! ReflexiveEvent := ("when" | "whenever") Occurrence "this" "way" ","
//! ```
//!
//! After an instruction of a resolving program, `When a land enters this
//! way,` creates a reflexive triggered ability whose event is the
//! instruction's own action. The occurrence is the shared trigger event
//! clause (`read_event_clause`), read over a view of the same tokens whose
//! `this` stands for the clause boundary: the event grammar owns subjects,
//! quantities and verbs, and `this way` is the typed qualifier that binds
//! the occurrence to the objects the instruction affected. The program
//! parent owns the producing instruction, the body and the lowering.
//!
//! Only an occurrence that restates a result the producing action records
//! is claimed: a permanent entering the battlefield restates the permanents
//! a battlefield move put there (`PutOntoBattlefield`). Every other
//! occurrence (`When a creature dies this way`), and every qualifier the
//! restated objects do not prove (an entry state, an origin zone, a
//! controller relation, the source itself), fails explicitly at its own
//! state instead of being approximated.
//!
//! The forms the restated-result connector already reads (`When you
//! discard a nonland card this way,`, `When one or more creature cards are
//! milled this way,`) stay with it: this connector claims none of them.
use super::super::{MachineResult, OracleTokenCursor};
use super::*;

/// One reflexive event connector: the restated result the reflexive
/// ability triggers on, and whether it is one ability for every affected
/// object (`Whenever`, CR 603.2c) instead of one for the whole action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ReflexiveEventNode {
    pub result: ReflexiveResultNode,
    pub each_object: bool,
}

/// Lexical: the width (with its comma) of a reflexive event connector at
/// `offset`, or `None`. The clause opens with `when`/`whenever`, closes
/// with `this way ,` inside its sentence, and is no form of the
/// restated-result connector. It commits nothing.
pub(in crate::oracle::canonical) fn reflexive_event_connector_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<usize> {
    let word = |index: usize| cursor.peek_ahead(offset + index);
    let is = |index: usize, expected: &str| {
        word(index).is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    if !(is(0, "when") || is(0, "whenever")) {
        return None;
    }
    // `When you do,` and the restated-result forms belong to their own
    // connectors.
    if is(1, "you") && is(2, "do") {
        return None;
    }
    if super::reflexive_result_connector_at(cursor, offset).is_some() {
        return None;
    }
    let this = (1..24)
        .take_while(|index| word(*index).is_some_and(|raw| raw != "." && raw != ","))
        .find(|index| is(*index, "this") && is(index + 1, "way") && is(index + 2, ","))?;
    // An occurrence has at least a subject and a verb.
    (this >= 3).then_some(this + 3)
}

/// Reads a reflexive event connector (`reflexive_event_connector_at`), its
/// comma included. The occurrence is the shared event clause; the result
/// it restates is typed from that event, with its quantity (`a`/`an`: the
/// singular event; `one or more`: one event for any number of objects).
pub(in crate::oracle::canonical) fn recognize_reflexive_event_connector(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ReflexiveEventNode> {
    cursor.enter("reflexive-event.connector");
    let width = reflexive_event_connector_at(cursor, 0)
        .ok_or_else(|| cursor.fail("`When EVENT this way,` or `Whenever EVENT this way,`"))?;
    let this = cursor.position() + width - 3;
    let each_object = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("whenever"));
    // The quantity is the event subject's own determiner; the event node
    // keeps the subject's predicate only, so it is read lexically here and
    // the subject itself by the event clause.
    cursor.enter("reflexive-event.quantity");
    let one_or_more = match cursor.peek_ahead(1).map(str::to_ascii_lowercase).as_deref() {
        Some("one")
            if cursor
                .peek_ahead(2)
                .is_some_and(|raw| raw.eq_ignore_ascii_case("or"))
                && cursor
                    .peek_ahead(3)
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("more")) =>
        {
            true
        }
        Some("a" | "an") => false,
        _ => {
            let mut at = cursor.clone();
            at.advance_to(cursor.position() + 1)?;
            return Err(at.fail("`a`, `an` or `one or more` before the restated event subject"));
        }
    };
    cursor.require(
        !(each_object && one_or_more),
        "`Whenever` over a singular subject (`Whenever a land enters this way`)",
    )?;
    // The same tokens with `this` as the clause boundary: the event clause
    // stops there, at the same index.
    let mut view = cursor.token_slice(0, usize::MAX).to_vec();
    view[this].raw = ",".to_string();
    let mut trial = cursor.with_tokens(&view);
    cursor.enter("reflexive-event.occurrence");
    let event = match super::read_event_clause(&mut trial, &[], None, ",") {
        EventClauseAttempt::Recognized(event) => event,
        EventClauseAttempt::Rejected(failure) | EventClauseAttempt::Committed(failure) => {
            return Err(failure);
        }
        EventClauseAttempt::NotClaimed => {
            return Err(cursor.fail("a trigger event after `When`"));
        }
    };
    cursor.require(
        trial.position() == this + 1,
        "an occurrence that ends right before `this way`",
    )?;
    cursor.advance_to(this)?;
    cursor.enter("reflexive-event.restated-result");
    let (verb, predicate) = restated_result_of(cursor, &event)?;
    cursor.enter("reflexive-event.this-way");
    cursor.consume_phrase(&["this", "way"])?;
    cursor.consume(",")?;
    Ok(ReflexiveEventNode {
        // `Whenever` creates one ability per restated object, so the result
        // itself is read for any number of them.
        result: ReflexiveResultNode {
            verb,
            predicate,
            one_or_more: one_or_more || each_object,
        },
        each_object,
    })
}

/// The action result an occurrence restates, with the noun that narrows
/// it. `a NOUN enters` restates the permanents a battlefield move put onto
/// the battlefield (CR 110.2, 603.6a); any qualifier those permanents do not
/// prove, or any other occurrence, is an explicit failure.
fn restated_result_of(
    cursor: &OracleTokenCursor<'_>,
    event: &GenericTriggerEventNode,
) -> MachineResult<(ActionResultVerb, ObjectPredicate)> {
    let GenericTriggerEventNode::PermanentTransition {
        kind: PermanentTransitionKind::Entered,
        subjects,
        entry_state,
        origin,
        union_kind,
        during_combat,
    } = event
    else {
        return Err(cursor.fail(
            "an occurrence that restates the instruction's result (`a NOUN enters this way`)",
        ));
    };
    cursor.require(
        entry_state.is_none() && origin.is_none() && union_kind.is_none() && !during_combat,
        "an entering permanent without an entry state, origin, other transition or timing",
    )?;
    match subjects.alternatives.as_slice() {
        [
            PermanentDiedEventBranchNode::Filtered {
                predicate,
                controller: None,
                exclude_source: false,
            },
        ] if predicate.has_nominal_head() => {
            Ok((ActionResultVerb::PutOntoBattlefield, predicate.clone()))
        }
        _ => Err(cursor
            .fail("one nominal entering permanent without a controller relation or the source")),
    }
}
