//! The one event clause reader (S5, docs/oracle-event-model.md).
//!
//! ```text
//! TriggerCondition := EventClause ([","] "and" EventClause)* BOUNDARY
//! EventClause := "at the beginning of" Step [EventTime]
//!              | ("when" | "whenever") Occurrence [ModifierTail] [EventTime]
//!              | "when" StateCondition            -- `state_trigger.rs`, CR 603.8
//! EventTime   := "while" CONDITION          -- `event_modifiers.rs`
//! Occurrence  := SUBJECT LEMMA-FRAME
//!   SUBJECT    the source, a quantified object query, a player actor, an
//!              attached object, a targeted-object union
//!   LEMMA      a verb lexicon lemma in the subject's agreement
//!   FRAME      active, passive (`is put into`, `is dealt`), become-STATE,
//!              targeting (`becomes the target of`)
//! ModifierTail := `event_modifiers.rs`
//! ```
//!
//! The clause reader owns the trigger word and the boundary (the comma of a
//! triggered ability, CR 603.1). Its children read only the occurrence and
//! never consume either; each child is one typed alternative. A child that
//! fails rolls back and the alternative that read furthest becomes the
//! diagnostic of the claimed clause. The boundary is a parameter so that an
//! embedded trigger (CR 603.7 delayed, 603.12 reflexive) reads its event with
//! the same reader.
//!
//! Modifiers of the shared tail are absorbed by the subject kinds that type
//! them (the source union, quantified objects). A turn owner that no pattern
//! matcher evaluates is a state of the event-time condition; any other
//! unevaluated modifier is an engine gap, never dropped.
//!
//! A trigger condition list (CR 603.2, `When this creature enters and at the
//! beginning of your upkeep, ...`) is read here: each member keeps its own
//! introducer, subject and frame, and the list owns the `and` between two
//! complete clauses. `enters and attacks` (no introducer after `and`) is
//! not a list.
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

use super::super::machine::MachineCheckpoint;
use super::super::{MachineFailure, MachineResult, OracleTokenCursor};
use super::{
    ActorObjectEventAttempt, EntryStatePredicate, EventModifierTail, EventMultiplicity,
    EventTimeConditionNode, GenericTriggerEventNode, LocalTriggerEventNode, ObjectControllerScope,
    ObjectEventVerb, PermanentDiedEventBranchNode, PermanentDiedEventNode, PermanentTransitionKind,
    SacrificeEventAttempt, SourceEventModifier, SourceEventVerb, SourceTriggerEnvelopeAttempt,
    SpellCastOrdinalSupport, recognize_card_drawn_event, recognize_combat_damage_to_player_event,
    recognize_land_played_event, recognize_optional_spell_cast_event_atom,
    recognize_ordinal_card_drawn_event, recognize_permanent_transition_subject,
    recognize_player_event, recognize_source_attacked_event, recognize_source_dealt_damage_event,
    recognize_step_clause_head, try_recognize_actor_object_event_clause,
    try_recognize_sacrifice_event_clause, try_recognize_source_trigger_event,
};

/// The structural introducer of a trigger condition (CR 603.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum EventIntroducer {
    /// `at the beginning of STEP` (CR 603.2b, 503.1).
    At,
    When,
    Whenever,
}

/// The transactional outcome of one event clause.
pub(in crate::oracle::canonical) enum EventClauseAttempt {
    /// No introducer at the cursor; the cursor is unchanged.
    NotClaimed,
    /// The introducer was read but no alternative is complete; the failure
    /// is the alternative that read furthest.
    Rejected(MachineFailure),
    /// An alternative committed and then failed.
    Committed(MachineFailure),
    /// A complete occurrence; the cursor is after the boundary.
    Recognized(GenericTriggerEventNode),
}

/// The trigger introducer at the cursor, without consuming it.
pub(in crate::oracle::canonical) fn event_introducer_at(
    cursor: &OracleTokenCursor<'_>,
) -> Option<EventIntroducer> {
    let raw = cursor.peek()?;
    if raw.eq_ignore_ascii_case("at") {
        Some(EventIntroducer::At)
    } else if raw.eq_ignore_ascii_case("when") {
        Some(EventIntroducer::When)
    } else if raw.eq_ignore_ascii_case("whenever") {
        Some(EventIntroducer::Whenever)
    } else {
        None
    }
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, word: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
}

/// `[,] and INTRODUCER` continues a trigger condition list (CR 603.2): the
/// next member is a complete clause with its own trigger word (`when`,
/// `whenever` or the complete `at the beginning of`; `and at least` is no
/// list). A lexical probe that commits nothing.
fn compound_continuation_at(cursor: &OracleTokenCursor<'_>) -> bool {
    let offset = usize::from(cursor.peek() == Some(","));
    word_at(cursor, offset, "and")
        && (word_at(cursor, offset + 1, "when")
            || word_at(cursor, offset + 1, "whenever")
            || (word_at(cursor, offset + 1, "at")
                && word_at(cursor, offset + 2, "the")
                && word_at(cursor, offset + 3, "beginning")
                && word_at(cursor, offset + 4, "of")))
}

/// Whether a child alternative owns the clause once it is complete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BoundaryPolicy {
    /// A missing boundary rolls back to try the next alternative.
    Backtrack,
    /// A missing boundary is the clause's committed failure.
    Commit,
}

/// One clause reading: the occurrence start and the furthest failure.
struct ClauseReading<'b> {
    start: MachineCheckpoint,
    furthest: Option<MachineFailure>,
    boundary: &'b str,
    name_links: &'b [ResolvedNameLink],
    name_failure: Option<&'b NameResolutionFailure>,
}

impl ClauseReading<'_> {
    /// A failure from one event alternative. The clause keeps the one that
    /// read furthest as the precise diagnostic of a claimed trigger.
    fn keep_furthest(&mut self, failure: MachineFailure) {
        if self
            .furthest
            .as_ref()
            .is_none_or(|current| failure.token_index > current.token_index)
        {
            self.furthest = Some(failure);
        }
    }

    fn reject(&mut self, cursor: &mut OracleTokenCursor<'_>, failure: MachineFailure) {
        self.keep_furthest(failure);
        cursor.rollback(self.start);
    }

    /// Closes an alternative: its modifier tail, then the boundary. `None`
    /// lets the next alternative run.
    fn finish(
        &mut self,
        cursor: &mut OracleTokenCursor<'_>,
        event: GenericTriggerEventNode,
        policy: BoundaryPolicy,
    ) -> Option<EventClauseAttempt> {
        match close_occurrence(
            cursor,
            event,
            self.boundary,
            self.name_links,
            self.name_failure,
        ) {
            Ok(event) => Some(EventClauseAttempt::Recognized(event)),
            Err(failure) if policy == BoundaryPolicy::Commit => {
                // The committed alternative owns the clause, but an earlier
                // alternative that read further is the more precise
                // diagnostic (`attacks the player with the most life`
                // reaches the recipient predicate after the bare `attacks`
                // reader stops at the boundary).
                let failure = match self.furthest.take() {
                    Some(earlier) if earlier.token_index > failure.token_index => earlier,
                    _ => failure,
                };
                Some(EventClauseAttempt::Committed(failure))
            }
            Err(failure) => {
                self.reject(cursor, failure);
                None
            }
        }
    }

    fn unclaimed(self, cursor: &mut OracleTokenCursor<'_>) -> EventClauseAttempt {
        match self.furthest {
            Some(failure) => EventClauseAttempt::Rejected(failure),
            None => {
                cursor.enter("trigger.envelope.event");
                EventClauseAttempt::Rejected(
                    cursor.fail("a supported trigger event after the trigger word"),
                )
            }
        }
    }
}

