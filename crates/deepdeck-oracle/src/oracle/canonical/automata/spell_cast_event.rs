use super::super::{MachineFailure, MachineResult, OracleTokenCursor, parse_ordinal_word};
use super::{
    CastHistoryPeriod, EventActorScope, ObjectKind, ObjectPredicate, SpellCastQueryNode,
    TriggeringPlayerBinding, object_predicate_uses_x, recognize_ordinal_atom,
    try_recognize_event_actor_scope,
};

/// Compatibility name for existing cast consumers. The subject parser and
/// scope value are shared by all actor-bearing event atoms.
pub(in crate::oracle::canonical) type SpellCastEventCaster = EventActorScope;

/// V1 binds the ordinal only to the caster's unfiltered spell history.
/// A filtered ordinal needs a separately proved history-count contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum SpellCastOrdinalBasis {
    AllSpellsByCasterThisTurn,
    MatchingSpellsByCasterThisTurn,
}

/// Each consumer declares the history semantics its lowerer can preserve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum SpellCastOrdinalSupport {
    UnfilteredOrdinalsOnly,
    MatchingSpellOrdinals,
}

/// Whose spells the ordinal counts (CR 601.2i): the event's caster's own
/// spells this turn (`your second spell each turn`), or every spell of the
/// turn whoever cast it (`the fourth spell of a turn is cast`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum SpellCastOrdinalScope {
    Caster,
    Turn,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct SpellCastEventOrdinal {
    pub value: i64,
    pub basis: SpellCastOrdinalBasis,
    pub scope: SpellCastOrdinalScope,
    /// The period the ordinal counts spells in (`each turn` or `of the
    /// game`), shared with cast-history conditions.
    pub period: CastHistoryPeriod,
    /// `each opponent casts their first spell of the game`: the caster is
    /// every member of the population, each counting their own spells. With
    /// a game period each member's ordinal spell is cast at most once, so
    /// the pattern occurs at most once per member.
    pub each_caster: bool,
}

impl SpellCastEventOrdinal {
    /// Whether the pattern occurs at most once for each member of its caster
    /// population: a distributive caster whose own ordinal spell of the game
    /// is observed (`each opponent casts their first spell of the game`).
    pub(in crate::oracle::canonical) fn once_per_caster(&self) -> bool {
        self.each_caster
            && self.period == CastHistoryPeriod::Game
            && self.scope == SpellCastOrdinalScope::Caster
    }
}

/// One object or player a cast spell targets (CR 115.1, 601.2c).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum SpellTargetNode {
    /// `this creature`, the ability source.
    Source,
    /// A player in a relation to the ability controller.
    Player(EventActorScope),
    /// A permanent matching the shared object query.
    Permanent(super::ObjectQueryNode),
}

/// `from ZONE` / `from anywhere other than your hand`: the zone the spell
/// was cast from (CR 601.2a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct SpellOriginNode {
    /// Runtime zone name: `hand`, `graveyard`, `exile`, `library`.
    pub zone: &'static str,
    /// `anywhere other than ZONE`.
    pub excluded: bool,
    /// `your ZONE`: the spell's owner is the ability controller.
    pub own_zone: bool,
}

/// `during your turn` / `during an opponent's turn` (CR 500.1): the shared
/// event modifier of `event_modifiers.rs`.
pub(in crate::oracle::canonical) type SpellTurnNode = super::EventTurnOwner;

/// A fact of the cast record of the observed spell, beyond its
/// characteristics (CR 601.2b-f): what its caster chose or paid while
/// casting it, and where the card came from. Each is a field of the one
/// cast pattern, matched on the record's decisions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum SpellCastRecordFact {
    /// `a kicked spell` (CR 702.33d): a kicker cost was paid.
    Kicked,
    /// `a prepared spell`: the cast copy of a prepared permanent's spell.
    Prepared,
    /// `for its spectacle cost`, `using teamwork`: the shared cast choice
    /// of the condition grammar (`CastChoice`).
    Choice(super::CastChoice),
    /// `that is[n't] from your starting deck`: the shared object relation
    /// `FromStartingDeck` of the ability controller, read on the cast card
    /// (`true` when it is from that deck).
    FromStartingDeck(bool),
    /// `another SPELL` (CR 109.2): the cast card is not the ability source
    /// itself (a source cast from the command zone does not observe its own
    /// cast as another spell).
    OtherThanSource,
}

