//! Typed composition over one immutable token stream. Each child returns its
//! own semantic node; the parent owns separators and complete consumption.
use super::super::{MachineResult, OracleTokenCursor};
use super::*;
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) struct SyntaxNode<T> {
    pub tokens: std::ops::Range<usize>,
    pub value: T,
}

/// A triggered ability body: one effect program, or printed modes chosen as
/// the trigger is put on the stack (CR 700.2b).
#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) enum TriggerBodyNode {
    Program(EffectProgramNode),
    Modal(EffectSequenceModalNode),
}

impl TriggerBodyNode {
    pub(in crate::oracle::canonical) fn action_count(&self) -> usize {
        match self {
            Self::Program(program) => program.action_count(),
            Self::Modal(modal) => modal.action_count(),
        }
    }
}

#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) struct TriggeredProgramNode {
    pub event: SyntaxNode<GenericTriggerEventNode>,
    pub guard: Option<SyntaxNode<SentenceConditionNode>>,
    pub program: SyntaxNode<TriggerBodyNode>,
    /// `This ability triggers only once [each turn].`
    pub limit: Option<TriggerLimitNode>,
}

pub(in crate::oracle::canonical) fn recognize_trigger_program_tail(
    cursor: &mut OracleTokenCursor<'_>,
    event: SyntaxNode<GenericTriggerEventNode>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    source_attachment: Option<AttachedObjectRole>,
) -> MachineResult<TriggeredProgramNode> {
    let start = cursor.position();
    // The guard is read before the effect program, so only the ability's own
    // source can be a referent: no declared target or observed object is
    // bound yet, and the shared condition atoms fail explicitly otherwise.
    let mut guard_context = trigger_guard_context(&event.value);
    guard_context.frame = event_frame(&event.value);
    guard_context.source_attachment = source_attachment;
    // The guard's references (`that creature's power`) resolve against the
    // same binding environment as the body's: the frame the event binds.
    let enclosing =
        cursor.replace_binding_environment(Some(std::sync::Arc::new(super::BindingEnvironment {
            frame: guard_context.frame.clone(),
            ..super::BindingEnvironment::default()
        })));
    let guard = recognize_trigger_guard(
        cursor,
        &SentenceConditionContext {
            name_links,
            name_failure,
            effects: &guard_context,
            card_target: None,
            card_focus: false,
            departed_targets: &[],
        },
    );
    cursor.replace_binding_environment(enclosing);
    let guard = guard?.map(|value| SyntaxNode {
        tokens: start..cursor.position(),
        value,
    });
    if guard.is_some() {
        cursor.enter("trigger.program.guard-separator");
        cursor.consume(",")?;
    }
    cursor.enter("trigger.program.body");
    // Ability source and observed object have separate roles. OR branches
    // select an event; they do not multiply objects within its occurrence.
    let mut context = trigger_guard_context(&event.value);
    if let Some(object) = event.value.observed_object() {
        context = context.with_observed_event_object(object);
    }
    // An intervening `if` whose subject is the source (`if this permanent
    // has a time counter on it, remove a time counter from it`) makes the
    // source the antecedent of the body's `it` when the event bound none.
    if context.source_anaphor_binding == super::SourceAnaphorBinding::Unproved
        && guard
            .as_ref()
            .is_some_and(|guard| guard_subject_is_source(&guard.value))
    {
        context = context.with_source_event_subject(LocalObjectReference::SourceSelf);
    }
    let mut context = triggered_body_context(context, source_attachment);
    context.frame = event_frame(&event.value);
    if context.frame.event_object.is_none() {
        context.frame.event_object = source_linked_slot(&event.value, source_attachment);
    }
    // An intervening `if` about one permanent (`if this permanent is an
    // enchantment`) makes it the body's lexical antecedent (`it becomes`).
    if let Some(SyntaxNode {
        value:
            BooleanConditionNode::Atom(ConditionAtom::ObjectSatisfies(ReferencedObjectConditionNode {
                object: ConditionObjectReference::Permanent(reference),
                ..
            })),
        ..
    }) = &guard
    {
        context.permanent_subject_scope = PermanentSubjectScope::Local(Some(*reference));
    }
    let start = cursor.position();
    // The event owns the `that many`/`that much` quantity; the body only reads it.
    cursor.set_event_numeric_binding(event.value.numeric_binding());
    // Modes are declared with the trigger's other choices (CR 700.2b); they
    // read the event's bindings, while their sentence frames stay those the
    // shared modal lowering owns.
    let modal_context = triggered_modal_body_context(trigger_guard_context(&event.value), &context);
    let value =
        match recognize_container_body(cursor, name_links, name_failure, &context, &modal_context)?
        {
            TriggerBodyNode::Modal(modal) => {
                return Ok(TriggeredProgramNode {
                    event,
                    guard,
                    program: SyntaxNode {
                        tokens: start..cursor.position(),
                        value: TriggerBodyNode::Modal(modal),
                    },
                    limit: None,
                });
            }
            TriggerBodyNode::Program(value) => value,
        };
    let program_end = cursor.position();
    let limit = recognize_optional_trigger_limit(cursor)?;
    // A reminder may follow the limit sentence; it still belongs to a token,
    // keyword action or granted keyword of the body and is validated by that
    // effect's typed reminder grammar, the same reader the activated
    // ability uses. A parenthetical no effect explains stays unread and
    // fails at completion.
    if limit.is_some() && cursor.peek() == Some("(") {
        match super::recognize_program_mechanic_reminder(cursor, value.inner_sequence()) {
            Some(reminder) => {
                reminder?;
            }
            // CR 207.2: a reminder no effect of the body types (the event's
            // mechanic, `(Targeting opponents ... is a crime.)`) has no
            // rules meaning; as after any complete sentence of the shared
            // sequence, one balanced parenthetical is skipped.
            None => skip_unclaimed_reminder(cursor)?,
        }
    }
    cursor.enter("trigger.program.complete");
    cursor.finish()?;
    Ok(TriggeredProgramNode {
        event,
        guard,
        program: SyntaxNode {
            tokens: start..program_end,
            value: TriggerBodyNode::Program(value),
        },
        limit,
    })
}

