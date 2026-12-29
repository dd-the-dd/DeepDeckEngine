//! The additional effect of a damage prevention (CR 615.5): what a static
//! `If DAMAGE-EVENT, prevent that damage` does immediately afterward.
//!
//! ```text
//! Rider := "." [Gate] PROGRAM | ("and" | ",") PROGRAM
//! Gate  := "if" "damage" "is" "prevented" "this" "way" ","
//!        | "when" "damage" "is" "prevented" "this" "way" ","
//! ```
//!
//! The program is the shared effect program; this parent only installs what
//! the prevented event binds, the bindings a `is dealt damage` trigger has:
//! the damage it applied to (`that many`), the part it prevented (`the damage
//! prevented this way`, `1 damage prevented this way`; the two differ for
//! damage that can't be prevented, CR 615.12), the object or player the damage would have been
//! dealt to, and the controller of the damage source. No action is listed
//! here.
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    AttachedObjectRole, DamageEventNode, DamageEventRecipient, DamagePlayerRecipient,
    EffectProgramNode, EffectRecognitionContext, EventNumericBinding, EventObjectSlot,
    LocalObjectReference, ObjectCardType, ObjectKind, ObjectPredicate, PermanentEffectReference,
    TypedObservedEventObject, recognize_effect_program_with_context, triggered_body_context,
};

/// When the rider applies (CR 615.5, 615.12, 603.12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PreventionRiderGate {
    /// The rider is part of the prevention effect: it happens each time the
    /// effect applies, even to damage that can't be prevented (CR 615.12).
    Applied,
    /// `If damage is prevented this way, ...`: only an actual prevention.
    IfPrevented,
    /// `When damage is prevented this way, ...`: a reflexive triggered
    /// ability of an actual prevention (CR 603.12).
    WhenPrevented,
}

#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) struct PreventionRiderNode {
    pub gate: PreventionRiderGate,
    pub program: EffectProgramNode,
    /// `If a source would deal damage ...` applies to each source's damage;
    /// `If damage would be dealt ...` applies once to the simultaneous
    /// damage of every source (CR 615.5, 616.1).
    pub per_source: bool,
}

fn word_is(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

/// Whether a rider follows the prevention at the cursor: a coordinated
/// action, or a sentence after the prevention's period.
fn rider_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_is(cursor, 0, "and")
        || cursor.peek() == Some(",")
        || (cursor.peek() == Some(".") && cursor.peek_ahead(1).is_some_and(|raw| raw != "("))
}

/// The object the prevented damage would have been dealt to, as the
/// program's antecedent. The source itself is the event's subject instead.
fn damaged_object_slot(
    recipient: &DamageEventRecipient,
    attachment: Option<AttachedObjectRole>,
) -> Option<EventObjectSlot> {
    match recipient {
        DamageEventRecipient::Permanents {
            predicate,
            controller,
            ..
        } => Some(EventObjectSlot {
            reference: PermanentEffectReference::Observed(TypedObservedEventObject::EventPermanent),
            predicate: predicate
                .clone()
                .unwrap_or(ObjectPredicate::ObjectKind(ObjectKind::Permanent)),
            subject: false,
            departed: false,
            controller: *controller,
        }),
        DamageEventRecipient::AttachedPermanent => Some(EventObjectSlot {
            reference: PermanentEffectReference::Attached(attachment?),
            predicate: ObjectPredicate::CardType(ObjectCardType::Creature),
            subject: true,
            departed: false,
            controller: None,
        }),
        DamageEventRecipient::Player(_) | DamageEventRecipient::SourceSelf => None,
    }
}

/// The context the rider's program is read with. A prevention whose
/// recipients are alternatives binds no single recipient.
fn rider_context(
    event: &DamageEventNode,
    attachment: Option<AttachedObjectRole>,
) -> EffectRecognitionContext {
    let mut context = EffectRecognitionContext::for_source(LocalObjectReference::SourceSelf);
    if let [recipient] = event.recipients.as_slice() {
        if *recipient == DamageEventRecipient::SourceSelf {
            context = context.with_source_event_subject(LocalObjectReference::SourceSelf);
        }
        context.frame.event_object = damaged_object_slot(recipient, attachment);
        context.frame.event_player = matches!(
            recipient,
            DamageEventRecipient::Player(
                DamagePlayerRecipient::Opponent | DamagePlayerRecipient::AnyPlayer
            )
        );
    }
    context.frame.damage_source = event.source.is_some();
    context.frame.prevented_damage = true;
    triggered_body_context(context, attachment)
}