/// `that targets [only] T [or T]...`: the spell's targets (CR 115.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct SpellTargetsNode {
    /// `only`: every target is one of the alternatives.
    pub only: bool,
    /// `only a single`: the spell has exactly one distinct target object
    /// (CR 115.1, 115.3), which is the sole permanent alternative.
    pub single: bool,
    pub alternatives: Vec<SpellTargetNode>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct SpellCastEventNode {
    pub caster: SpellCastEventCaster,
    pub query: SpellCastQueryNode,
    pub ordinal: Option<SpellCastEventOrdinal>,
    pub triggering_player: TriggeringPlayerBinding,
    /// `cast this spell`: the cast spell is the ability source itself
    /// (CR 601.2i), observed from the stack.
    pub source_spell: bool,
    /// `cast or copy`: the same spell predicate also observes a copy of a
    /// spell (CR 707.10), a distinct event of the same lemma family.
    pub also_copy: bool,
    /// `cast or cycle SOURCE`: the source card is also observed when its
    /// controller cycles it (CR 702.29), a distinct event sharing the actor
    /// and the source object.
    pub also_cycle: bool,
    /// `that targets …`: a predicate on the spell's targets.
    pub targets: Option<SpellTargetsNode>,
    pub origin: Option<SpellOriginNode>,
    pub turn: Option<SpellTurnNode>,
    /// `during combat` (CR 506.1): the spell is cast in the combat phase of
    /// any player's turn.
    pub during_combat: bool,
    /// The cast-record facts the pattern requires, in written order.
    pub record: Vec<SpellCastRecordFact>,
}

pub(in crate::oracle::canonical) enum SpellCastEventAttempt {
    NotClaimed,
    Unpromoted(MachineFailure),
    Recognized(SpellCastEventNode),
}

#[derive(Clone, Copy)]
enum SpellCastEventState {
    Subject,
    Cast,
    Determiner,
    Ordinal,
    Query,
    Period,
    Complete,
}

#[derive(Default)]
struct SpellCastEventFrame {
    caster: Option<SpellCastEventCaster>,
    query: Option<SpellCastQueryNode>,
    ordinal: Option<SpellCastEventOrdinal>,
    source_spell: bool,
    also_copy: bool,
    also_cycle: bool,
    targets: Option<SpellTargetsNode>,
    origin: Option<SpellOriginNode>,
    turn: Option<SpellTurnNode>,
    during_combat: bool,
    /// The turn owner was written distributively (`during each opponent's
    /// turn`), which names the turn as the ordinal's counting period.
    distributive_turn: bool,
    /// `each opponent casts ...`: the caster population is distributive; only
    /// an ordinal of the game makes each member's occurrence single.
    each_caster: bool,
    record: Vec<SpellCastRecordFact>,
}

/// Splits the cast-record statuses (`kicked`, `prepared`) off a spell
/// query's top-level conjunction: the shared object predicate reads them as
/// permanent designations (CR 702.33d), which a spell on the stack does not
/// carry; the cast pattern reads them on the cast record instead. A status
/// nested under a union or negation stays in the predicate: a kicked status
/// is admitted on spells and the engine reads the same kick record there
/// (`cast_spell_filter_supported`); a prepared one fails its spell-domain
/// check explicitly.
fn split_cast_record_status(
    predicate: ObjectPredicate,
) -> (ObjectPredicate, Vec<SpellCastRecordFact>) {
    let fact = |predicate: &ObjectPredicate| match predicate {
        ObjectPredicate::Designation(super::PermanentDesignation::Kicked) => {
            Some(SpellCastRecordFact::Kicked)
        }
        ObjectPredicate::Designation(super::PermanentDesignation::Prepared) => {
            Some(SpellCastRecordFact::Prepared)
        }
        // The origin of the cast card (`that isn't from your starting
        // deck`), from the shared relative clause. Another player's starting
        // deck stays in the predicate, which the spell filter refuses.
        ObjectPredicate::Relation(super::ObjectRelation::FromStartingDeck(
            super::DeparturePlayer::AbilityController,
        )) => Some(SpellCastRecordFact::FromStartingDeck(true)),
        ObjectPredicate::Not(operand) => match operand.as_ref() {
            ObjectPredicate::Relation(super::ObjectRelation::FromStartingDeck(
                super::DeparturePlayer::AbilityController,
            )) => Some(SpellCastRecordFact::FromStartingDeck(false)),
            _ => None,
        },
        _ => None,
    };
    match predicate {
        ObjectPredicate::Intersection(operands) => {
            let mut facts = Vec::new();
            let mut rest = Vec::new();
            for operand in operands {
                match fact(&operand) {
                    Some(found) => facts.push(found),
                    None => rest.push(operand),
                }
            }
            let rest = match rest.len() {
                0 => ObjectPredicate::ObjectKind(ObjectKind::Spell),
                1 => rest.remove(0),
                _ => ObjectPredicate::Intersection(rest),
            };
            (rest, facts)
        }
        predicate => match fact(&predicate) {
            Some(found) => (ObjectPredicate::ObjectKind(ObjectKind::Spell), vec![found]),
            None => (predicate, Vec::new()),
        },
    }
}