/// One balanced parenthetical (nested parentheses included) after the
/// trigger limit sentence: reminder text, which has no rules meaning (CR
/// 207.2). An unclosed parenthetical fails explicitly.
fn skip_unclaimed_reminder(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("trigger.program.reminder-text");
    // Only a reminder defining a term the ability already used (`... is a
    // crime.)` after `Whenever you commit a crime`) is read as reminder
    // text; any other parenthetical (`(Then each opponent loses 2 life.)`)
    // may carry instructions and stays unread.
    let start = cursor.position();
    let close = (0..)
        .map_while(|offset| cursor.peek_ahead(offset).map(|raw| (offset, raw)))
        .find(|(_, raw)| *raw == ")")
        .map(|(offset, _)| offset);
    let defines_used_term = close.is_some_and(|close| {
        close >= 5
            && cursor.peek_ahead(close - 1) == Some(".")
            && cursor
                .peek_ahead(close - 4)
                .is_some_and(|raw| raw.eq_ignore_ascii_case("is"))
            && cursor
                .peek_ahead(close - 3)
                .is_some_and(|raw| raw.eq_ignore_ascii_case("a") || raw.eq_ignore_ascii_case("an"))
            && cursor.peek_ahead(close - 2).is_some_and(|term| {
                cursor
                    .token_slice(0, start)
                    .iter()
                    .any(|token| token.raw.eq_ignore_ascii_case(term))
            })
    });
    cursor.require(
        defines_used_term,
        "reminder text defining a term the ability used (`... is a crime.`)",
    )?;
    cursor.consume("(")?;
    let mut depth = 1usize;
    while depth > 0 {
        match cursor.peek() {
            None => return Err(cursor.fail("a closing parenthesis for the reminder text")),
            Some("(") => depth += 1,
            Some(")") => depth -= 1,
            Some(_) => {}
        }
        cursor.advance_to(cursor.position() + 1)?;
    }
    Ok(())
}

/// The context every triggered ability's program body is read with: the
/// parent's source and event bindings, the spell-or-battlefield zone-change
/// domains, sentence conditionals and `unless` frames lowered by the shared
/// sequence, and `This ability triggers only ...` owned by the trigger.
/// Saga chapters (CR 715.2b) and event triggers share it.
pub(in crate::oracle::canonical) fn triggered_body_context(
    context: EffectRecognitionContext,
    source_attachment: Option<AttachedObjectRole>,
) -> EffectRecognitionContext {
    let mut context = context
        .with_zone_change_domains(ZoneChangeDomains::SpellOrBattlefield)
        .with_sentence_conditionals()
        .with_unless_frames();
    context.ability_restriction_owner = AbilityRestrictionOwner::Triggered;
    context.source_attachment = source_attachment;
    context
}

/// The context printed modes are read with: the trigger's own source and
/// event bindings (`base`) plus the observed object, attachment and frame of
/// its program context. Sentence frames inside a mode belong to the shared
/// modal lowering, so the program-only settings are not copied. Event
/// triggers and Saga chapters share it.
pub(in crate::oracle::canonical) fn triggered_modal_body_context(
    mut base: EffectRecognitionContext,
    program: &EffectRecognitionContext,
) -> EffectRecognitionContext {
    base.observed_event_object = program.observed_event_object;
    base.source_attachment = program.source_attachment;
    base.frame = program.frame.clone();
    base
}

/// Events whose occurrence names exactly one player that the runtime records
/// as the triggering player: the player dealt combat damage, or the player
/// whose turn step began when the step owner is not fixed to the controller.
fn event_names_player(event: &GenericTriggerEventNode) -> bool {
    // A union names the player only when each of its occurrences does
    // (CR 603.2): `this creature or equipped creature deals combat damage
    // to a player`.
    if let GenericTriggerEventNode::Compound(members) = event {
        return !members.is_empty() && members.iter().all(event_names_player);
    }
    matches!(
        event,
        GenericTriggerEventNode::Local(
            LocalTriggerEventNode::CombatDamageToPlayer { .. }
                | LocalTriggerEventNode::AttachedObjectEvent {
                    action: AttachedObjectEventAction::DealCombatDamageToPlayer,
                    ..
                }
        )
    ) || matches!(
        event,
        GenericTriggerEventNode::Step(StepEventNode { player, .. })
            if *player != StepPlayerScope::AbilityController
    ) || matches!(
        event,
        GenericTriggerEventNode::Local(LocalTriggerEventNode::PlayerEvent {
            actions,
            one_or_more: false,
            ..
        }) if actions.iter().all(|action| action.records_acting_player())
    ) || matches!(
        event,
        // `a creature you control deals combat damage to a player`: each
        // damage record names the damaged player (CR 510.2).
        GenericTriggerEventNode::Object(ObjectEventNode {
            verb: ObjectEventVerb::DealCombatDamageToPlayer,
            subject,
            ..
        }) if subject.multiplicity == EventMultiplicity::PerObject
    ) || matches!(
        event,
        // `one or more creatures you control deal combat damage to a
        // player`: the batch is grouped per damaged player, whom its record
        // binds (CR 510.2, 603.2c).
        GenericTriggerEventNode::Object(ObjectEventNode {
            verb: ObjectEventVerb::DealCombatDamageToPlayer,
            subject,
            attacked,
            ..
        }) if matches!(subject.multiplicity, EventMultiplicity::PerEvent { .. })
            && attacked.is_empty()
    ) || matches!(
        event,
        // `Whenever a creature attacks one of your opponents`: the attack
        // record of one attacker binds the player it attacks (CR 506.2,
        // 508.1), the player the event wrote.
        GenericTriggerEventNode::Object(ObjectEventNode {
            verb: ObjectEventVerb::Attack,
            subject,
            attacked,
            ..
        }) if subject.multiplicity == EventMultiplicity::PerObject
            && matches!(attacked.as_slice(), [super::AttackedRecipientNode::Player(_)])
    ) || matches!(
        event,
        // `one or more creatures you control attack a player`: one event per
        // attacked player, which the record binds (CR 508.1, 603.2c).
        GenericTriggerEventNode::Object(ObjectEventNode {
            verb: ObjectEventVerb::Attack,
            subject,
            attacked,
            ..
        }) if matches!(subject.multiplicity, EventMultiplicity::PerEvent { .. })
            && matches!(attacked.as_slice(), [super::AttackedRecipientNode::Player(_)])
    ) || event_damage_complement(event).is_some_and(|complement| {
        // A damaged `you` is never `that player` (`a source an opponent
        // controls deals damage to you, that player sacrifices ...` names
        // the source's controller, which no record binds here).
        matches!(
            complement.recipient,
            Some(DamageRecipient::Player(actor)) if actor != super::EventActorScope::Controller
        )
    })
        // The drawing player (CR 121.1) and the caster of a cast spell (CR
        // 601.2): both records bind the triggering player. A copied spell has
        // no caster and the source spell's caster is its controller.
        || matches!(
            event,
            GenericTriggerEventNode::Local(
                LocalTriggerEventNode::CardDrawn { .. }
                    | LocalTriggerEventNode::PlayerOrdinalCardDrawn { .. }
            )
        )
        || matches!(
            event,
            GenericTriggerEventNode::SpellCast(node) if !node.also_copy && !node.source_spell
        )
        // `becomes the target of a spell or ability an opponent controls`:
        // the record binds the controller of the targeting object, the
        // player the event wrote (CR 115.1).
        || event_names_targeting_player(event)
}

