//! Passive event-history atoms: a recorded event stated in the passive voice
//! with its recipient as the prepositional object.
//!
//! ```text
//! PassiveHistory := AMOUNT ["combat"] "damage" "was" "dealt" "to" OBJECT SCOPE
//!                 | COUNT [COUNTER-NAME] ("counter" | "counters")
//!                   ("was" | "were") "put" "on" RECIPIENT SCOPE
//! OBJECT         := SOURCE-REFERENCE | "it" (an anaphor of the source)
//! RECIPIENT      := OBJECT | OBJECT-QUERY ["under" ("your" | "an opponent's") "control"]
//! SCOPE          := "this" "turn" | "last" "turn" | "this" "combat"
//! ```
//!
//! The atom is the shared event history (`EventHistory`) of the damage and
//! counter-placement records (CR 120.1, 122.1): the passive voice names no
//! actor, so the pattern has no actor relation. A singular recipient is the
//! ability's own source, the only object whose identity the history
//! pattern matches; any other singular object is refused instead of being
//! read as a population.

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    ConditionAtom, ConditionContext, ConditionObjectReference, CountThreshold, EventHistoryPattern,
    HistoryAggregate, HistoryEvent, HistoryMeasure, HistoryPlayer, HistoryQualifiers,
    LocalObjectReference, ObjectControllerScope, ObjectKind, ObjectPredicate,
    recognize_count_threshold, recognize_counter_name, recognize_object_query,
    recognize_source_reference,
};

/// The recorded event a passive history names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PassiveHistoryVerb {
    /// `damage was dealt to`.
    DamageDealt,
    /// `counter(s) was|were put on`.
    CountersPut,
}

fn word_is(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

fn contraction_is(cursor: &OracleTokenCursor<'_>, offset: usize, base: &str, tail: &str) -> bool {
    cursor.peek_ahead(offset).is_some_and(|raw| {
        let raw = raw.replace('\u{2019}', "'").to_ascii_lowercase();
        raw == format!("{base}'{tail}")
    })
}

fn consume_current(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    let raw = cursor
        .peek()
        .ok_or_else(|| cursor.fail("a token"))?
        .to_string();
    cursor.consume(&raw)
}

fn is_boundary(raw: &str) -> bool {
    matches!(raw, "," | "." | ";" | ":")
}

/// The passive verb and the offset of its noun (`damage`, `counter(s)`)
/// within the clause, before any boundary.
fn passive_history_verb_at(cursor: &OracleTokenCursor<'_>) -> Option<(usize, PassiveHistoryVerb)> {
    (0..8).find_map(|offset| {
        let raw = cursor.peek_ahead(offset)?;
        if is_boundary(raw) {
            return None;
        }
        if raw.eq_ignore_ascii_case("damage")
            && word_is(cursor, offset + 1, "was")
            && word_is(cursor, offset + 2, "dealt")
            && word_is(cursor, offset + 3, "to")
        {
            return Some((offset, PassiveHistoryVerb::DamageDealt));
        }
        if (raw.eq_ignore_ascii_case("counter") || raw.eq_ignore_ascii_case("counters"))
            && (word_is(cursor, offset + 1, "was") || word_is(cursor, offset + 1, "were"))
            && word_is(cursor, offset + 2, "put")
            && word_is(cursor, offset + 3, "on")
        {
            return Some((offset, PassiveHistoryVerb::CountersPut));
        }
        None
    })
}

/// The offset of the turn scope that closes the clause (`this turn`, `last
/// turn`, `this combat`), before any boundary.
fn history_scope_offset(cursor: &OracleTokenCursor<'_>, from: usize) -> Option<usize> {
    (from..from + 24).find_map(|offset| {
        let raw = cursor.peek_ahead(offset)?;
        if is_boundary(raw) {
            return None;
        }
        let scope = (raw.eq_ignore_ascii_case("this")
            && (word_is(cursor, offset + 1, "turn") || word_is(cursor, offset + 1, "combat")))
            || (raw.eq_ignore_ascii_case("last") && word_is(cursor, offset + 1, "turn"));
        scope.then_some(offset)
    })
}

/// Lexical lookahead: a passive damage or counter-placement history closed
/// by a turn scope. A result of this program (`excess damage was dealt this
/// way`) is the action result's, never claimed here.
pub(in crate::oracle::canonical) fn passive_event_history_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    passive_history_verb_at(cursor)
        .is_some_and(|(offset, _)| history_scope_offset(cursor, offset + 4).is_some())
}