/// `for its MODE cost` (CR 118.9): the alternative cost of a casting
/// keyword the spell was cast for, read by the shared cast-choice
/// vocabulary; `using teamwork` (CR 702.194): its paid teamwork cost. A
/// mode outside the vocabulary fails at its own word.
fn recognize_cast_choice_tail(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<SpellCastRecordFact>> {
    if peek_word(cursor, 0, "for") && peek_word(cursor, 1, "its") && peek_word(cursor, 3, "cost") {
        cursor.enter("event.spell-cast.alternative-cost");
        cursor.consume_phrase(&["for", "its"])?;
        let word = cursor.peek().unwrap_or_default().to_string();
        let mode = super::AlternativeCastMode::from_word(&word).ok_or_else(|| {
            cursor.fail(&format!(
                "a casting keyword whose alternative cost the cast record keeps; `{word}` is not one"
            ))
        })?;
        cursor.consume(&word)?;
        cursor.consume("cost")?;
        return Ok(Some(SpellCastRecordFact::Choice(
            super::CastChoice::AlternativeMode(mode),
        )));
    }
    if peek_word(cursor, 0, "using") && peek_word(cursor, 1, "teamwork") {
        cursor.enter("event.spell-cast.teamwork");
        cursor.consume_phrase(&["using", "teamwork"])?;
        return Ok(Some(SpellCastRecordFact::Choice(
            super::CastChoice::Teamwork,
        )));
    }
    Ok(None)
}

/// Reads `from [your|a] ZONE` or `from anywhere other than your hand`.
fn recognize_spell_origin(
    cursor: &mut OracleTokenCursor<'_>,
    third_person_caster: bool,
) -> MachineResult<SpellOriginNode> {
    cursor.enter("event.spell-cast.origin");
    cursor.consume("from")?;
    let excluded = peek_word(cursor, 0, "anywhere");
    if excluded {
        cursor.consume_phrase(&["anywhere", "other", "than"])?;
    }
    cursor.enter("event.spell-cast.origin-owner");
    let own_zone = peek_word(cursor, 0, "your");
    if own_zone {
        cursor.consume("your")?;
    } else if peek_word(cursor, 0, "a") {
        cursor.consume("a")?;
    } else if peek_word(cursor, 0, "their") {
        // `a player casts a spell from their hand`: the caster's own zone,
        // anaphoric to a third-person caster (no relation to the ability
        // controller is written).
        cursor.require(
            third_person_caster,
            "`their` zone owner after a third-person caster",
        )?;
        cursor.consume("their")?;
    }
    cursor.enter("event.spell-cast.origin-zone");
    let zone = match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
        Some("hand") => "hand",
        Some("graveyard") => "graveyard",
        Some("exile") => "exile",
        Some("library") => "library",
        _ => return Err(cursor.fail("hand, graveyard, exile or library")),
    };
    let raw = cursor.peek().expect("checked zone").to_string();
    cursor.consume(&raw)?;
    Ok(SpellOriginNode {
        zone,
        excluded,
        own_zone,
    })
}

/// The offset of the `or` that starts another occurrence with its own
/// subject after a cast (`casts a spell or a creature attacks`, CR 603.2):
/// an indefinite subject whose first finite word is an object event verb.
/// The noun query of the cast ends before it; any other `or` belongs to
/// the query (`an instant or a sorcery spell`).
fn next_occurrence_offset(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    const EVENT_VERBS: [&str; 7] = [
        "attacks", "becomes", "blocks", "deals", "dies", "enters", "leaves",
    ];
    let clause_end = |raw: &str| matches!(raw, "," | "." | "\"") || raw.eq_ignore_ascii_case("or");
    let mut offset = 0;
    while let Some(raw) = cursor.peek_ahead(offset) {
        if matches!(raw, "," | ".") || peek_word(cursor, offset, "that") {
            return None;
        }
        if raw.eq_ignore_ascii_case("or")
            && ["a", "an", "another"]
                .iter()
                .any(|article| peek_word(cursor, offset + 1, article))
        {
            let mut next = offset + 2;
            while let Some(word) = cursor.peek_ahead(next).filter(|word| !clause_end(word)) {
                if peek_word(cursor, next, "that") {
                    break;
                }
                if EVENT_VERBS
                    .iter()
                    .any(|verb| word.eq_ignore_ascii_case(verb))
                {
                    return Some(offset);
                }
                next += 1;
            }
        }
        offset += 1;
    }
    None
}

fn peek_word(cursor: &OracleTokenCursor<'_>, offset: usize, word: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
}