/// A targeting event whose spell-or-ability selector writes its controller.
fn event_names_targeting_player(event: &GenericTriggerEventNode) -> bool {
    match event {
        GenericTriggerEventNode::BecameTarget(node) => node.targeting_stack.controller.is_some(),
        GenericTriggerEventNode::SourceEvent(node) => {
            node.verbs == [super::SourceEventVerb::BecameTarget]
                && node.modifiers.iter().any(|modifier| {
                    matches!(
                        modifier,
                        super::SourceEventModifier::TargetingStack(selector)
                            if selector.controller.is_some()
                    )
                })
        }
        _ => false,
    }
}

/// The dealt-damage complement of a source, attached or object damage event.
fn event_damage_complement(event: &GenericTriggerEventNode) -> Option<&DamageDealtComplement> {
    match event {
        GenericTriggerEventNode::Local(LocalTriggerEventNode::DamageDealt {
            complement, ..
        }) => Some(complement),
        GenericTriggerEventNode::Object(ObjectEventNode {
            verb: ObjectEventVerb::DealDamage,
            damage,
            ..
        }) => damage.as_ref(),
        _ => None,
    }
}

/// Attack events by the source or its attached creature: the runtime records
/// the attacked player (or planeswalker controller) as the triggering player.
/// The event is an attack declaration (CR 508.1): an object attack (of any
/// multiplicity, `a player attacks` included) or the source's own attack.
fn event_declares_attack(event: &GenericTriggerEventNode) -> bool {
    event_names_defending_player(event)
        || matches!(
            event,
            GenericTriggerEventNode::Object(super::ObjectEventNode {
                verb: super::ObjectEventVerb::Attack,
                ..
            })
        )
}

fn event_names_defending_player(event: &GenericTriggerEventNode) -> bool {
    matches!(
        event,
        GenericTriggerEventNode::Local(
            LocalTriggerEventNode::SourceAttacked { .. }
                | LocalTriggerEventNode::AttachedObjectEvent {
                    action: AttachedObjectEventAction::Attack,
                    ..
                }
        )
    ) || matches!(
        // A modified attack of the source (`attacks alone`, `attacks and
        // isn't blocked`): the generic attack and unblocked patterns record
        // the defending player too.
        // A blocked attacker has the defending player its attack recorded
        // (CR 506.2, 509.1h); the block record binds that player too.
        event,
        GenericTriggerEventNode::SourceEvent(node)
            if node.verbs == [super::SourceEventVerb::Attacked]
                || node.verbs == [super::SourceEventVerb::BecameBlocked]
    ) || matches!(
        // One attacking or blocked creature: the generic attack and block
        // patterns bind the player it attacks.
        event,
        GenericTriggerEventNode::Object(super::ObjectEventNode {
            verb: super::ObjectEventVerb::Attack | super::ObjectEventVerb::BecomeBlocked,
            subject,
            ..
        }) if subject.multiplicity == super::EventMultiplicity::PerObject
    )
}