/// Reads a passive event history (see the module grammar).
pub(in crate::oracle::canonical) fn recognize_passive_event_history_atom(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.history.passive.verb-position");
    let (offset, verb) = passive_history_verb_at(cursor)
        .ok_or_else(|| cursor.fail("`damage was dealt to` or `counter(s) was|were put on`"))?;
    match verb {
        PassiveHistoryVerb::DamageDealt => recognize_damage_history(cursor, context, offset),
        PassiveHistoryVerb::CountersPut => recognize_counter_history(cursor, context, offset),
    }
}

/// `4 or more damage was dealt to it this turn`, `combat damage was dealt
/// to CARDNAME this turn`: the amount of damage the source was dealt.
fn recognize_damage_history(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
    offset: usize,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.history.passive.damage.amount");
    let noun_position = cursor.position() + offset;
    // A bare `damage` is any positive amount.
    let threshold = if cursor.position() == noun_position
        || cursor.position() + 1 == noun_position && word_is(cursor, 0, "combat")
    {
        CountThreshold::at_least(1)
    } else {
        recognize_count_threshold(cursor, false)?
    };
    let mut qualifiers = HistoryQualifiers::default();
    if word_is(cursor, 0, "combat") {
        cursor.consume("combat")?;
        qualifiers.combat_damage = Some(true);
    }
    cursor.enter("condition.history.passive.damage.verb");
    cursor.require(
        cursor.position() == noun_position,
        "the damage amount right before `damage`",
    )?;
    cursor.consume_phrase(&["damage", "was", "dealt", "to"])?;
    cursor.enter("condition.history.passive.damage.recipient");
    recognize_source_recipient(cursor, context)?;
    qualifiers.object_is_source = true;
    let scope = super::recognize_history_scope(cursor)?;
    Ok(super::history_node(
        EventHistoryPattern {
            event: HistoryEvent::DamageDealtToPermanent,
            player: HistoryPlayer::Any,
            object: None,
            measure: HistoryMeasure::Amount,
            qualifiers,
        },
        scope,
        HistoryAggregate::Total,
        threshold,
    ))
}