/// Reads `that targets [only] T (or T)*` after a spell query: each target is
/// the source, a player relation, or a permanent through the shared query.
/// `that targets only a single PERMANENT` is the single-target form: one
/// permanent alternative through the shared query, and exactly one distinct
/// target (`single` requires `only`; `targets a single` fails explicitly).
fn recognize_spell_targets(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<SpellTargetsNode> {
    cursor.enter("event.spell-cast.targets");
    cursor.consume_phrase(&["that", "targets"])?;
    let only = peek_word(cursor, 0, "only");
    if only {
        cursor.consume("only")?;
    }
    if only && peek_word(cursor, 0, "a") && peek_word(cursor, 1, "single") {
        cursor.enter("event.spell-cast.target.single");
        cursor.consume_phrase(&["a", "single"])?;
        let target = SpellTargetNode::Permanent(super::recognize_object_query(cursor)?);
        return Ok(SpellTargetsNode {
            only,
            single: true,
            alternatives: vec![target],
        });
    }
    let mut alternatives = Vec::new();
    loop {
        cursor.enter("event.spell-cast.target");
        // `this creature` or the source's printed name (`a spell that
        // targets Brigone`), through the installed name links.
        let target = if peek_word(cursor, 0, "this") || super::current_source_name_at(cursor) {
            let names = cursor.source_names().to_vec();
            super::recognize_source_reference(cursor, &names, None)?;
            SpellTargetNode::Source
        } else if let Some(player) = super::try_recognize_event_actor_scope(cursor)? {
            SpellTargetNode::Player(player)
        } else {
            let article = cursor
                .peek()
                .filter(|raw| raw.eq_ignore_ascii_case("a") || raw.eq_ignore_ascii_case("an"))
                .ok_or_else(|| cursor.fail("`this PERMANENT`, a player, or `a PERMANENT`"))?
                .to_string();
            cursor.consume(&article)?;
            SpellTargetNode::Permanent(super::recognize_object_query(cursor)?)
        };
        alternatives.push(target);
        if peek_word(cursor, 0, "or") {
            cursor.consume("or")?;
            continue;
        }
        return Ok(SpellTargetsNode {
            only,
            single: false,
            alternatives,
        });
    }
}

/// The enclosing ability owns the trigger word and separator. This wrapper
/// transactionally composes that envelope with the shared event atom.
pub(in crate::oracle::canonical) fn try_recognize_spell_cast_event(
    cursor: &mut OracleTokenCursor<'_>,
) -> SpellCastEventAttempt {
    let checkpoint = cursor.checkpoint();
    cursor.enter("event.spell-cast.trigger");
    let Some(raw) = cursor
        .peek()
        .filter(|raw| raw.eq_ignore_ascii_case("when") || raw.eq_ignore_ascii_case("whenever"))
    else {
        cursor.rollback(checkpoint);
        return SpellCastEventAttempt::NotClaimed;
    };
    let trigger = raw.to_string();
    if let Err(failure) = cursor.consume(&trigger) {
        return SpellCastEventAttempt::Unpromoted(failure);
    }
    // The generic cast pattern counts matching spells by the caster this
    // turn; each consumer checks the ordinal basis its lowering preserves.
    match recognize_optional_spell_cast_event_atom(
        cursor,
        SpellCastOrdinalSupport::MatchingSpellOrdinals,
    ) {
        Ok(Some(node)) => {
            cursor.enter("event.spell-cast.separator");
            match cursor.consume(",") {
                Ok(_) => SpellCastEventAttempt::Recognized(node),
                Err(failure) => SpellCastEventAttempt::Unpromoted(failure),
            }
        }
        Ok(None) => {
            cursor.rollback(checkpoint);
            SpellCastEventAttempt::NotClaimed
        }
        Err(failure) => SpellCastEventAttempt::Unpromoted(failure),
    }
}

/// One reader for caster, action, ObjectQuery, ordinal and period. Strict
/// callers already own their family envelope and project the returned node
/// only after checking all properties supported by their own lowerer.
pub(in crate::oracle::canonical) fn recognize_spell_cast_event_atom(
    cursor: &mut OracleTokenCursor<'_>,
    ordinal_support: SpellCastOrdinalSupport,
) -> MachineResult<SpellCastEventNode> {
    recognize_optional_spell_cast_event_atom(cursor, ordinal_support)?
        .ok_or_else(|| cursor.fail("a supported spell-cast event atom"))
}

/// The cast clause after the trigger word, without the envelope separator.
/// `Ok(None)` when no actor-cast clause starts at the cursor.
pub(in crate::oracle::canonical) fn recognize_optional_spell_cast_event_atom(
    cursor: &mut OracleTokenCursor<'_>,
    ordinal_support: SpellCastOrdinalSupport,
) -> MachineResult<Option<SpellCastEventNode>> {
    read_spell_cast_event_atom(cursor, ordinal_support, None)
}

/// The cast clause of a caster written earlier (`you play a land or cast a
/// spell`, CR 603.2): the same atom from its verb, with the supplied caster
/// as the subject. `Ok(None)` when no `cast` verb starts at the cursor.
pub(in crate::oracle::canonical) fn recognize_spell_cast_event_with_caster(
    cursor: &mut OracleTokenCursor<'_>,
    caster: SpellCastEventCaster,
    ordinal_support: SpellCastOrdinalSupport,
) -> MachineResult<Option<SpellCastEventNode>> {
    read_spell_cast_event_atom(cursor, ordinal_support, Some(caster))
}

fn read_spell_cast_event_atom(
    cursor: &mut OracleTokenCursor<'_>,
    ordinal_support: SpellCastOrdinalSupport,
    supplied_caster: Option<SpellCastEventCaster>,
) -> MachineResult<Option<SpellCastEventNode>> {
    let mut state = if supplied_caster.is_some() {
        SpellCastEventState::Cast
    } else {
        SpellCastEventState::Subject
    };
    let mut frame = SpellCastEventFrame {
        caster: supplied_caster,
        ..SpellCastEventFrame::default()
    };
    loop {
        state = match state {
            SpellCastEventState::Subject => {
                cursor.enter("event.spell-cast.caster");
                // `each opponent casts their first spell of the game`: every
                // opponent as the caster, each with their own spell history.
                if peek_word(cursor, 0, "each")
                    && peek_word(cursor, 1, "opponent")
                    && peek_word(cursor, 2, "casts")
                {
                    cursor.enter("event.spell-cast.caster.distributive");
                    cursor.consume_phrase(&["each", "opponent"])?;
                    frame.caster = Some(SpellCastEventCaster::Opponent);
                    frame.each_caster = true;
                    SpellCastEventState::Cast
                } else {
                    frame.caster = try_recognize_event_actor_scope(cursor)?;
                    if frame.caster.is_none() {
                        // `the fourth spell of a turn is cast`: the passive of
                        // the same cast event, without a written caster.
                        return recognize_turn_ordinal_cast(cursor);
                    }
                    SpellCastEventState::Cast
                }
            }
            SpellCastEventState::Cast => {
                cursor.enter("event.spell-cast.action");
                if !cursor.peek().is_some_and(|raw| {
                    raw.eq_ignore_ascii_case("cast") || raw.eq_ignore_ascii_case("casts")
                }) {
                    return Ok(None);
                }
                cursor.consume(if frame.caster == Some(SpellCastEventCaster::Controller) {
                    "cast"
                } else {
                    "casts"
                })?;
                // `cast or cycle SOURCE` (CR 702.29): the cycling event of
                // the same actor and the same source card.
                let cycle = if frame.caster == Some(SpellCastEventCaster::Controller) {
                    "cycle"
                } else {
                    "cycles"
                };
                if peek_word(cursor, 0, "or") && peek_word(cursor, 1, cycle) {
                    cursor.enter("event.spell-cast.cycle-union");
                    cursor.consume_phrase(&["or", cycle])?;
                    frame.also_cycle = true;
                } else if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("or"))
                    && cursor.peek_ahead(1).is_some_and(|raw| {
                        raw.eq_ignore_ascii_case("copy") || raw.eq_ignore_ascii_case("copies")
                    })
                {
                    cursor.enter("event.spell-cast.copy-union");
                    let copy = cursor.peek_ahead(1).expect("checked verb").to_string();
                    cursor.consume_phrase(&["or", &copy])?;
                    frame.also_copy = true;
                }
                SpellCastEventState::Determiner
            }
            SpellCastEventState::Determiner => {
                cursor.enter("event.spell-cast.object-head");
                if frame.also_cycle {
                    // Only the source card is both cast and cycled.
                    cursor.enter("event.spell-cast.cycle-union.source");
                    cursor.require(
                        frame.caster == Some(SpellCastEventCaster::Controller)
                            && (super::current_source_name_at(cursor)
                                || (peek_word(cursor, 0, "this")
                                    && !peek_word(cursor, 1, "spell"))),
                        "the source card its owner casts or cycles (`you cast or cycle this card`)",
                    )?;
                    let names = cursor.source_names().to_vec();
                    super::recognize_source_reference(cursor, &names, None)?;
                    frame.source_spell = true;
                    frame.query = Some(SpellCastQueryNode {
                        predicate: ObjectPredicate::ObjectKind(ObjectKind::Spell),
                        caster: None,
                    });
                    SpellCastEventState::Complete
                } else if cursor.peek().is_some_and(|raw| {
                    raw.eq_ignore_ascii_case("a") || raw.eq_ignore_ascii_case("an")
                }) {
                    let article = cursor.peek().expect("checked article").to_string();
                    cursor.consume(&article)?;
                    SpellCastEventState::Query
                } else if peek_word(cursor, 0, "another") && !frame.also_copy {
                    // `another SPELL` (CR 109.2): a fact of the cast record,
                    // the cast card being other than the ability source.
                    cursor.consume("another")?;
                    frame.record.push(SpellCastRecordFact::OtherThanSource);
                    SpellCastEventState::Query
                } else if ((cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("this"))
                    && cursor
                        .peek_ahead(1)
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("spell")))
                    || super::current_source_name_at(cursor))
                    && frame.caster == Some(SpellCastEventCaster::Controller)
                    && !frame.also_copy
                {
                    // `When you cast this spell` or `When you cast NAME`:
                    // the source itself, named through the installed links.
                    cursor.enter("event.spell-cast.source-spell");
                    if super::current_source_name_at(cursor) {
                        let names = cursor.source_names().to_vec();
                        super::recognize_source_reference(cursor, &names, None)?;
                    } else {
                        cursor.consume_phrase(&["this", "spell"])?;
                    }
                    frame.source_spell = true;
                    frame.query = Some(SpellCastQueryNode {
                        predicate: ObjectPredicate::ObjectKind(ObjectKind::Spell),
                        caster: None,
                    });
                    // `When you cast this spell from your hand` (CR 601.2a):
                    // the cast record's origin, the same field as any cast.
                    if peek_word(cursor, 0, "from") {
                        frame.origin = Some(recognize_spell_origin(cursor, false)?);
                    }
                    SpellCastEventState::Complete
                } else {
                    cursor.enter("event.spell-cast.ordinal-owner");
                    cursor.consume(if frame.caster == Some(SpellCastEventCaster::Controller) {
                        "your"
                    } else {
                        "their"
                    })?;
                    SpellCastEventState::Ordinal
                }
            }
            SpellCastEventState::Ordinal => {
                let value = recognize_ordinal_atom(cursor)?;
                cursor.enter("event.spell-cast.ordinal-value");
                cursor.require(
                    value > 0 && i32::try_from(value).is_ok(),
                    "a positive runtime spell-cast ordinal",
                )?;
                frame.ordinal = Some(SpellCastEventOrdinal {
                    value,
                    basis: SpellCastOrdinalBasis::AllSpellsByCasterThisTurn,
                    scope: SpellCastOrdinalScope::Caster,
                    period: CastHistoryPeriod::Turn,
                    each_caster: frame.each_caster,
                });
                SpellCastEventState::Query
            }
            SpellCastEventState::Query => {
                // The engine binds a source-relative comparison amount each
                // time the event is matched (`bind_source_relative_filter`).
                let mut recognized = match next_occurrence_offset(cursor) {
                    Some(offset) => {
                        let end = cursor.position() + offset;
                        cursor.limited(end, |cursor| {
                            super::recognize_object_noun_query(
                                cursor,
                                super::ObjectQueryContext::SOURCE_BOUND_EVENT,
                            )
                        })?
                    }
                    None => super::recognize_object_noun_query(
                        cursor,
                        super::ObjectQueryContext::SOURCE_BOUND_EVENT,
                    )?,
                };
                // `that isn't from your starting deck`: the shared card-origin
                // relation, which the cast record evaluates for the ability
                // controller's own starting deck only.
                let origin = recognized.take_card_origin();
                if let Some(origin) = &origin {
                    cursor.enter("event.spell-cast.starting-deck-player");
                    cursor.require(
                        split_cast_record_status(origin.clone()).1.len() == 1,
                        "the ability controller's starting deck (`your starting deck`)",
                    )?;
                }
                let mut query = recognized.into_spell_cast_query(cursor)?;
                if let Some(origin) = origin {
                    // One more member of the top-level conjunction, where
                    // the cast-record split reads it.
                    query.predicate = match query.predicate {
                        ObjectPredicate::Intersection(mut operands) => {
                            operands.push(origin);
                            ObjectPredicate::Intersection(operands)
                        }
                        other => ObjectPredicate::Intersection(vec![other, origin]),
                    };
                }
                // `a kicked spell`, `a prepared spell`: facts of the cast
                // record, not characteristics of the spell.
                let (predicate, facts) = split_cast_record_status(query.predicate);
                query.predicate = predicate;
                frame.record.extend(facts);
                cursor.enter("event.spell-cast.caster-identity");
                cursor.require(
                    query.caster.is_none(),
                    "one caster relation, supplied by the event subject",
                )?;
                cursor.enter("event.spell-cast.spell-domain");
                cursor.require(
                    query.predicate.is_in_domain(ObjectKind::Spell),
                    "an explicit spell-domain ObjectQuery",
                )?;
                cursor.enter("event.spell-cast.predicate-binding");
                cursor.require(
                    !object_predicate_uses_x(&query.predicate),
                    "an event predicate without an undeclared numeric producer",
                )?;
                if let Some(ordinal) = &mut frame.ordinal {
                    cursor.enter("event.spell-cast.ordinal-basis");
                    if query.predicate != ObjectPredicate::ObjectKind(ObjectKind::Spell) {
                        cursor.require(
                            ordinal_support == SpellCastOrdinalSupport::MatchingSpellOrdinals,
                            "an unfiltered ordinal over all spells cast by this event's caster; filtered spell ordinals are not represented",
                        )?;
                        ordinal.basis = SpellCastOrdinalBasis::MatchingSpellsByCasterThisTurn;
                    }
                }
                // `an Equipment spell or a spell that targets ...`: a branch
                // that is the whole spell domain is meaningful only with its
                // own trailing relative clause, so that clause is local to
                // the last branch, not a qualifier of the whole union. The
                // event has one spell predicate and one target relation in
                // conjunction; the branch-local scope is refused.
                if peek_word(cursor, 0, "that")
                    && matches!(&query.predicate, ObjectPredicate::Union(branches)
                        if branches.contains(&ObjectPredicate::ObjectKind(ObjectKind::Spell)))
                {
                    cursor.enter("event.spell-cast.qualifier-scope");
                    return Err(cursor.fail(
                        "a relative clause qualifying the whole spell query, not one coordinated branch",
                    ));
                }
                // `that has KEYWORD`: the shared keyword vocabulary as one more
                // conjunct of the spell predicate (the card's own keywords).
                if peek_word(cursor, 0, "that") && peek_word(cursor, 1, "has") {
                    cursor.enter("event.spell-cast.keyword");
                    cursor.consume_phrase(&["that", "has"])?;
                    let keyword = super::recognize_parameterless_keyword(cursor)?;
                    query.predicate = ObjectPredicate::Intersection(vec![
                        query.predicate,
                        ObjectPredicate::HasKeyword(keyword),
                    ]);
                }
                frame.query = Some(query);
                if peek_word(cursor, 0, "that") && peek_word(cursor, 1, "targets") {
                    frame.targets = Some(recognize_spell_targets(cursor)?);
                }
                if peek_word(cursor, 0, "from") {
                    let third_person = frame.caster != Some(SpellCastEventCaster::Controller);
                    frame.origin = Some(recognize_spell_origin(cursor, third_person)?);
                }
                if peek_word(cursor, 0, "during") && peek_word(cursor, 1, "combat") {
                    cursor.enter("event.spell-cast.during-combat");
                    cursor.consume_phrase(&["during", "combat"])?;
                    frame.during_combat = true;
                } else if peek_word(cursor, 0, "during") {
                    let (owner, distributive) = super::recognize_turn_owner_period(cursor)?;
                    frame.turn = Some(owner);
                    frame.distributive_turn = distributive;
                }
                if let Some(fact) = recognize_cast_choice_tail(cursor)? {
                    frame.record.push(fact);
                }
                cursor.enter("event.spell-cast.record-distinct");
                cursor.require(
                    frame
                        .record
                        .iter()
                        .enumerate()
                        .all(|(index, fact)| !frame.record[..index].contains(fact)),
                    "each cast-record fact at most once",
                )?;
                if frame.ordinal.is_some() {
                    SpellCastEventState::Period
                } else {
                    SpellCastEventState::Complete
                }
            }
            SpellCastEventState::Period => {
                cursor.enter("event.spell-cast.ordinal-period");
                // `your first spell during each opponent's turn`: the
                // distributive turn owner already names the counting period
                // of the ordinal, the turn (CR 500.1).
                // `in a turn` names the same period as `each turn`.
                if peek_word(cursor, 0, "in") {
                    cursor.consume_phrase(&["in", "a", "turn"])?;
                } else if peek_word(cursor, 0, "of")
                    && peek_word(cursor, 1, "the")
                    && peek_word(cursor, 2, "game")
                    && !frame.distributive_turn
                {
                    // `their first spell of the game`: the caster's spells
                    // since the game began (CR 601.2i).
                    cursor.consume_phrase(&["of", "the", "game"])?;
                    if let Some(ordinal) = &mut frame.ordinal {
                        ordinal.period = CastHistoryPeriod::Game;
                    }
                } else if !(frame.distributive_turn && !peek_word(cursor, 0, "each")) {
                    cursor.consume_phrase(&["each", "turn"])?;
                }
                SpellCastEventState::Complete
            }
            SpellCastEventState::Complete => {
                // `each opponent casts a spell` is the occurrence `an
                // opponent casts a spell`, written for a population whose
                // members each cast once: only their ordinal spell of the
                // game makes the distributive reading single.
                if frame.each_caster {
                    cursor.enter("event.spell-cast.caster.distributive-ordinal");
                    cursor.require(
                        frame
                            .ordinal
                            .as_ref()
                            .is_some_and(SpellCastEventOrdinal::once_per_caster),
                        "an ordinal spell of the game for a distributive caster (`each opponent casts their first spell of the game`)",
                    )?;
                }
                cursor.enter("event.spell-cast.complete");
                return Ok(Some(SpellCastEventNode {
                    caster: cursor.require_value(frame.caster, "a typed event caster")?,
                    query: cursor.require_value(frame.query, "a typed spell query")?,
                    ordinal: frame.ordinal,
                    triggering_player: TriggeringPlayerBinding,
                    source_spell: frame.source_spell,
                    also_copy: frame.also_copy,
                    also_cycle: frame.also_cycle,
                    targets: frame.targets,
                    origin: frame.origin,
                    turn: frame.turn,
                    during_combat: frame.during_combat,
                    record: frame.record,
                }));
            }
        };
    }
}