/// The public zone a battlefield departure put the event's object into: a
/// death puts it into its owner's graveyard (CR 700.4). A departure to an
/// unwritten zone, or from another zone, binds no card.
pub(in crate::oracle::canonical) fn event_card_zone(
    event: &GenericTriggerEventNode,
) -> Option<CardZoneName> {
    match event {
        // An occurrence with its event-time condition moves what its event
        // moves.
        GenericTriggerEventNode::Conditioned { event, .. } => return event_card_zone(event),
        // `dies or is put into exile` (CR 603.2): each occurrence of the
        // union put its object into a public zone, where the card it became
        // is found while it stays that object (CR 400.7, 603.10a). The
        // record of each occurrence keeps the zone it actually reached
        // (`triggeringCardZone`), so the frame binds a card only when every
        // member binds one; the zone of the first member is the frame's.
        GenericTriggerEventNode::Compound(members) => {
            let zones = members
                .iter()
                .map(event_card_zone)
                .collect::<Option<Vec<_>>>()?;
            return zones.first().copied();
        }
        _ => {}
    }
    // A token that left the battlefield ceases to exist (CR 111.7, 704.5d):
    // an event whose every object is a token puts no card anywhere.
    if event_objects_are_tokens(event) {
        return None;
    }
    if let GenericTriggerEventNode::SourceEvent(node) = event {
        return match node.verbs.as_slice() {
            [
                super::SourceEventVerb::Died
                | super::SourceEventVerb::PutIntoGraveyardFromBattlefield
                | super::SourceEventVerb::PutIntoOwnGraveyardFromBattlefield,
            ] => Some(CardZoneName::Graveyard),
            [super::SourceEventVerb::PutIntoExileFromBattlefield] => Some(CardZoneName::Exile),
            _ => None,
        };
    }
    // `one or more cards are put into your graveyard from your library`:
    // the cards the event put there, read where they are (CR 400.7).
    if let GenericTriggerEventNode::Object(ObjectEventNode {
        verb: ObjectEventVerb::PutIntoGraveyard(..),
        ..
    }) = event
    {
        return Some(CardZoneName::Graveyard);
    }
    // `whenever you discard a card`: one record per discarded card, which
    // a discard puts into its owner's graveyard (CR 701.9a). The runtime
    // binds it only while it is the card the discard put there (CR 400.7);
    // a madness discard into exile (CR 702.35a) is found in exile instead.
    if let GenericTriggerEventNode::Local(LocalTriggerEventNode::PlayerEvent {
        actions,
        one_or_more: false,
        ..
    }) = event
        && actions.as_slice() == [super::PlayerEventAction::DiscardCard]
    {
        return Some(CardZoneName::Graveyard);
    }
    // `when enchanted artifact is put into a graveyard|exile`: the card the
    // attached permanent became in that zone (CR 400.7, 603.10a).
    if let GenericTriggerEventNode::Local(LocalTriggerEventNode::AttachedObjectDeparture {
        destination: Some(destination),
        ..
    }) = event
    {
        return match *destination {
            "graveyard" => Some(CardZoneName::Graveyard),
            "exile" => Some(CardZoneName::Exile),
            _ => None,
        };
    }
    // `whenever you sacrifice another creature`: one record per sacrificed
    // permanent of a query, which a sacrifice puts into its owner's
    // graveyard (CR 701.21a). The runtime binds the card where the record
    // found it, while it is that object (CR 400.7). A sacrifice of the
    // source alone keeps the source as its pronoun antecedent.
    if let GenericTriggerEventNode::Sacrificed(node) = event {
        return (!node.one_or_more && node.object.is_some()).then_some(CardZoneName::Graveyard);
    }
    // `a creature an opponent controls is put into exile`: the card the
    // departed permanent became in exile (CR 400.7).
    if let GenericTriggerEventNode::Object(
        node @ ObjectEventNode {
            verb: ObjectEventVerb::PutIntoExile(_),
            subject,
            ..
        },
    ) = event
    {
        return (node.arrival_departs_battlefield()
            && subject.multiplicity == EventMultiplicity::PerObject)
            .then_some(CardZoneName::Exile);
    }
    let died = match event {
        GenericTriggerEventNode::SourceTransition(node) => {
            node.event == SourceTriggerEventKind::Died && !node.is_union()
        }
        GenericTriggerEventNode::PermanentTransition {
            kind: PermanentTransitionKind::Died,
            union_kind: None,
            ..
        } => true,
        GenericTriggerEventNode::Object(ObjectEventNode {
            subject,
            verb: ObjectEventVerb::Die | ObjectEventVerb::PutIntoGraveyardFromBattlefield,
            ..
        }) => subject.multiplicity == EventMultiplicity::PerObject,
        GenericTriggerEventNode::Local(LocalTriggerEventNode::AttachedObjectEvent {
            action: AttachedObjectEventAction::Die,
            ..
        }) => true,
        _ => false,
    };
    died.then_some(CardZoneName::Graveyard)
}

/// Whether every object a departure event observes is a token by its own
/// predicate (`a creature token you control dies`): such an object ceases to
/// exist once it left the battlefield (CR 111.7, 704.5d), so the event has
/// no card for `that card` to name.
fn event_objects_are_tokens(event: &GenericTriggerEventNode) -> bool {
    match event {
        GenericTriggerEventNode::PermanentTransition { subjects, .. } => {
            !subjects.alternatives.is_empty()
                && subjects.alternatives.iter().all(|branch| {
                    matches!(
                        branch,
                        PermanentDiedEventBranchNode::Filtered { predicate, .. }
                            if predicate_requires_token(predicate)
                    )
                })
        }
        GenericTriggerEventNode::Object(ObjectEventNode { subject, .. }) => {
            predicate_requires_token(&subject.query.predicate)
        }
        _ => false,
    }
}

/// The predicate admits only tokens: `token`, or a conjunction with it, or
/// a union whose every branch does.
fn predicate_requires_token(predicate: &ObjectPredicate) -> bool {
    match predicate {
        ObjectPredicate::IsToken => true,
        ObjectPredicate::Intersection(operands) => operands.iter().any(predicate_requires_token),
        ObjectPredicate::Union(operands) => {
            !operands.is_empty() && operands.iter().all(predicate_requires_token)
        }
        _ => false,
    }
}