/// `a counter was put on CARDNAME this turn`, `a +1/+1 counter was put on a
/// permanent under your control this turn`, `two or more counters were put
/// on it this turn`: the number of counters the placement records state.
fn recognize_counter_history(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
    offset: usize,
) -> MachineResult<ConditionAtom> {
    cursor.enter("condition.history.passive.counter.amount");
    let noun_position = cursor.position() + offset;
    let threshold = recognize_count_threshold(cursor, true)?;
    cursor.enter("condition.history.passive.counter.name");
    let counter = if cursor.position() < noun_position {
        Some(recognize_counter_name(cursor)?)
    } else {
        None
    };
    cursor.require(
        cursor.position() == noun_position,
        "a counter name right before `counter(s)`",
    )?;
    consume_current(cursor)?;
    cursor.enter("condition.history.passive.counter.verb");
    consume_current(cursor)?;
    cursor.consume_phrase(&["put", "on"])?;
    cursor.enter("condition.history.passive.counter.recipient");
    let mut qualifiers = HistoryQualifiers {
        counter,
        ..HistoryQualifiers::default()
    };
    let mut object = None;
    if recognize_singular_recipient(cursor, context)? {
        qualifiers.object_is_source = true;
    } else {
        let start = cursor.position();
        let scope_offset = history_scope_offset(cursor, 0)
            .ok_or_else(|| cursor.fail("a turn scope after the counters' recipient"))?;
        let under_offset = {
            let view: &OracleTokenCursor<'_> = cursor;
            (0..scope_offset)
                .find(|offset| word_is(view, *offset, "under"))
                .unwrap_or(scope_offset)
        };
        let under_position = start + under_offset;
        if word_is(cursor, 0, "a") || word_is(cursor, 0, "an") {
            consume_current(cursor)?;
        }
        let query = cursor.bounded(under_position, recognize_object_query)?;
        cursor.enter("condition.history.passive.counter.recipient-query");
        cursor.require(
            !query.exclude_source,
            "a counted recipient without `other` (the placement record keeps no source exclusion)",
        )?;
        cursor.require(
            query.predicate.supports_domain(ObjectKind::Permanent),
            "a predicate valid for a battlefield permanent",
        )?;
        let mut recipient_controller = match query.controller {
            None => None,
            Some(ObjectControllerScope::AbilityController) => Some(HistoryPlayer::Controller),
            Some(ObjectControllerScope::OpponentOfAbilityController) => {
                Some(HistoryPlayer::Opponent)
            }
            Some(_) => {
                return Err(cursor.fail("a controller relation of the counters' recipient"));
            }
        };
        if word_is(cursor, 0, "under") {
            cursor.enter("condition.history.passive.counter.control");
            cursor.require(
                recipient_controller.is_none(),
                "one control relation of the counters' recipient",
            )?;
            cursor.consume("under")?;
            recipient_controller = Some(if word_is(cursor, 0, "your") {
                cursor.consume("your")?;
                HistoryPlayer::Controller
            } else {
                cursor.consume("an")?;
                cursor.require(
                    contraction_is(cursor, 0, "opponent", "s"),
                    "`your control` or `an opponent's control`",
                )?;
                consume_current(cursor)?;
                HistoryPlayer::Opponent
            });
            cursor.consume("control")?;
        }
        qualifiers.recipient_controller = recipient_controller;
        object = (query.predicate != ObjectPredicate::ObjectKind(ObjectKind::Permanent))
            .then_some(query.predicate);
    }
    let scope = super::recognize_history_scope(cursor)?;
    Ok(super::history_node(
        EventHistoryPattern {
            event: HistoryEvent::CountersPlaced,
            player: HistoryPlayer::Any,
            object,
            measure: HistoryMeasure::Count,
            qualifiers,
        },
        scope,
        HistoryAggregate::Total,
        threshold,
    ))
}

/// The recipient as one referenced object (`it`, the source's name, `this
/// creature`) rather than a counted query: true when it was read. `it` is
/// always a reference; another phrase is a reference only when the shared
/// source-reference grammar reads it completely.
fn recognize_singular_recipient(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<bool> {
    if word_is(cursor, 0, "it") {
        recognize_source_recipient(cursor, context)?;
        return Ok(true);
    }
    if word_is(cursor, 0, "a") || word_is(cursor, 0, "an") {
        return Ok(false);
    }
    let mut attempt = cursor.clone();
    if recognize_source_recipient(&mut attempt, context).is_ok() {
        *cursor = attempt;
        return Ok(true);
    }
    Ok(false)
}

/// The recipient `it` or a source reference, which must name the ability's
/// own source: the history pattern matches the identity of the source only.
fn recognize_source_recipient(
    cursor: &mut OracleTokenCursor<'_>,
    context: &ConditionContext<'_>,
) -> MachineResult<()> {
    if word_is(cursor, 0, "it") {
        cursor.consume("it")?;
        let reference = super::resolve_object_anaphor(cursor, context)?;
        cursor.enter("condition.history.passive.recipient.source");
        return cursor.require(
            reference == ConditionObjectReference::SOURCE,
            "`it` that denotes the ability's own source (the history of another object's identity is not recorded)",
        );
    }
    let reference = recognize_source_reference(cursor, context.name_links, context.name_failure)?;
    cursor.enter("condition.history.passive.recipient.source");
    cursor.require(
        reference == LocalObjectReference::SourceSelf,
        "the ability's own source",
    )
}