/// `the ORDINAL [QUERY] spell of a turn is cast` (CR 601.2i): the passive
/// cast event without a written caster. The ordinal counts every spell of
/// the turn that satisfies the same spell query, whoever cast it; the
/// observed spell is that one. `Ok(None)` (nothing consumed) unless the
/// definite ordinal and the `of a turn` period are written in this clause.
fn recognize_turn_ordinal_cast(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<SpellCastEventNode>> {
    let ordinal = peek_word(cursor, 0, "the")
        .then(|| cursor.peek_ahead(1).and_then(parse_ordinal_word))
        .flatten();
    let Some(value) = ordinal else {
        return Ok(None);
    };
    let period = (2..)
        .map_while(|offset| cursor.peek_ahead(offset).map(|raw| (offset, raw)))
        .take_while(|(_, raw)| !matches!(*raw, "," | "." | ";"))
        .map(|(offset, _)| offset)
        .find(|offset| {
            ["of", "a", "turn"]
                .iter()
                .enumerate()
                .all(|(index, word)| peek_word(cursor, offset + index, word))
        });
    let Some(period) = period else {
        return Ok(None);
    };
    cursor.enter("event.spell-cast.turn-ordinal");
    cursor.consume("the")?;
    let raw = cursor.peek().unwrap_or_default().to_string();
    cursor.consume(&raw)?;
    cursor.enter("event.spell-cast.ordinal-value");
    cursor.require(
        value > 0 && i32::try_from(value).is_ok(),
        "a positive runtime spell-cast ordinal",
    )?;
    cursor.enter("event.spell-cast.turn-ordinal.query");
    let end = cursor.position() + period - 2;
    let recognized = cursor.bounded(end, |cursor| {
        super::recognize_object_noun_query(cursor, super::ObjectQueryContext::SOURCE_BOUND_EVENT)
    })?;
    let query = recognized.into_spell_cast_query(cursor)?;
    cursor.enter("event.spell-cast.turn-ordinal.domain");
    cursor.require(
        query.caster.is_none()
            && query.predicate.is_in_domain(ObjectKind::Spell)
            && !object_predicate_uses_x(&query.predicate),
        "an explicit spell-domain query without a caster relation",
    )?;
    cursor.enter("event.spell-cast.turn-ordinal.period");
    cursor.consume_phrase(&["of", "a", "turn"])?;
    cursor.enter("event.spell-cast.turn-ordinal.passive");
    cursor.consume("is")?;
    cursor.consume("cast")?;
    let basis = if query.predicate == ObjectPredicate::ObjectKind(ObjectKind::Spell) {
        SpellCastOrdinalBasis::AllSpellsByCasterThisTurn
    } else {
        SpellCastOrdinalBasis::MatchingSpellsByCasterThisTurn
    };
    cursor.enter("event.spell-cast.complete");
    Ok(Some(SpellCastEventNode {
        caster: SpellCastEventCaster::AnyPlayer,
        query,
        ordinal: Some(SpellCastEventOrdinal {
            value,
            basis,
            scope: SpellCastOrdinalScope::Turn,
            period: CastHistoryPeriod::Turn,
            each_caster: false,
        }),
        triggering_player: TriggeringPlayerBinding,
        source_spell: false,
        also_copy: false,
        also_cycle: false,
        targets: None,
        origin: None,
        turn: None,
        during_combat: false,
        record: Vec::new(),
    }))
}

#[cfg(test)]
#[path = "spell_cast_event_tests.rs"]
mod tests;