/// The object the event record binds, with the predicate the event wrote for
/// it. The entering permanent keeps its observed reference; every other
/// record binds its object as the triggering permanent: the damaged
/// permanent of a damage event, else the damage source (CR 120.1), the
/// attacker (CR 508.1), the dying permanent (CR 700.4).
fn event_object_slot(event: &GenericTriggerEventNode) -> Option<EventObjectSlot> {
    let permanent = |predicate: ObjectPredicate, subject: bool, departed: bool| {
        Some(EventObjectSlot {
            reference: PermanentEffectReference::Observed(TypedObservedEventObject::EventPermanent),
            predicate,
            subject,
            departed,
            controller: None,
        })
    };
    let creature = || ObjectPredicate::CardType(ObjectCardType::Creature);
    match event {
        GenericTriggerEventNode::PermanentTransition {
            kind,
            subjects,
            union_kind: None,
            ..
        } => {
            let predicates = subjects
                .alternatives
                .iter()
                .map(|branch| match branch {
                    PermanentDiedEventBranchNode::Filtered { predicate, .. } => {
                        Some(predicate.clone())
                    }
                    // `this creature or another creature you control`: the
                    // source as written, when its surface names a nominal,
                    // with the subtype a contrasted `another SUBTYPE`
                    // presupposes (`Hammer of Nazahn or another Equipment`).
                    PermanentDiedEventBranchNode::Source(_) => {
                        let nominal = subjects
                            .source_nominal
                            .map(|nominal| nominal.as_predicate());
                        let subtype = super::presupposed_source_subtype(&subjects.alternatives)
                            .map(ObjectPredicate::Subtype);
                        match (nominal, subtype) {
                            (Some(nominal), Some(subtype)) => {
                                Some(ObjectPredicate::Intersection(vec![nominal, subtype]))
                            }
                            (nominal, subtype) => nominal.or(subtype),
                        }
                    }
                })
                .collect::<Option<Vec<_>>>()?;
            let predicate = union_predicate(predicates)?;
            Some(EventObjectSlot {
                reference: PermanentEffectReference::Observed(match kind {
                    PermanentTransitionKind::Entered => TypedObservedEventObject::EnteringPermanent,
                    PermanentTransitionKind::Died => TypedObservedEventObject::EventPermanent,
                }),
                predicate,
                subject: true,
                departed: *kind == PermanentTransitionKind::Died,
                controller: shared_branch_controller(subjects),
            })
        }
        GenericTriggerEventNode::Object(
            node @ ObjectEventNode {
                subject,
                verb,
                damage,
                ..
            },
        ) if subject.multiplicity == EventMultiplicity::PerObject => {
            let node_departs = node.arrival_departs_battlefield();
            // The event's subject keeps the controller relation it was
            // written with (`a creature an opponent controls`).
            let subject_slot = |departed: bool| {
                permanent(subject.query.predicate.clone(), true, departed).map(|mut slot| {
                    slot.controller = subject.query.controller;
                    slot
                })
            };
            match verb {
                // A departed permanent, read as it last existed on the
                // battlefield (CR 603.10a).
                ObjectEventVerb::Die
                | ObjectEventVerb::PutIntoGraveyardFromBattlefield
                | ObjectEventVerb::LeaveBattlefield => subject_slot(true),
                // A permanent put into a graveyard or exile, read by the
                // departure observers (`arrival_departs_battlefield`).
                ObjectEventVerb::PutIntoGraveyard(..) | ObjectEventVerb::PutIntoExile(_)
                    if node_departs =>
                {
                    subject_slot(true)
                }
                // A blocker is the block record's object (CR 509.1a).
                ObjectEventVerb::Attack
                | ObjectEventVerb::Block
                | ObjectEventVerb::BecomeBlocked
                | ObjectEventVerb::BeDealtDamage(_)
                | ObjectEventVerb::DealCombatDamageToPlayer
                // The permanent turned face up (CR 708.8).
                | ObjectEventVerb::TurnedFaceUp
                // The permanent that became tapped or untapped (CR 701.26),
                // was tapped for mana (CR 106.11a) or performed a keyword
                // action (CR 701.44, 701.50).
                | ObjectEventVerb::BecomeTapped
                | ObjectEventVerb::BecomeUntapped
                | ObjectEventVerb::TappedForMana
                | ObjectEventVerb::PerformedKeywordAction(_) => subject_slot(false),
                ObjectEventVerb::DealDamage => match damage.as_ref()?.recipient.as_ref()? {
                    DamageRecipient::Permanent(recipient) => {
                        permanent(recipient.predicate.clone(), false, false)
                    }
                    // The damaged source is the ability's own object, named
                    // as such: `that creature` is the dealing permanent, as
                    // it is when a player is damaged (CR 120.1, 608.2c).
                    DamageRecipient::Player(_)
                    | DamageRecipient::PlayerBatch(_)
                    | DamageRecipient::Source(_) => subject_slot(false),
                    // A batch of damaged permanents names no one object.
                    DamageRecipient::PermanentBatch(_) => None,
                },
                _ => None,
            }
        }
        // `a creature an opponent controls becomes the target of ...`: the
        // targeted permanent the record binds (CR 115.1). A spell branch has
        // no permanent to name.
        GenericTriggerEventNode::BecameTarget(node) if node.players.is_empty() => {
            let predicates = node
                .objects
                .iter()
                .map(|object| {
                    (object.domain == super::TargetedObjectDomain::Permanent)
                        .then(|| object.predicate.clone())
                })
                .collect::<Option<Vec<_>>>()?;
            let controller = node.objects.first()?.controller;
            Some(EventObjectSlot {
                reference: PermanentEffectReference::Observed(
                    TypedObservedEventObject::EventPermanent,
                ),
                predicate: union_predicate(predicates)?,
                subject: true,
                departed: false,
                controller: node
                    .objects
                    .iter()
                    .all(|object| object.controller == controller)
                    .then_some(controller)
                    .flatten(),
            })
        }
        // An occurrence with its event-time condition binds what its event
        // binds; a trigger condition list binds an object only when every
        // member binds the same one in the same role (CR 603.2).
        GenericTriggerEventNode::Conditioned { event, .. } => event_object_slot(event),
        GenericTriggerEventNode::Compound(members) => shared_member_slot(members),
        // The permanent the source is attached to as the event's subject
        // (`whenever enchanted land becomes tapped`, `enchanted creature is
        // dealt damage`, `equipped creature deals damage`): the attached
        // reference, live while it is on the battlefield. A death keeps the
        // observed record of the dying permanent its parent binds.
        // `enchanted land becomes tapped`: the attached object with the
        // nominal the event wrote for it.
        GenericTriggerEventNode::Local(LocalTriggerEventNode::AttachedObjectEvent {
            role,
            action:
                AttachedObjectEventAction::BecomeTapped
                | AttachedObjectEventAction::BecomeBlocked
                | AttachedObjectEventAction::TappedForMana,
            nominal,
            ..
        }) => Some(EventObjectSlot {
            predicate: nominal.as_predicate(),
            ..attached_event_subject(*role)?
        }),
        // Blocks, targeting and damage of an attached object are read only
        // for an attached creature (`enchanted creature blocks`).
        GenericTriggerEventNode::Local(
            LocalTriggerEventNode::AttachedObjectBlock { role, .. }
            | LocalTriggerEventNode::AttachedObjectTargeted { role, .. }
            | LocalTriggerEventNode::AttachedObjectDealtDamage { role, .. },
        ) => attached_creature_subject(*role),
        GenericTriggerEventNode::Local(LocalTriggerEventNode::DamageDealt {
            subject: DamageDealer::Attached(role),
            complement,
        }) if !matches!(complement.recipient, Some(DamageRecipient::Permanent(_))) => {
            attached_creature_subject(*role)
        }
        GenericTriggerEventNode::Local(LocalTriggerEventNode::DamageDealt {
            complement, ..
        }) => match complement.recipient.as_ref()? {
            DamageRecipient::Permanent(recipient) => {
                permanent(recipient.predicate.clone(), false, false)
            }
            DamageRecipient::Player(_)
            | DamageRecipient::PlayerBatch(_)
            | DamageRecipient::PermanentBatch(_)
            | DamageRecipient::Source(_) => None,
        },
        // `the upkeep of enchanted creature's controller`: the event names the
        // permanent the source enchants with that nominal (CR 303.4).
        GenericTriggerEventNode::Step(StepEventNode {
            player: StepPlayerScope::AttachedPermanentController(nominal),
            ..
        }) => Some(EventObjectSlot {
            reference: PermanentEffectReference::Attached(AttachedObjectRole::Enchanted),
            predicate: nominal.as_predicate(),
            subject: false,
            departed: false,
            controller: None,
        }),
        GenericTriggerEventNode::Local(LocalTriggerEventNode::AttachedObjectEvent {
            action:
                AttachedObjectEventAction::Attack | AttachedObjectEventAction::DealCombatDamageToPlayer,
            ..
        }) => permanent(creature(), true, false),
        // `When enchanted creature dies`: the dying permanent the source was
        // attached to, read by its last known information (CR 603.10a).
        GenericTriggerEventNode::Local(LocalTriggerEventNode::AttachedObjectEvent {
            action: AttachedObjectEventAction::Die,
            ..
        }) => permanent(creature(), true, true),
        // `When enchanted creature leaves the battlefield`: the departed
        // permanent the source was attached to, the same zone-change record
        // a death binds, read by its last known information (CR 603.10a,
        // 608.2h).
        GenericTriggerEventNode::Local(LocalTriggerEventNode::AttachedObjectDeparture {
            role,
            ..
        }) => permanent(attached_nominal(*role), true, true),
        // `a player taps a land for mana`: the tapped permanent the mana
        // ability record binds (CR 106.11a, 605.1b), named with its nominal
        // (`that land`); the player is the event's subject, not the land.
        GenericTriggerEventNode::Local(LocalTriggerEventNode::PlayerEvent {
            actions,
            one_or_more: false,
            permanent: Some(tapped),
            ..
        }) if matches!(actions.as_slice(), [PlayerEventAction::TapForMana]) => {
            permanent(tapped.query.predicate.clone(), false, false)
        }
        // `this Equipment becomes attached to a creature` / `becomes
        // unattached from a permanent`: the permanent the attachment record
        // binds, named with its nominal (`that creature`, CR 701.3).
        GenericTriggerEventNode::SourceEvent(node) => {
            node.modifiers.iter().find_map(|modifier| match modifier {
                super::SourceEventModifier::AttachmentHost(host) => {
                    permanent(host.query.predicate.clone(), false, false)
                }
                _ => None,
            })
        }
        _ => None,
    }
}