/// The shared modifier tail of a completed occurrence, its event-time
/// condition, then the boundary. Before `[,] and INTRODUCER` the boundary
/// belongs to the last member of the trigger condition list.
fn close_occurrence(
    cursor: &mut OracleTokenCursor<'_>,
    event: GenericTriggerEventNode,
    boundary: &str,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<GenericTriggerEventNode> {
    let event = super::read_event_qualifiers(cursor, event)?;
    let mut exclusion = read_spell_ordinal_exclusion(cursor, &event)?;
    let tail = super::read_event_modifier_tail(cursor)?;
    if exclusion.is_none() {
        exclusion = read_spell_ordinal_exclusion(cursor, &event)?;
    }
    let event = split_damage_recipients(event);
    let (event, mut time) = absorb_modifiers(cursor, event, tail)?;
    time.condition = exclusion;
    if super::while_condition_starts(cursor) {
        // A state trigger's condition is its whole trigger (CR 603.8).
        cursor.enter("event.state-trigger.while");
        cursor.require(
            !matches!(event, GenericTriggerEventNode::StateCondition(_)),
            "one state condition for a state trigger (no `while` condition)",
        )?;
        let condition = super::recognize_while_condition(cursor, &event, name_links, name_failure)?;
        time.condition = Some(match time.condition.take() {
            None => condition,
            Some(exclusion) => super::BooleanConditionNode::And(vec![exclusion, condition]),
        });
    }
    let mut event = if time.is_empty() {
        event
    } else {
        GenericTriggerEventNode::Conditioned {
            event: Box::new(event),
            condition: time,
        }
    };
    // `OCCURRENCE or OCCURRENCE` (CR 603.2): the last member owns the
    // boundary, so the union is read before it.
    if word_at(cursor, 0, "or") {
        return read_occurrence_union(cursor, event, boundary, name_links, name_failure);
    }
    if compound_continuation_at(cursor) {
        return Ok(event);
    }
    cursor.enter("trigger.envelope.separator");
    cursor.consume(boundary)?;
    if let GenericTriggerEventNode::SourceTransition(node) = &mut event {
        node.body_start = cursor.position();
    }
    Ok(event)
}

/// `other than [your|the] ORDINAL SPELL [you cast|that player casts]
/// (each|this|that) turn` after a cast occurrence (CR 601.2i): the observed
/// spell is not its caster's ORDINAL spell of that query this turn. It is
/// the shared cast-ordinal condition atom on the event's own spell,
/// negated, checked as the event occurs. `None` when no exclusion starts
/// (nothing consumed).
fn read_spell_ordinal_exclusion(
    cursor: &mut OracleTokenCursor<'_>,
    event: &GenericTriggerEventNode,
) -> MachineResult<Option<super::SentenceConditionNode>> {
    if !(word_at(cursor, 0, "other")
        && word_at(cursor, 1, "than")
        && (word_at(cursor, 2, "your") || word_at(cursor, 2, "the"))
        && cursor
            .peek_ahead(3)
            .and_then(super::super::parse_ordinal_word)
            .is_some())
    {
        return Ok(None);
    }
    cursor.enter("event.spell-cast.ordinal-exclusion");
    let GenericTriggerEventNode::SpellCast(cast) = event else {
        return Err(cursor.fail("a cast occurrence before `other than the ORDINAL spell`"));
    };
    cursor.require(
        !cast.source_spell && cast.ordinal.is_none() && !cast.also_copy && !cast.also_cycle,
        "one cast occurrence without its own ordinal before an ordinal exclusion",
    )?;
    let caster = cast.caster;
    cursor.consume_phrase(&["other", "than"])?;
    let your = word_at(cursor, 0, "your");
    let determiner = cursor.peek().unwrap_or_default().to_string();
    cursor.consume(&determiner)?;
    let ordinal = cursor
        .peek()
        .and_then(super::super::parse_ordinal_word)
        .ok_or_else(|| cursor.fail("an ordinal"))?;
    let ordinal_word = cursor.peek().unwrap_or_default().to_string();
    cursor.consume(&ordinal_word)?;
    // The spell query ends before its caster or its period.
    let mut end = cursor.position();
    while let Some(raw) = cursor.peek_ahead(end - cursor.position()) {
        if [",", ".", "you", "that", "each", "this"]
            .iter()
            .any(|word| raw.eq_ignore_ascii_case(word))
        {
            break;
        }
        end += 1;
    }
    cursor.enter("event.spell-cast.ordinal-exclusion.query");
    let query = cursor.bounded(end, |cursor| {
        super::recognize_object_noun_query(cursor, super::ObjectQueryContext::ORDINARY)?
            .into_spell_cast_query(cursor)
    })?;
    cursor.require(
        query.caster.is_none()
            && query.predicate.has_domain(super::ObjectKind::Spell)
            && query.predicate.supports_domain(super::ObjectKind::Spell),
        "an explicit spell-domain query whose caster is the event's caster",
    )?;
    // The ordinal counts the observed spell's caster's spells: `your`
    // names that caster only when it is you; `the ... that player casts`
    // names the event's caster.
    cursor.enter("event.spell-cast.ordinal-exclusion.caster");
    if your {
        cursor.require(
            caster == super::EventActorScope::Controller,
            "`your` ORDINAL spell after a spell you cast",
        )?;
    } else if word_at(cursor, 0, "you") {
        cursor.require(
            caster == super::EventActorScope::Controller,
            "`you cast` after a spell you cast",
        )?;
        cursor.consume_phrase(&["you", "cast"])?;
    } else {
        cursor.require(
            caster != super::EventActorScope::Controller,
            "`that player casts` after a spell another player cast",
        )?;
        cursor.consume_phrase(&["that", "player", "casts"])?;
    }
    cursor.enter("event.spell-cast.ordinal-exclusion.period");
    let period = cursor.peek().unwrap_or_default().to_ascii_lowercase();
    if !matches!(period.as_str(), "each" | "this" | "that") {
        return Err(cursor.fail("`each turn`, `this turn` or `that turn`"));
    }
    cursor.consume_phrase(&[period.as_str(), "turn"])?;
    let predicate = (query.predicate
        != super::ObjectPredicate::ObjectKind(super::ObjectKind::Spell))
    .then_some(query.predicate);
    Ok(Some(super::BooleanConditionNode::Not(Box::new(
        super::BooleanConditionNode::Atom(super::ConditionAtom::SpellCastOrdinal(
            super::SpellCastOrdinalNode {
                spell: super::CastSpellReference::EventSpell,
                ordinal,
                predicate,
                period: super::CastHistoryPeriod::Turn,
            },
        )),
    ))))
}

/// Closes an occurrence whose subject a parent read itself (a created
/// trigger over a followed object, `embedded_delayed_trigger.rs`): the
/// shared qualifiers, modifier tail, event-time condition, occurrence union
/// and boundary of a printed trigger's occurrence.
pub(in crate::oracle::canonical) fn close_event_occurrence(
    cursor: &mut OracleTokenCursor<'_>,
    event: GenericTriggerEventNode,
    boundary: &str,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<GenericTriggerEventNode> {
    close_occurrence(cursor, event, boundary, name_links, name_failure)
}

/// `OCCURRENCE or OCCURRENCE ...` without a second introducer (CR 603.2):
/// one trigger condition whose alternatives are complete occurrences. The
/// alternative after `or` is either a second verb frame of the same object
/// subject (`a creature you control enters or attacks`) or a complete
/// occurrence with its own subject (`this creature enters or another
/// creature dies`), read by the same alternative cascade. The ability
/// triggers once for each occurrence that matches any alternative; the
/// union is a flat `Compound` like a trigger condition list. The bindings a
/// body may use are those every alternative defines (the frame of a
/// `Compound` binds none beyond the ability source); any other reference
/// fails explicitly in the body.
fn read_occurrence_union(
    cursor: &mut OracleTokenCursor<'_>,
    first: GenericTriggerEventNode,
    boundary: &str,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<GenericTriggerEventNode> {
    cursor.enter("trigger.envelope.occurrence-union");
    cursor.consume("or")?;
    // `ACTOR VERB ... or VERB ...` (CR 603.2): the second occurrence's
    // subject is elided and is the player actor of the first one (`you play
    // a land or cast a spell`). Another subject after `or` is read below.
    if let Some(actor) = elided_player_actor(cursor, &first)
        && let Some(member) = read_elided_actor_occurrence(cursor, actor)?
    {
        let member = close_occurrence(cursor, member, boundary, name_links, name_failure)?;
        let mut members = vec![first];
        match member {
            GenericTriggerEventNode::Compound(rest) => members.extend(rest),
            member => members.push(member),
        }
        return Ok(GenericTriggerEventNode::Compound(members));
    }
    // `SOURCE enters or deals combat damage to a player`, `SOURCE deals
    // combat damage to a player or dies` (CR 603.2): the source subject is
    // elided before a verb frame its own union reader does not join (the
    // damage clause after a transition, a source verb after the damage
    // atom). Unions the source readers type themselves (`enters or
    // attacks`) never reach this point.
    if let Some(member) = read_elided_source_occurrence(cursor, &first, name_links)? {
        let member = close_occurrence(cursor, member, boundary, name_links, name_failure)?;
        let mut members = vec![first];
        match member {
            GenericTriggerEventNode::Compound(rest) => members.extend(rest),
            member => members.push(member),
        }
        return Ok(GenericTriggerEventNode::Compound(members));
    }
    // A second verb frame of the first occurrence's subject (`a creature you
    // control enters or attacks`), when one starts after `or`.
    let shared_subject = match &first {
        GenericTriggerEventNode::Object(node)
            if super::object_event_frame_starts(cursor, &node.subject) =>
        {
            cursor.enter("trigger.envelope.occurrence-union.shared-subject");
            Some(GenericTriggerEventNode::Object(
                super::recognize_object_event_frame(cursor, node.subject.clone())?,
            ))
        }
        GenericTriggerEventNode::PermanentTransition { subjects, .. } => {
            read_subject_union_occurrence(cursor, subjects)?
        }
        _ => None,
    };
    let member = match shared_subject {
        Some(frame) => close_occurrence(cursor, frame, boundary, name_links, name_failure)?,
        None => match read_occurrence_alternatives(cursor, name_links, name_failure, boundary) {
            EventClauseAttempt::Recognized(member) => member,
            EventClauseAttempt::Rejected(failure) | EventClauseAttempt::Committed(failure) => {
                return Err(failure);
            }
            EventClauseAttempt::NotClaimed => {
                cursor.enter("trigger.envelope.occurrence-union.member");
                return Err(cursor.fail("a complete trigger occurrence after `or`"));
            }
        },
    };
    let mut members = vec![first];
    match member {
        GenericTriggerEventNode::Compound(rest) => members.extend(rest),
        member => members.push(member),
    }
    Ok(GenericTriggerEventNode::Compound(members))
}

/// The occurrence after `or` whose subject is the source of the first one:
/// the source's damage clause after a source transition or event, or a
/// source verb after the source's damage atom. `None` when neither starts
/// (nothing consumed); a started frame that fails is the union's failure.
fn read_elided_source_occurrence(
    cursor: &mut OracleTokenCursor<'_>,
    first: &GenericTriggerEventNode,
    name_links: &[ResolvedNameLink],
) -> MachineResult<Option<GenericTriggerEventNode>> {
    let deals_at = cursor.peek().is_some_and(|raw| {
        super::is_verb_form(
            raw,
            super::VerbLemma::Deal,
            super::VerbForm::ThirdPersonSingular,
        )
    });
    match first {
        // `this creature enters or transforms into FACE` (CR 701.28): the
        // source's transformation, the same transition the source reader
        // types for a lone `transforms into FACE`.
        GenericTriggerEventNode::SourceTransition(node)
            if !node.is_union() && super::transformed_into_starts(cursor) =>
        {
            cursor.enter("trigger.envelope.occurrence-union.elided-source");
            let face = super::recognize_transformed_into(cursor, name_links)?;
            Ok(Some(GenericTriggerEventNode::SourceTransition(
                super::SourceTriggerEnvelopeNode {
                    source: node.source,
                    event: super::SourceTriggerEventKind::Transformed,
                    alternative: None,
                    transformed_into: Some(face),
                    body_start: cursor.position(),
                },
            )))
        }
        GenericTriggerEventNode::SourceTransition(node) if deals_at => {
            cursor.enter("trigger.envelope.occurrence-union.elided-source");
            Ok(
                super::recognize_source_damage_predicate(cursor, node.source)?
                    .map(GenericTriggerEventNode::Local),
            )
        }
        GenericTriggerEventNode::SourceEvent(node) if deals_at => {
            cursor.enter("trigger.envelope.occurrence-union.elided-source");
            Ok(
                super::recognize_source_damage_predicate(cursor, node.source)?
                    .map(GenericTriggerEventNode::Local),
            )
        }
        GenericTriggerEventNode::Local(
            LocalTriggerEventNode::CombatDamageToPlayer { source, .. }
            | LocalTriggerEventNode::DamageDealt {
                subject: super::DamageDealer::Source(source),
                ..
            },
        ) if super::source_verb_starts(cursor) => {
            cursor.enter("trigger.envelope.occurrence-union.elided-source");
            Ok(Some(GenericTriggerEventNode::SourceEvent(
                super::recognize_source_event_predicate(cursor, *source)?,
            )))
        }
        _ => Ok(None),
    }
}

/// The player actor of a completed occurrence that a following `or VERB`
/// may share, when no subject of its own follows `or` (a lexical probe of
/// the shared actor and object-subject readers; nothing is consumed).
fn elided_player_actor(
    cursor: &OracleTokenCursor<'_>,
    first: &GenericTriggerEventNode,
) -> Option<super::EventActorScope> {
    let actor = match first {
        GenericTriggerEventNode::SpellCast(node) if !node.source_spell => node.caster,
        GenericTriggerEventNode::Local(LocalTriggerEventNode::PlayerEvent {
            actor,
            one_or_more: false,
            ..
        }) => *actor,
        GenericTriggerEventNode::Local(LocalTriggerEventNode::LandPlayed {
            player: super::LocalPlayerReference::Controller,
            ..
        }) => super::EventActorScope::Controller,
        _ => return None,
    };
    let mut probe = cursor.clone();
    let subject_follows = matches!(
        super::try_recognize_event_actor_scope(&mut probe),
        Ok(Some(_))
    ) || cursor.peek().is_some_and(|raw| {
        ["a", "an", "another", "this", "one", "each"]
            .iter()
            .any(|word| raw.eq_ignore_ascii_case(word))
    });
    (!subject_follows).then_some(actor)
}

/// The occurrence after `or` whose subject is the supplied player actor:
/// a cast (`cast a spell`) or a player event verb frame (`play a land`,
/// `discard a card`, `activate an ability ...`). `None` when no verb of
/// those frames starts at the cursor (nothing consumed); a frame that
/// starts and fails is the union's failure.
fn read_elided_actor_occurrence(
    cursor: &mut OracleTokenCursor<'_>,
    actor: super::EventActorScope,
) -> MachineResult<Option<GenericTriggerEventNode>> {
    let start = cursor.checkpoint();
    cursor.enter("trigger.envelope.occurrence-union.elided-actor");
    if let Some(event) = super::recognize_spell_cast_event_with_caster(
        cursor,
        actor,
        SpellCastOrdinalSupport::MatchingSpellOrdinals,
    )? {
        return Ok(Some(GenericTriggerEventNode::SpellCast(event)));
    }
    cursor.rollback(start);
    let position = cursor.position();
    match super::recognize_player_event_predicate(cursor, actor, false) {
        Ok(event) => Ok(Some(GenericTriggerEventNode::Local(event))),
        Err(failure) if failure.token_index <= position => {
            cursor.rollback(start);
            Ok(None)
        }
        Err(failure) => Err(failure),
    }
}

/// `deals damage to RECIPIENT or RECIPIENT` (CR 120.1): one damage record
/// has one recipient, so the alternatives are alternative occurrences of the
/// same subject's damage event, one flat `Compound` member per recipient.
fn split_damage_recipients(event: GenericTriggerEventNode) -> GenericTriggerEventNode {
    match event {
        GenericTriggerEventNode::Local(LocalTriggerEventNode::DamageDealt {
            subject,
            complement,
        }) if !complement.alternatives.is_empty() => GenericTriggerEventNode::Compound(
            complement
                .split_recipients()
                .into_iter()
                .map(|complement| {
                    GenericTriggerEventNode::Local(LocalTriggerEventNode::DamageDealt {
                        subject,
                        complement,
                    })
                })
                .collect(),
        ),
        GenericTriggerEventNode::Object(node)
            if node
                .damage
                .as_ref()
                .is_some_and(|damage| !damage.alternatives.is_empty()) =>
        {
            let complements = node
                .damage
                .as_ref()
                .map(super::DamageDealtComplement::split_recipients)
                .unwrap_or_default();
            GenericTriggerEventNode::Compound(
                complements
                    .into_iter()
                    .map(|complement| {
                        let mut member = node.clone();
                        // A player recipient of combat damage keeps the
                        // established per-object observer.
                        if complement.is_combat_damage_to_any_player() {
                            member.verb = ObjectEventVerb::DealCombatDamageToPlayer;
                            member.damage = None;
                        } else {
                            member.damage = Some(complement);
                        }
                        GenericTriggerEventNode::Object(member)
                    })
                    .collect(),
            )
        }
        event => event,
    }
}

/// Whether the per-object attack pattern evaluates the turn owner of this
/// quantified object event (the other object matchers have no turn field).
fn object_pattern_evaluates_turn_owner(node: &super::ObjectEventNode) -> bool {
    node.verb == ObjectEventVerb::Attack
        && node.subject.multiplicity == EventMultiplicity::PerObject
}

/// The combat verbs whose source pattern evaluates a turn owner.
fn source_pattern_evaluates_turn_owner(verbs: &[SourceEventVerb]) -> bool {
    verbs.iter().all(|verb| {
        matches!(
            verb,
            SourceEventVerb::Attacked | SourceEventVerb::Blocked | SourceEventVerb::BecameBlocked
        )
    })
}

/// The subject kinds that type the clause modifiers absorb them. A turn
/// owner that no pattern matcher evaluates becomes the occurrence's
/// event-time condition (whose turn it is is a state when the event occurs,
/// CR 500.1); any other modifier without a matcher is an engine gap, never
/// dropped.
fn absorb_modifiers(
    cursor: &mut OracleTokenCursor<'_>,
    event: GenericTriggerEventNode,
    tail: EventModifierTail,
) -> MachineResult<(GenericTriggerEventNode, EventTimeConditionNode)> {
    let mut time = EventTimeConditionNode::default();
    // `during combat` on the source's own battlefield transition is a
    // modifier of that source event pattern (the zone-change record knows
    // the step it happened in).
    let event = match event {
        GenericTriggerEventNode::SourceTransition(node)
            if tail.during_combat
                && !node.is_union()
                && matches!(
                    node.event,
                    super::SourceTriggerEventKind::Entered | super::SourceTriggerEventKind::Died
                ) =>
        {
            GenericTriggerEventNode::SourceEvent(super::SourceEventUnionNode {
                source: node.source,
                verbs: vec![match node.event {
                    super::SourceTriggerEventKind::Entered => SourceEventVerb::Entered,
                    _ => SourceEventVerb::Died,
                }],
                modifiers: Vec::new(),
            })
        }
        event => event,
    };
    match event {
        GenericTriggerEventNode::SourceEvent(mut node) => {
            for modifier in SourceEventModifier::from_tail(tail) {
                cursor.enter("event.modifier.distinct");
                cursor.require(
                    !node.modifiers.contains(&modifier),
                    "each event modifier at most once",
                )?;
                node.modifiers.push(modifier);
            }
            if !source_pattern_evaluates_turn_owner(&node.verbs) {
                // The source union read its own tail: hoist the turn owner
                // that its patterns cannot evaluate.
                node.modifiers.retain(|modifier| match modifier {
                    SourceEventModifier::DuringTurn(owner) => {
                        time.turn_owner = Some(*owner);
                        false
                    }
                    _ => true,
                });
            }
            Ok((GenericTriggerEventNode::SourceEvent(node), time))
        }
        GenericTriggerEventNode::Object(mut node) => {
            cursor.enter("event.modifier.distinct");
            cursor.require(
                !(tail.not_blocked && node.modifiers.not_blocked)
                    && !(tail.first_time_each_turn && node.modifiers.first_time_each_turn)
                    && !(tail.turn_owner.is_some() && node.modifiers.turn_owner.is_some())
                    && !(tail.during_combat && node.modifiers.during_combat),
                "each event modifier at most once",
            )?;
            node.modifiers.not_blocked |= tail.not_blocked;
            node.modifiers.first_time_each_turn |= tail.first_time_each_turn;
            node.modifiers.during_combat |= tail.during_combat;
            node.modifiers.turn_owner = node.modifiers.turn_owner.or(tail.turn_owner);
            if !object_pattern_evaluates_turn_owner(&node) {
                time.turn_owner = node.modifiers.turn_owner.take();
            }
            Ok((GenericTriggerEventNode::Object(node), time))
        }
        // A permanent subject union entering or dying `during combat`: the
        // zone-change patterns of every branch read the step.
        GenericTriggerEventNode::PermanentTransition {
            kind,
            subjects,
            entry_state,
            origin,
            union_kind,
            during_combat,
        } if tail.during_combat && !tail.not_blocked && !tail.first_time_each_turn => {
            cursor.enter("event.modifier.distinct");
            cursor.require(!during_combat, "each event modifier at most once")?;
            time.turn_owner = tail.turn_owner;
            Ok((
                GenericTriggerEventNode::PermanentTransition {
                    kind,
                    subjects,
                    entry_state,
                    origin,
                    union_kind,
                    during_combat: true,
                },
                time,
            ))
        }
        // A state is not an occurrence: no event modifier applies (CR 603.8).
        GenericTriggerEventNode::StateCondition(_) if !tail.is_empty() => {
            cursor.enter("event.state-trigger.modifier");
            Err(cursor.fail("a state trigger without event modifiers (CR 603.8)"))
        }
        // `for the first time each turn` on a player event: the first
        // occurrence of that event this turn, evaluated by the runtime's
        // turn history of the event.
        GenericTriggerEventNode::Local(LocalTriggerEventNode::PlayerEvent {
            actor,
            actions,
            one_or_more,
            card,
            permanent,
            first_time_each_turn,
        }) if tail.first_time_each_turn && !tail.not_blocked && !tail.during_combat => {
            cursor.enter("event.modifier.distinct");
            cursor.require(!first_time_each_turn, "each event modifier at most once")?;
            time.turn_owner = tail.turn_owner;
            Ok((
                GenericTriggerEventNode::Local(LocalTriggerEventNode::PlayerEvent {
                    actor,
                    actions,
                    one_or_more,
                    card,
                    permanent,
                    first_time_each_turn: true,
                }),
                time,
            ))
        }
        // `for the first time each turn` on any other occurrence: an ordinal
        // of the event's turn history, carried beside the event-time state.
        // The lowering keeps it only on an event kind whose runtime history
        // evaluates it (`firstTimeEachTurn`) and fails on any other.
        event if tail.first_time_each_turn && !tail.not_blocked && !tail.during_combat => {
            time.first_occurrence = true;
            time.turn_owner = tail.turn_owner;
            Ok((event, time))
        }
        _ if tail.not_blocked || tail.first_time_each_turn || tail.during_combat => {
            // The modifier was read: the missing piece is the runtime
            // matcher (S0 engine gap), never a grammar failure.
            cursor.enter("trigger.event.modifier-matcher");
            Err(cursor.engine_gap(
                crate::oracle::canonical::engine_gap::EngineGap::EventMatcher,
                &format!(
                    "an engine event matcher for {} on this event",
                    tail.first_modifier_name().unwrap_or("this modifier")
                ),
            ))
        }
        event => {
            time.turn_owner = tail.turn_owner;
            Ok((event, time))
        }
    }
}

/// Reads `INTRODUCER OCCURRENCE [MODIFIERS] BOUNDARY`. Every successful
/// child returns immediately after the boundary; in particular this reader
/// never consumes `if` or `you may` from the body.
///
/// A trigger condition list (`EVENT and when|whenever|at the beginning of
/// EVENT`, CR 603.2) is one `Compound` event: every member is read by this
/// same clause reader and the last one consumes the boundary. Once the
/// first member is complete, a failing member is the committed failure of
/// the list.
pub(in crate::oracle::canonical) fn read_event_clause(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    boundary: &str,
) -> EventClauseAttempt {
    let first = match read_one_event_clause(cursor, name_links, name_failure, boundary) {
        EventClauseAttempt::Recognized(event) => event,
        outcome => return outcome,
    };
    if !compound_continuation_at(cursor) {
        return EventClauseAttempt::Recognized(first);
    }
    let mut members = vec![first];
    while compound_continuation_at(cursor) {
        cursor.enter("trigger.envelope.compound-connector");
        if cursor.peek() == Some(",")
            && let Err(failure) = cursor.consume(",")
        {
            return EventClauseAttempt::Committed(failure);
        }
        if let Err(failure) = cursor.consume("and") {
            return EventClauseAttempt::Committed(failure);
        }
        // `When this creature enters and whenever it attacks`: `it` names
        // the source of the first member (CR 603.2).
        let pronoun_member = match members.first().and_then(member_source_subject) {
            Some(source) => {
                read_source_pronoun_member(cursor, source, name_links, name_failure, boundary)
            }
            None => None,
        };
        let member = match pronoun_member {
            Some(attempt) => attempt,
            None => read_one_event_clause(cursor, name_links, name_failure, boundary),
        };
        match member {
            EventClauseAttempt::Recognized(member) => members.push(member),
            EventClauseAttempt::Rejected(failure) | EventClauseAttempt::Committed(failure) => {
                return EventClauseAttempt::Committed(failure);
            }
            EventClauseAttempt::NotClaimed => {
                cursor.enter("trigger.envelope.compound-member");
                return EventClauseAttempt::Committed(
                    cursor.fail("a complete trigger condition after `and`"),
                );
            }
        }
    }
    EventClauseAttempt::Recognized(GenericTriggerEventNode::Compound(members))
}

/// The ability source as the subject of a completed trigger condition list
/// member, which a later member's pronoun can name.
fn member_source_subject(event: &GenericTriggerEventNode) -> Option<super::LocalObjectReference> {
    let source = match event {
        GenericTriggerEventNode::SourceTransition(node) => node.source,
        GenericTriggerEventNode::SourceEvent(node) => node.source,
        GenericTriggerEventNode::Local(
            LocalTriggerEventNode::SourceAttacked { source }
            | LocalTriggerEventNode::SourceEntered { source }
            | LocalTriggerEventNode::CombatDamageToPlayer { source, .. },
        ) => *source,
        GenericTriggerEventNode::Conditioned { event, .. } => {
            return member_source_subject(event);
        }
        _ => return None,
    };
    (source == super::LocalObjectReference::SourceSelf).then_some(source)
}

/// A later member of a trigger condition list whose occurrence names the
/// first member's source with a pronoun (CR 603.2): `whenever it VERB-FRAME`
/// (the source's damage clause or event verbs) or `when ACTOR sacrifices
/// it`. `None` when neither starts (nothing consumed); a started member
/// that fails is the list's committed failure.
fn read_source_pronoun_member(
    cursor: &mut OracleTokenCursor<'_>,
    source: super::LocalObjectReference,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    boundary: &str,
) -> Option<EventClauseAttempt> {
    if !matches!(
        event_introducer_at(cursor),
        Some(EventIntroducer::When | EventIntroducer::Whenever)
    ) {
        return None;
    }
    let start = cursor.checkpoint();
    let introducer = cursor.peek().unwrap_or_default().to_string();
    if word_at(cursor, 1, "it") {
        cursor.enter("trigger.envelope.compound-pronoun-subject");
        if let Err(failure) = cursor.consume_phrase(&[introducer.as_str(), "it"]) {
            return Some(EventClauseAttempt::Committed(failure));
        }
        let deals_at = cursor.peek().is_some_and(|raw| {
            super::is_verb_form(
                raw,
                super::VerbLemma::Deal,
                super::VerbForm::ThirdPersonSingular,
            )
        });
        let event = if deals_at {
            match super::recognize_source_damage_predicate(cursor, source) {
                Ok(Some(event)) => GenericTriggerEventNode::Local(event),
                Ok(None) => {
                    return Some(EventClauseAttempt::Committed(
                        cursor.fail("the source's damage clause after `deals`"),
                    ));
                }
                Err(failure) => return Some(EventClauseAttempt::Committed(failure)),
            }
        } else if super::source_verb_starts(cursor) {
            match super::recognize_source_event_predicate(cursor, source) {
                Ok(event) => GenericTriggerEventNode::SourceEvent(event),
                Err(failure) => return Some(EventClauseAttempt::Committed(failure)),
            }
        } else {
            cursor.enter("trigger.envelope.compound-pronoun-verb");
            return Some(EventClauseAttempt::Committed(
                cursor.fail("an event verb or damage clause of the source named by `it`"),
            ));
        };
        return Some(
            match close_occurrence(cursor, event, boundary, name_links, name_failure) {
                // A lone `attacks` keeps its established event atom.
                Ok(GenericTriggerEventNode::SourceEvent(event))
                    if event.verbs == [SourceEventVerb::Attacked] && event.modifiers.is_empty() =>
                {
                    EventClauseAttempt::Recognized(GenericTriggerEventNode::Local(
                        LocalTriggerEventNode::SourceAttacked {
                            source: event.source,
                        },
                    ))
                }
                Ok(event) => EventClauseAttempt::Recognized(event),
                Err(failure) => EventClauseAttempt::Committed(failure),
            },
        );
    }
    // `when you sacrifice it`: the actor's sacrifice of the named source.
    if let Err(failure) = cursor.consume(&introducer) {
        return Some(EventClauseAttempt::Committed(failure));
    }
    match super::try_recognize_source_pronoun_sacrifice_clause(cursor) {
        super::SacrificeEventAttempt::Recognized(event)
            if event.source && event.object.is_none() =>
        {
            Some(
                match close_occurrence(
                    cursor,
                    GenericTriggerEventNode::Sacrificed(event),
                    boundary,
                    name_links,
                    name_failure,
                ) {
                    Ok(event) => EventClauseAttempt::Recognized(event),
                    Err(failure) => EventClauseAttempt::Committed(failure),
                },
            )
        }
        _ => {
            // Not the pronoun form: the ordinary member reader owns it.
            cursor.rollback(start);
            None
        }
    }
}

/// One member of a trigger condition list: its introducer, occurrence,
/// modifiers, event-time condition and either the list connector (left at
/// the cursor) or the consumed boundary.
fn read_one_event_clause(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    boundary: &str,
) -> EventClauseAttempt {
    match event_introducer_at(cursor) {
        None => EventClauseAttempt::NotClaimed,
        Some(EventIntroducer::At) => read_step_clause(cursor, name_links, name_failure, boundary),
        Some(_) => read_occurrence_clause(cursor, name_links, name_failure, boundary),
    }
}

fn read_step_clause(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    boundary: &str,
) -> EventClauseAttempt {
    // `at the beginning of STEP` or `at [the] end of combat [on TURN]`.
    let event = match recognize_step_clause_head(cursor) {
        Ok(event) => event,
        Err(failure) => return EventClauseAttempt::Rejected(failure),
    };
    match close_occurrence(
        cursor,
        GenericTriggerEventNode::Step(event),
        boundary,
        name_links,
        name_failure,
    ) {
        Ok(event) => EventClauseAttempt::Recognized(event),
        Err(failure) => EventClauseAttempt::Committed(failure),
    }
}

/// The local event atoms: they do not own their trigger word, boundary or
/// body. Their typed result is the commit boundary; an Err is a candidate
/// mismatch.
type LocalReader = fn(
    &mut OracleTokenCursor<'_>,
    &[ResolvedNameLink],
    Option<&NameResolutionFailure>,
) -> MachineResult<LocalTriggerEventNode>;

type PlayerReader = fn(&mut OracleTokenCursor<'_>) -> MachineResult<LocalTriggerEventNode>;

type AttackDeclarationReader = fn(
    &mut OracleTokenCursor<'_>,
    &[ResolvedNameLink],
    Option<&NameResolutionFailure>,
) -> MachineResult<super::AttackDeclarationNode>;

/// The player attack declaration has no source reference to resolve.
fn player_attack_declaration(
    cursor: &mut OracleTokenCursor<'_>,
    _name_links: &[ResolvedNameLink],
    _name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<super::AttackDeclarationNode> {
    super::recognize_player_attack_declaration(cursor)
}

fn read_occurrence_clause(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    boundary: &str,
) -> EventClauseAttempt {
    cursor.enter("trigger.envelope.introducer");
    let word = cursor.peek().unwrap_or_default().to_string();
    if let Err(failure) = cursor.consume(&word) {
        return EventClauseAttempt::Rejected(failure);
    }
    read_occurrence_alternatives(cursor, name_links, name_failure, boundary)
}

/// The typed alternatives of one occurrence after its introducer (or after
/// the `or` of an occurrence union). Each alternative closes with the shared
/// tail and the boundary; the one that read furthest is the diagnostic.
fn read_occurrence_alternatives(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    boundary: &str,
) -> EventClauseAttempt {
    let mut reading = ClauseReading {
        start: cursor.checkpoint(),
        furthest: None,
        boundary,
        name_links,
        name_failure,
    };

    // The source as the subject of a battlefield transition.
    match try_recognize_source_trigger_event(cursor, name_links, name_failure) {
        SourceTriggerEnvelopeAttempt::Recognized(event) => {
            if let Some(outcome) = reading.finish(
                cursor,
                GenericTriggerEventNode::SourceTransition(event),
                BoundaryPolicy::Backtrack,
            ) {
                return outcome;
            }
        }
        SourceTriggerEnvelopeAttempt::Unpromoted(failure) => reading.reject(cursor, failure),
        SourceTriggerEnvelopeAttempt::NotClaimed => cursor.rollback(reading.start),
    }
    // A player actor with `cast` (CR 601.2i); the cast pattern counts
    // matching spells by the caster this turn.
    match recognize_optional_spell_cast_event_atom(
        cursor,
        SpellCastOrdinalSupport::MatchingSpellOrdinals,
    ) {
        Ok(Some(event)) => {
            if let Some(outcome) = reading.finish(
                cursor,
                GenericTriggerEventNode::SpellCast(event),
                BoundaryPolicy::Backtrack,
            ) {
                return outcome;
            }
        }
        Ok(None) => cursor.rollback(reading.start),
        Err(failure) => reading.reject(cursor, failure),
    }
    // A player actor with alternative verbs sharing one object.
    match try_recognize_actor_object_event_clause(cursor) {
        ActorObjectEventAttempt::Recognized(event) => {
            if let Some(outcome) = reading.finish(
                cursor,
                GenericTriggerEventNode::ActorObjectAlternatives(event),
                BoundaryPolicy::Backtrack,
            ) {
                return outcome;
            }
        }
        ActorObjectEventAttempt::Rejected(failure) => reading.reject(cursor, failure),
        ActorObjectEventAttempt::NotClaimed => cursor.rollback(reading.start),
    }
    match try_recognize_sacrifice_event_clause(cursor) {
        SacrificeEventAttempt::Recognized(event) => {
            if let Some(outcome) = reading.finish(
                cursor,
                GenericTriggerEventNode::Sacrificed(event),
                BoundaryPolicy::Backtrack,
            ) {
                return outcome;
            }
        }
        SacrificeEventAttempt::Failed(failure) => reading.reject(cursor, failure),
        SacrificeEventAttempt::NotClaimed => cursor.rollback(reading.start),
    }
    // The targeting frame of `become` with a targeted-object union subject.
    match super::recognize_became_target_event(cursor) {
        Ok(event) => {
            if let Some(outcome) = reading.finish(
                cursor,
                GenericTriggerEventNode::BecameTarget(event),
                BoundaryPolicy::Backtrack,
            ) {
                return outcome;
            }
        }
        Err(failure) => reading.reject(cursor, failure),
    }
    // The command-zone events (`chaos ensues`, `you planeswalk to SOURCE`,
    // `you set this scheme in motion`, CR 311.7, 701.31, 701.32): `chaos`
    // is no targeted-object article, and the complete clause commits here
    // before a subject reader could take `chaos` as a permanent. A reading
    // this frame does not claim fails at its first token, so the targeting
    // frame's earlier diagnostic is kept.
    match super::recognize_command_zone_event(cursor, name_links, name_failure) {
        Ok(event) => {
            return reading
                .finish(
                    cursor,
                    GenericTriggerEventNode::Local(event),
                    BoundaryPolicy::Commit,
                )
                .expect("a committed alternative always concludes");
        }
        Err(failure) => reading.reject(cursor, failure),
    }
    // The source subject with one or more event verbs (`attacks or blocks`).
    match super::recognize_source_event_union(cursor, name_links, name_failure) {
        Ok(event) => {
            if let Some(outcome) = reading.finish(
                cursor,
                GenericTriggerEventNode::SourceEvent(event),
                BoundaryPolicy::Backtrack,
            ) {
                return match outcome {
                    // A lone `attacks` keeps its established event atom.
                    EventClauseAttempt::Recognized(GenericTriggerEventNode::SourceEvent(event))
                        if event.verbs == [SourceEventVerb::Attacked]
                            && event.modifiers.is_empty() =>
                    {
                        EventClauseAttempt::Recognized(GenericTriggerEventNode::Local(
                            LocalTriggerEventNode::SourceAttacked {
                                source: event.source,
                            },
                        ))
                    }
                    outcome => outcome,
                };
            }
        }
        Err(failure) => reading.reject(cursor, failure),
    }
    // A permanent subject union with a battlefield transition.
    match recognize_permanent_transition_subject(cursor, name_links, name_failure) {
        Ok(mut subjects) => {
            let kind = match cursor.peek() {
                Some(raw) if raw.eq_ignore_ascii_case("enters") => {
                    Some(PermanentTransitionKind::Entered)
                }
                Some(raw) if raw.eq_ignore_ascii_case("dies") => {
                    Some(PermanentTransitionKind::Died)
                }
                _ => None,
            };
            if let Some(kind) = kind {
                return match read_permanent_transition(cursor, kind, &mut subjects) {
                    Ok(event) => reading
                        .finish(cursor, event, BoundaryPolicy::Commit)
                        .expect("a committed alternative always concludes"),
                    Err(failure) => EventClauseAttempt::Committed(failure),
                };
            }
            // `SOURCE or another QUERY VERB`: alternative subjects sharing
            // any other verb frame of the source and object events.
            if subjects.alternatives.len() >= 2 {
                match read_subject_union_occurrence(cursor, &subjects) {
                    Ok(Some(event)) => {
                        return reading
                            .finish(cursor, event, BoundaryPolicy::Commit)
                            .expect("a committed alternative always concludes");
                    }
                    Ok(None) => {}
                    Err(failure) => return EventClauseAttempt::Committed(failure),
                }
            }
            cursor.rollback(reading.start);
        }
        Err(failure) => reading.reject(cursor, failure),
    }
    // `SOURCE has N or more|no COUNTERS on it`: a state trigger (CR 603.8).
    match super::recognize_source_counter_state_event(cursor, name_links, name_failure) {
        Ok(event) => {
            return reading
                .finish(
                    cursor,
                    GenericTriggerEventNode::SourceCounterState(event),
                    BoundaryPolicy::Commit,
                )
                .expect("a committed alternative always concludes");
        }
        Err(failure) => reading.reject(cursor, failure),
    }
    // A player attacking a written recipient (`you attack a player`, `an
    // opponent attacks you with two or more creatures`, CR 508.1): the
    // shared quantified attack event, the actor as the attackers' controller.
    match super::recognize_player_attack_recipient_event(cursor) {
        Ok(event) => {
            return reading
                .finish(
                    cursor,
                    GenericTriggerEventNode::Object(event),
                    BoundaryPolicy::Commit,
                )
                .expect("a committed alternative always concludes");
        }
        Err(failure) => reading.reject(cursor, failure),
    }
    // One attack declaration (CR 508.1): the source coordinated with other
    // attackers, or a player attacking with a quantified set.
    let attack_declarations: [AttackDeclarationReader; 2] = [
        super::recognize_source_attack_declaration,
        player_attack_declaration,
    ];
    for reader in attack_declarations {
        match reader(cursor, name_links, name_failure) {
            Ok(event) => {
                return reading
                    .finish(
                        cursor,
                        GenericTriggerEventNode::Local(LocalTriggerEventNode::AttackDeclaration(
                            event,
                        )),
                        BoundaryPolicy::Commit,
                    )
                    .expect("a committed alternative always concludes");
            }
            Err(failure) => reading.reject(cursor, failure),
        }
    }
    let local_readers: [LocalReader; 7] = [
        recognize_source_attacked_event,
        recognize_combat_damage_to_player_event,
        // `SOURCE is dealt N or more damage`: the bounded total, before the
        // unbounded source atom.
        super::recognize_source_bounded_dealt_damage_event,
        recognize_source_dealt_damage_event,
        super::recognize_last_counter_removed_event,
        // `a time counter is removed from SOURCE`, `one or more COUNTERS are
        // removed from SOURCE` (CR 122.1, 603.2c).
        super::recognize_counter_removal_event,
        // `a source you control deals damage ...` (CR 120.1).
        super::recognize_damage_source_event,
    ];
    let player_readers: [PlayerReader; 7] = [
        recognize_ordinal_card_drawn_event,
        recognize_card_drawn_event,
        recognize_land_played_event,
        recognize_player_event,
        // `a spell or ability an opponent controls causes you to discard`.
        super::recognize_caused_player_event,
        // `a spell or ability you control counters a spell`.
        super::recognize_stack_object_counter_event,
        // `a spell or ability an opponent controls destroys a permanent you
        // control`.
        super::recognize_stack_object_destruction_event,
    ];
    for reader in local_readers {
        match reader(cursor, name_links, name_failure) {
            Ok(event) => {
                return reading
                    .finish(
                        cursor,
                        GenericTriggerEventNode::Local(event),
                        BoundaryPolicy::Commit,
                    )
                    .expect("a committed alternative always concludes");
            }
            Err(failure) => reading.reject(cursor, failure),
        }
    }
    // `you play a card [from exile]`: the land play or the spell cast of
    // one card (CR 305.1, 601.2a), one union of the two events.
    match super::recognize_card_played_event(cursor) {
        Ok(event) => {
            return reading
                .finish(cursor, event, BoundaryPolicy::Commit)
                .expect("a committed alternative always concludes");
        }
        Err(failure) => reading.reject(cursor, failure),
    }
    // `this creature or equipped creature attacks`: the source and the
    // attached creature as alternative subjects of one verb frame.
    match super::recognize_source_or_attached_occurrence(cursor, name_links, name_failure) {
        Ok(event) => {
            return reading
                .finish(cursor, event, BoundaryPolicy::Commit)
                .expect("a committed alternative always concludes");
        }
        Err(failure) => reading.reject(cursor, failure),
    }
    // The attached object as subject (`enchanted creature attacks or
    // blocks`): one subject with one or more verb frames.
    match super::recognize_attached_object_occurrence(cursor) {
        Ok(event) => {
            return reading
                .finish(cursor, event, BoundaryPolicy::Commit)
                .expect("a committed alternative always concludes");
        }
        Err(failure) => reading.reject(cursor, failure),
    }
    for reader in player_readers {
        match reader(cursor) {
            Ok(event) => {
                return reading
                    .finish(
                        cursor,
                        GenericTriggerEventNode::Local(event),
                        BoundaryPolicy::Commit,
                    )
                    .expect("a committed alternative always concludes");
            }
            Err(failure) => reading.reject(cursor, failure),
        }
    }
    // `you cycle SOURCE`: the player actor with the source as object, after
    // the player atoms (its established position).
    match super::recognize_source_cycled_event(cursor, name_links, name_failure) {
        Ok(event) => {
            return reading
                .finish(
                    cursor,
                    GenericTriggerEventNode::Local(event),
                    BoundaryPolicy::Commit,
                )
                .expect("a committed alternative always concludes");
        }
        Err(failure) => reading.reject(cursor, failure),
    }
    // `one or more COUNTERS are put on ...` reads counters, not a plural
    // object subject, so it is tried before the object-event frame.
    match super::recognize_counter_placement_event(cursor, name_links, name_failure) {
        Ok(event) => {
            return reading
                .finish(
                    cursor,
                    GenericTriggerEventNode::CounterPlacement(event),
                    BoundaryPolicy::Commit,
                )
                .expect("a committed alternative always concludes");
        }
        Err(failure) => reading.reject(cursor, failure),
    }
    // `a creature you control exploits a creature` (CR 702.110b): a singular
    // object subject performing a keyword action on a counterpart, claimed
    // once its verb is read.
    match super::recognize_object_action_event(cursor) {
        Ok(event) => {
            return reading
                .finish(
                    cursor,
                    GenericTriggerEventNode::ObjectAction(event),
                    BoundaryPolicy::Commit,
                )
                .expect("a committed alternative always concludes");
        }
        Err(failure) => reading.reject(cursor, failure),
    }
    // `a creature is exiled from the battlefield`, `one or more permanents
    // are returned to hand`: the passive of a zone-moving lemma, claimed
    // once its participle is read.
    match super::recognize_object_move_event(cursor) {
        Ok(event) => {
            return reading
                .finish(
                    cursor,
                    GenericTriggerEventNode::ObjectMove(event),
                    BoundaryPolicy::Commit,
                )
                .expect("a committed alternative always concludes");
        }
        // After the participle the complement is the move's own (`returned
        // to your hand`): its failure is the clause's.
        Err(failure) if super::object_move_complement_failure(&failure) => {
            return EventClauseAttempt::Committed(failure);
        }
        Err(failure) => reading.reject(cursor, failure),
    }
    // A plural `N or more` subject commits to the shared object-event frame;
    // a singular subject is claimed only when its verb frame is complete.
    let plural = super::quantified_plural_subject_starts(cursor);
    match super::recognize_object_event(cursor) {
        Ok(event) => {
            return reading
                .finish(
                    cursor,
                    GenericTriggerEventNode::Object(event),
                    BoundaryPolicy::Commit,
                )
                .expect("a committed alternative always concludes");
        }
        Err(failure) if plural => return EventClauseAttempt::Committed(failure),
        Err(failure) => reading.reject(cursor, failure),
    }
    // `When CONDITION,` (CR 603.8): a state trigger, tried after every
    // occurrence so that a known event is never reread as a state.
    match super::recognize_state_trigger_condition(cursor, name_links, name_failure) {
        Ok(condition) => {
            if let Some(outcome) = reading.finish(
                cursor,
                GenericTriggerEventNode::StateCondition(condition),
                BoundaryPolicy::Backtrack,
            ) {
                return outcome;
            }
        }
        Err(failure) => reading.reject(cursor, failure),
    }
    reading.unclaimed(cursor)
}

/// `SUBJECT or SUBJECT VERB-FRAME` (CR 603.2): each subject alternative
/// reads the same written verb frame with its own subject kind (the source's
/// event verbs, the per-object event frame of a quantified object), and the
/// alternatives become one flat `Compound` in written order. `None` when the
/// verb frame starts no alternative (nothing consumed); a frame that one
/// subject reads differently from another is an explicit failure.
fn read_subject_union_occurrence(
    cursor: &mut OracleTokenCursor<'_>,
    subjects: &PermanentDiedEventNode,
) -> MachineResult<Option<GenericTriggerEventNode>> {
    let verb_start = cursor.checkpoint();
    let object_subject =
        |predicate: &super::ObjectPredicate,
         controller: Option<ObjectControllerScope>,
         exclude_source: bool| super::QuantifiedEventSubjectNode {
            multiplicity: EventMultiplicity::PerObject,
            query: super::ObjectQueryNode {
                predicate: predicate.clone(),
                controller,
                exclude_source: false,
            },
            exclude_source,
        };
    // `deals [KIND] damage [to RECIPIENT]`: the shared damage clause, which
    // the source reads as its own damage atom and a quantified object as
    // its object-event damage frame (CR 120.1).
    let deals_at = cursor.peek().is_some_and(|raw| {
        super::is_verb_form(
            raw,
            super::VerbLemma::Deal,
            super::VerbForm::ThirdPersonSingular,
        )
    });
    // The verb must start a frame for every subject kind of the union.
    let starts = subjects.alternatives.iter().all(|branch| match branch {
        PermanentDiedEventBranchNode::Source(_) => deals_at || super::source_verb_starts(cursor),
        PermanentDiedEventBranchNode::Filtered {
            predicate,
            controller,
            exclude_source,
        } => super::object_event_frame_starts(
            cursor,
            &object_subject(predicate, *controller, *exclude_source),
        ),
    });
    if !starts {
        return Ok(None);
    }
    cursor.enter("trigger.envelope.subject-union");
    let mut members = Vec::new();
    let mut end = None;
    for branch in &subjects.alternatives {
        cursor.rollback(verb_start);
        let member = match branch {
            PermanentDiedEventBranchNode::Source(source) if deals_at => {
                let damage = super::recognize_source_damage_predicate(cursor, *source)?
                    .ok_or_else(|| cursor.fail("the source's damage clause after `deals`"))?;
                GenericTriggerEventNode::Local(damage)
            }
            PermanentDiedEventBranchNode::Source(source) => GenericTriggerEventNode::SourceEvent(
                super::recognize_source_event_predicate(cursor, *source)?,
            ),
            PermanentDiedEventBranchNode::Filtered {
                predicate,
                controller,
                exclude_source,
            } => GenericTriggerEventNode::Object(super::recognize_object_event_frame(
                cursor,
                object_subject(predicate, *controller, *exclude_source),
            )?),
        };
        cursor.enter("trigger.envelope.subject-union.shared-frame");
        let position = cursor.position();
        cursor.require(
            end.is_none_or(|end| end == position),
            "one verb frame read alike by every subject of the union",
        )?;
        end = Some(position);
        members.push(member);
    }
    Ok(Some(if members.len() == 1 {
        members.pop().expect("one subject member")
    } else {
        GenericTriggerEventNode::Compound(members)
    }))
}

/// `SUBJECTS enters|dies [the battlefield] [under CONTROLLER control]
/// [tapped|untapped] [or dies|enters]`, after the subject union.
fn read_permanent_transition(
    cursor: &mut OracleTokenCursor<'_>,
    kind: PermanentTransitionKind,
    subjects: &mut PermanentDiedEventNode,
) -> MachineResult<GenericTriggerEventNode> {
    cursor.enter("trigger.envelope.permanent-transition");
    let action = match kind {
        PermanentTransitionKind::Entered => "enters",
        PermanentTransitionKind::Died => "dies",
    };
    cursor.consume(action)?;
    let mut entry_state = None;
    let mut entering_controller = false;
    let mut origin = None;
    if kind == PermanentTransitionKind::Entered {
        cursor.enter("trigger.envelope.permanent-subject");
        if subjects.alternatives.iter().any(|branch| {
            matches!(branch, PermanentDiedEventBranchNode::Filtered { predicate, .. }
                if !predicate.has_nominal_head())
        }) {
            return Err(cursor.fail("an entering object subject with a nominal head"));
        }
        if cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("the"))
        {
            cursor.consume_phrase(&["the", "battlefield"])?;
        }
        // `from ZONE`: the origin the engine records on the entering
        // object. An owner-relative zone (`your graveyard`) would add an
        // ownership relation the entry matcher does not evaluate.
        if super::entry_origin_starts(cursor) {
            let entry_origin = super::recognize_entry_origin(cursor)?;
            cursor.enter("trigger.envelope.entry-origin-owner");
            cursor.require(
                !entry_origin.own,
                "an entry origin without an owner relation (`a graveyard`, `exile`)",
            )?;
            origin = Some(entry_origin);
        }
        if cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("under"))
        {
            let scope = recognize_entering_controller(cursor)?;
            for branch in &mut subjects.alternatives {
                let PermanentDiedEventBranchNode::Filtered { controller, .. } = branch else {
                    return Err(cursor
                        .fail("an entering controller qualifier on a filtered object subject"));
                };
                if controller.is_some() {
                    return Err(cursor.fail("one controller relation per event subject"));
                }
                *controller = Some(scope);
            }
            entering_controller = true;
        }
        entry_state = match cursor.peek() {
            Some(word) if word.eq_ignore_ascii_case("tapped") => Some(EntryStatePredicate::Tapped),
            Some(word) if word.eq_ignore_ascii_case("untapped") => {
                Some(EntryStatePredicate::Untapped)
            }
            _ => None,
        };
        if entry_state.is_some() {
            cursor.enter("trigger.envelope.entry-state");
            cursor.advance_to(cursor.position() + 1)?;
        }
    }
    // `enters or dies` / `dies or enters`: the other transition of the same
    // subjects as an alternative event.
    let mut union_kind = None;
    let other = match kind {
        PermanentTransitionKind::Entered => ("dies", PermanentTransitionKind::Died),
        PermanentTransitionKind::Died => ("enters", PermanentTransitionKind::Entered),
    };
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("or"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(other.0))
    {
        cursor.enter("trigger.envelope.transition-union");
        // `under your control` is the entering branch's post-event
        // controller; the subjects carry one pre-event controller relation
        // shared by both branches, so the union would leak it into `or dies`.
        cursor.require(
            !entering_controller && origin.is_none(),
            "an entering-controller scope or origin without a transition union (it binds only the entering branch)",
        )?;
        cursor.consume_phrase(&["or", other.0])?;
        union_kind = Some(other.1);
    }
    Ok(GenericTriggerEventNode::PermanentTransition {
        kind,
        subjects: subjects.clone(),
        entry_state,
        origin,
        union_kind,
        during_combat: false,
    })
}

/// Post-event control grammar; ObjectQuery continues to own pre-event
/// controller qualifiers. Combining the two controller scopes is rejected.
pub(in crate::oracle::canonical) fn recognize_entering_controller(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ObjectControllerScope> {
    cursor.enter("event.entering-controller.preposition");
    cursor.consume("under")?;
    cursor.enter("event.entering-controller.player");
    let scope = if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("your"))
    {
        cursor.consume("your")?;
        ObjectControllerScope::AbilityController
    } else {
        cursor.consume("an")?;
        let possessive = cursor
            .peek()
            .filter(|raw| {
                raw.eq_ignore_ascii_case("opponent's") || raw.eq_ignore_ascii_case("opponent’s")
            })
            .ok_or_else(|| cursor.fail("a represented entering-controller player scope"))?
            .to_string();
        cursor.consume(&possessive)?;
        ObjectControllerScope::OpponentOfAbilityController
    };
    cursor.enter("event.entering-controller.relation");
    cursor.consume("control")?;
    Ok(scope)
}

#[cfg(test)]
#[path = "event_clause_reader_tests.rs"]
mod tests;