/// `if|when damage is prevented this way,` at the start of a rider sentence.
fn recognize_gate(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<PreventionRiderGate> {
    let passive = ["damage", "is", "prevented", "this", "way", ","]
        .iter()
        .enumerate()
        .all(|(at, word)| word_is(cursor, at + 1, word));
    let gate = if passive && word_is(cursor, 0, "if") {
        PreventionRiderGate::IfPrevented
    } else if passive && word_is(cursor, 0, "when") {
        PreventionRiderGate::WhenPrevented
    } else {
        return Ok(PreventionRiderGate::Applied);
    };
    cursor.enter("replacement.damage-prevention.rider.gate");
    cursor.advance_to(cursor.position() + 7)?;
    Ok(gate)
}

/// The rider after `prevent ... damage`, through its closing period; `None`
/// when the prevention's own period ends the ability.
pub(in crate::oracle::canonical) fn recognize_prevention_rider(
    cursor: &mut OracleTokenCursor<'_>,
    event: &DamageEventNode,
    attachment: Option<AttachedObjectRole>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<Option<PreventionRiderNode>> {
    if !rider_starts(cursor) {
        return Ok(None);
    }
    cursor.enter("replacement.damage-prevention.rider.connector");
    let connector = cursor.peek().unwrap_or_default().to_owned();
    cursor.consume(&connector)?;
    let gate = if connector == "." {
        recognize_gate(cursor)?
    } else {
        PreventionRiderGate::Applied
    };
    cursor.enter("replacement.damage-prevention.rider.program");
    let context = rider_context(event, attachment);
    let names = cursor.replace_source_names(Some(name_links.into()));
    let binding = cursor.event_numeric_binding();
    cursor.set_event_numeric_binding(Some(EventNumericBinding::DamageAmount));
    let program = recognize_effect_program_with_context(cursor, name_links, name_failure, &context);
    cursor.set_event_numeric_binding(binding);
    cursor.replace_source_names(names);
    Ok(Some(PreventionRiderNode {
        gate,
        program: program?,
        per_source: event.source.is_some(),
    }))
}

/// Whether the program being read is the rider of a damage prevention, the
/// only producer of an amount of damage `prevented this way`.
pub(in crate::oracle::canonical) fn prevented_damage_is_bound(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor.event_numeric_binding() == Some(EventNumericBinding::DamageAmount)
        && cursor
            .binding_environment()
            .is_some_and(|environment| environment.frame.prevented_damage)
}

/// The rider of a created `the next time` prevention, shared by the clones
/// of the frame that owns it. Two frames have the same rider only when they
/// are clones of one reading.
#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) struct CreatedPreventionRider(
    pub std::sync::Arc<PreventionRiderNode>,
);

impl PartialEq for CreatedPreventionRider {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for CreatedPreventionRider {}

/// The end of the sentence at the cursor, its period included, when it says
/// what happens with damage `prevented this way`.
fn prevented_sentence_end(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let length = (0..)
        .take_while(|offset| cursor.peek_ahead(*offset).is_some_and(|raw| raw != "."))
        .count();
    cursor.peek_ahead(length)?;
    (0..length)
        .any(|at| {
            ["prevented", "this", "way"]
                .iter()
                .enumerate()
                .all(|(offset, word)| word_is(cursor, at + offset, word))
        })
        .then(|| cursor.position() + length + 1)
}

/// Whether the sentence at the cursor belongs to the `the next time`
/// prevention the sentence just closed created.
pub(in crate::oracle::canonical) fn created_prevention_rider_starts(
    cursor: &OracleTokenCursor<'_>,
    frame: Option<&super::DelayedFrameNode>,
    effects_read: usize,
) -> bool {
    frame.is_some_and(|frame| {
        matches!(frame.rule, super::EffectCreatedRuleNode::NextDamage(_))
            && frame.end_effect == effects_read
            && frame.rider.is_none()
    }) && prevented_sentence_end(cursor).is_some()
}

/// Reads that sentence as the rider of the created prevention.
pub(in crate::oracle::canonical) fn recognize_created_prevention_rider(
    cursor: &mut OracleTokenCursor<'_>,
    frame: Option<&mut super::DelayedFrameNode>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<()> {
    cursor.enter("created-rule.prevention-rider");
    let (Some(frame), Some(end)) = (frame, prevented_sentence_end(cursor)) else {
        return Err(cursor.fail("the created prevention the sentence belongs to"));
    };
    let super::EffectCreatedRuleNode::NextDamage(shield) = &frame.rule else {
        return Err(cursor.fail("the created prevention the sentence belongs to"));
    };
    let gate = recognize_gate(cursor)?;
    let context = rider_context(&shield.event, None);
    let binding = cursor.event_numeric_binding();
    cursor.set_event_numeric_binding(Some(EventNumericBinding::DamageAmount));
    let program = cursor.bounded(end, |cursor| {
        recognize_effect_program_with_context(cursor, name_links, name_failure, &context)
    });
    cursor.set_event_numeric_binding(binding);
    frame.rider = Some(CreatedPreventionRider(std::sync::Arc::new(
        PreventionRiderNode {
            gate,
            program: program?,
            per_source: true,
        },
    )));
    Ok(())
}

#[cfg(test)]
#[path = "prevention_rider_tests.rs"]
mod tests;