/// One predicate for the alternatives an event wrote for its object.
fn union_predicate(mut predicates: Vec<ObjectPredicate>) -> Option<ObjectPredicate> {
    predicates.dedup();
    match predicates.len() {
        0 => None,
        1 => predicates.pop(),
        _ => Some(ObjectPredicate::Union(predicates)),
    }
}

/// The object every member of a trigger condition list binds, when each
/// member binds the same reference as its subject or as its non-subject
/// alike and with the same departure: its predicate is the union of the
/// members' (`deals damage to a creature or planeswalker` names the damaged
/// permanent either way). Members that bind different objects (the damage
/// source for a player recipient, the damaged permanent otherwise) bind none.
fn shared_member_slot(members: &[GenericTriggerEventNode]) -> Option<EventObjectSlot> {
    let slots = members
        .iter()
        .map(|member| {
            event_object_slot(member).or_else(|| source_member_event_slot(member, members))
        })
        .collect::<Option<Vec<_>>>()?;
    let first = slots.first()?;
    if !slots.iter().all(|slot| {
        slot.reference == first.reference
            && slot.subject == first.subject
            && slot.departed == first.departed
    }) {
        return None;
    }
    Some(EventObjectSlot {
        reference: first.reference,
        predicate: union_predicate(slots.iter().map(|slot| slot.predicate.clone()).collect())?,
        subject: first.subject,
        departed: first.departed,
        controller: slots
            .iter()
            .all(|slot| slot.controller == first.controller)
            .then_some(first.controller)
            .flatten(),
    })
}

/// `When this Aura leaves the battlefield, ... that creature`: the permanent
/// the Aura's other ability linked to it (CR 607.2a). Only an Aura links a
/// permanent (`attach this Aura to it`); the source has left, so the link is
/// read by its card instance (CR 603.10a). The leaving source itself is the
/// event's own subject, never `that creature`.
fn source_linked_slot(
    event: &GenericTriggerEventNode,
    source_attachment: Option<AttachedObjectRole>,
) -> Option<EventObjectSlot> {
    let GenericTriggerEventNode::SourceEvent(node) = event else {
        return None;
    };
    (source_attachment == Some(AttachedObjectRole::Enchanted)
        && node.modifiers.is_empty()
        && matches!(
            node.verbs.as_slice(),
            [super::SourceEventVerb::LeftBattlefield]
        ))
    .then(|| EventObjectSlot {
        reference: PermanentEffectReference::Observed(
            TypedObservedEventObject::SourceLinkedPermanent,
        ),
        predicate: ObjectPredicate::ObjectKind(ObjectKind::Permanent),
        subject: false,
        departed: false,
        controller: None,
    })
}

/// What the attachment guarantees about the attached permanent: an
/// Equipment equips only a creature (CR 301.5); an Aura's attached object is
/// a permanent of the kind its enchant ability names, unknown here.
fn attached_nominal(role: AttachedObjectRole) -> ObjectPredicate {
    match role {
        AttachedObjectRole::Equipped => ObjectPredicate::CardType(ObjectCardType::Creature),
        AttachedObjectRole::Enchanted => ObjectPredicate::ObjectKind(ObjectKind::Permanent),
    }
}

/// The attached creature the event wrote as its subject.
fn attached_creature_subject(role: AttachedObjectRole) -> Option<EventObjectSlot> {
    Some(EventObjectSlot {
        predicate: ObjectPredicate::CardType(ObjectCardType::Creature),
        ..attached_event_subject(role)?
    })
}

/// The attached permanent as the grammatical subject of the event.
fn attached_event_subject(role: AttachedObjectRole) -> Option<EventObjectSlot> {
    Some(EventObjectSlot {
        reference: PermanentEffectReference::Attached(role),
        predicate: attached_nominal(role),
        subject: true,
        departed: false,
        controller: None,
    })
}

/// The controller relation every branch of a transition event writes for
/// its object (`a creature an opponent controls dies`), when they share one.
fn shared_branch_controller(subjects: &PermanentDiedEventNode) -> Option<ObjectControllerScope> {
    let mut controllers = subjects.alternatives.iter().map(|branch| match branch {
        PermanentDiedEventBranchNode::Filtered { controller, .. } => *controller,
        PermanentDiedEventBranchNode::Source(_) => None,
    });
    let first = controllers.next()??;
    controllers
        .all(|controller| controller == Some(first))
        .then_some(first)
}

/// A source block event whose every branch has a counterpart (`blocks or
/// becomes blocked by a creature`): the runtime binds the other combatant.
fn event_names_combat_counterpart(event: &GenericTriggerEventNode) -> bool {
    let GenericTriggerEventNode::SourceEvent(node) = event else {
        return false;
    };
    !node.verbs.is_empty()
        && node.verbs.iter().all(|verb| {
            node.modifiers.iter().any(|modifier| {
                matches!(modifier, super::SourceEventModifier::Counterpart(counterpart) if counterpart.verb == *verb)
            })
        })
}

/// The named actions whose union the ability controller performs in this
/// event, or nothing when the event is not such a union.
fn controller_named_actions(event: &GenericTriggerEventNode) -> Vec<&'static str> {
    let GenericTriggerEventNode::Local(super::LocalTriggerEventNode::PlayerEvent {
        actor: super::EventActorScope::Controller,
        actions,
        ..
    }) = event
    else {
        return Vec::new();
    };
    actions
        .iter()
        .map(|action| match action {
            super::PlayerEventAction::NamedAction(id) => Some(*id),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default()
}

/// The references the triggering event binds (`that player`, `defending
/// player`, the other combatant, the event object, its card, its spell).
pub(in crate::oracle::canonical) fn event_frame(
    event: &GenericTriggerEventNode,
) -> super::FrameBindings {
    super::FrameBindings {
        event_player: event_names_player(event),
        defending_player: event_names_defending_player(event),
        defending_player_written: false,
        attack_event: event_declares_attack(event),
        combat_counterpart: event_names_combat_counterpart(event),
        combat_counterpart_role: super::counterpart_combat_role(event),
        combat_counterpart_predicate: super::counterpart_predicate(event),
        event_object: event_object_slot(event),
        event_card: event_card_zone(event),
        event_named_actions: controller_named_actions(event),
        combat_defending_player: false,
        attacked_player_amount: false,
        inherited_moved_selector: None,
        inherited_created_tokens: None,
        inherited_step_targets: Vec::new(),
        replacing_instead_at: None,
        cost_chosen_amount: None,
        prior_step_result: None,
        prior_step_target: None,
        attachment_host: None,
        cost_paid_object: None,
        prior_step_amount: false,
        member_step_amount: false,
        // A cast record binds its spell; a copy has no cast record.
        event_spell: matches!(
            event,
            GenericTriggerEventNode::SpellCast(node) if !node.also_copy && !node.source_spell
        ),
        event_spell_predicate: match event {
            GenericTriggerEventNode::SpellCast(node) if !node.also_copy && !node.source_spell => {
                Some(node.query.predicate.clone())
            }
            _ => None,
        },
        // A cast-or-copy record keeps the spell's mana value (CR 707.10).
        event_spell_copy: matches!(
            event,
            GenericTriggerEventNode::SpellCast(node) if node.also_copy && !node.source_spell
        ),
        source_spell_cast: matches!(
            event,
            GenericTriggerEventNode::SpellCast(node) if node.source_spell
        ),
        targeting_stack: event_records_targeting_stack(event),
        // The objects a batch event records (`those creatures`, CR 603.2c).
        event_objects: super::event_object_set(event),
        damage_source: event_records_damage_source(event),
        prevented_damage: false,
        // Only an outcome body names the performer of its producer.
        prior_step_performer: None,
        damage_source_other_player: event_damage_source_names_other_player(event),
        graveyard_holder: event_names_graveyard_holder(event),
    }
}

/// `a card is put into an opponent's graveyard`, `a nontoken permanent is
/// put into a player's graveyard from the battlefield` (CR 400.3, 404.1):
/// one object per occurrence, put into a graveyard the event did not write
/// as the controller's own. Its owner is the player `that player` names
/// (`FrameBindings::graveyard_holder`).
fn event_names_graveyard_holder(event: &GenericTriggerEventNode) -> bool {
    match event {
        GenericTriggerEventNode::Conditioned { event, .. } => event_names_graveyard_holder(event),
        GenericTriggerEventNode::Object(ObjectEventNode { subject, verb, .. }) => {
            subject.multiplicity == EventMultiplicity::PerObject
                && matches!(
                    verb,
                    ObjectEventVerb::PutIntoGraveyardFromBattlefield
                        | ObjectEventVerb::PutIntoGraveyard(
                            GraveyardOwner::Any | GraveyardOwner::Opponent,
                            _
                        )
                )
        }
        _ => false,
    }
}

/// `a source an opponent controls deals damage to ...`, `a source you don't
/// control ...` (CR 109.4, 120.1): the damage source event wrote a
/// controller relation naming a player other than the ability's
/// controller, the player `that player` names (`performer.rs`).
fn event_damage_source_names_other_player(event: &GenericTriggerEventNode) -> bool {
    match event {
        GenericTriggerEventNode::Local(LocalTriggerEventNode::DamageDealt {
            subject: DamageDealer::Sources(subject),
            ..
        }) => matches!(
            subject.controller,
            Some(
                super::ObjectControllerScope::NotAbilityController
                    | super::ObjectControllerScope::OpponentOfAbilityController
            )
        ),
        GenericTriggerEventNode::Conditioned { event, .. } => {
            event_damage_source_names_other_player(event)
        }
        _ => false,
    }
}

/// An object damage event (`Whenever a source deals damage to this
/// creature`, `a source an opponent controls deals damage to you`): each
/// record is one source's damage (CR 120.1, 603.2) and keeps that source's
/// controller as it dealt the damage. A condition keeps its event's record.
fn event_records_damage_source(event: &GenericTriggerEventNode) -> bool {
    match event {
        GenericTriggerEventNode::Object(ObjectEventNode {
            verb: ObjectEventVerb::DealDamage,
            subject,
            damage: Some(complement),
            ..
        }) => {
            subject.multiplicity == EventMultiplicity::PerObject
                && complement
                    .amount
                    .as_ref()
                    .is_none_or(|bound| !bound.recipient_total)
        }
        // `a source [CONTROLLER] deals damage to ...` (`damage_event.rs`):
        // the source subject of the shared damage-source reader, one record
        // per source unless the event bounds a recipient's total.
        GenericTriggerEventNode::Local(LocalTriggerEventNode::DamageDealt {
            subject: DamageDealer::Sources(_),
            complement,
        }) => complement
            .amount
            .as_ref()
            .is_none_or(|bound| !bound.recipient_total),
        GenericTriggerEventNode::Conditioned { event, .. } => event_records_damage_source(event),
        _ => false,
    }
}

/// A targeting event (CR 115.1): its record binds the targeting stack
/// object and its controller, whether or not the selector writes one.
fn event_records_targeting_stack(event: &GenericTriggerEventNode) -> bool {
    match event {
        GenericTriggerEventNode::BecameTarget(_)
        | GenericTriggerEventNode::Local(LocalTriggerEventNode::AttachedObjectTargeted {
            ..
        }) => true,
        GenericTriggerEventNode::SourceEvent(node) => {
            node.verbs == [super::SourceEventVerb::BecameTarget]
        }
        _ => false,
    }
}

/// True when every atom of an intervening `if` is about the ability's own
/// source permanent.
fn guard_subject_is_source(guard: &SentenceConditionNode) -> bool {
    match guard {
        super::BooleanConditionNode::Atom(super::ConditionAtom::ObjectSatisfies(node)) => {
            node.object
                == super::ConditionObjectReference::Permanent(
                    super::PermanentEffectReference::Source(LocalObjectReference::SourceSelf),
                )
        }
        // `if this card is in your graveyard` (CR 113.6k): the source card,
        // wherever the ability functions, is the subject.
        super::BooleanConditionNode::Atom(super::ConditionAtom::ObjectZone(node)) => {
            !node.negated
                && node.object
                    == super::ConditionObjectReference::Permanent(
                        super::PermanentEffectReference::Source(LocalObjectReference::SourceSelf),
                    )
        }
        super::BooleanConditionNode::And(operands) | super::BooleanConditionNode::Or(operands) => {
            !operands.is_empty() && operands.iter().all(guard_subject_is_source)
        }
        super::BooleanConditionNode::Not(operand) => guard_subject_is_source(operand),
        super::BooleanConditionNode::Atom(_) => false,
    }
}

/// The referents available to a trigger's intervening `if` (CR 603.4): the
/// ability source and, for a source event, the source as the event subject.
fn trigger_guard_context(event: &GenericTriggerEventNode) -> EffectRecognitionContext {
    let mut context = match event {
        GenericTriggerEventNode::SourceTransition(_)
        | GenericTriggerEventNode::Local(LocalTriggerEventNode::SourceAttacked { .. })
        | GenericTriggerEventNode::Local(LocalTriggerEventNode::CombatDamageToPlayer { .. })
        | GenericTriggerEventNode::Local(LocalTriggerEventNode::DamageDealt {
            subject: DamageDealer::Source(_),
            ..
        })
        | GenericTriggerEventNode::Local(LocalTriggerEventNode::SourceDealtDamage { .. })
        | GenericTriggerEventNode::SourceCounterState(_)
        | GenericTriggerEventNode::SourceEvent(_) => {
            EffectRecognitionContext::for_source(LocalObjectReference::SourceSelf)
                .with_source_event_subject(LocalObjectReference::SourceSelf)
        }
        // `When there are four or more page counters on this artifact,`: a
        // state trigger whose condition is about the source makes the
        // source the subject `it` names (CR 603.8).
        GenericTriggerEventNode::StateCondition(condition)
            if guard_subject_is_source(condition) =>
        {
            EffectRecognitionContext::for_source(LocalObjectReference::SourceSelf)
                .with_source_event_subject(LocalObjectReference::SourceSelf)
        }
        // Any other battlefield trigger is observed by its source permanent:
        // `this creature` names that owner (CR 109.2, 113.6). The event
        // subject is someone else, so `it` is not bound to the source.
        event if event.requires_permanent_face() => {
            EffectRecognitionContext::for_source(LocalObjectReference::SourceSelf)
        }
        _ => EffectRecognitionContext::default(),
    };
    if event.observed_object_is_source() {
        context.source = Some(LocalObjectReference::SourceSelf);
        context = context.with_source_event_subject(LocalObjectReference::SourceSelf);
        context.observed_source_relationship = ObservedSourceRelationship::SameEnteringObject;
    }
    super::bind_source_event_object(&mut context, event);
    context
}
