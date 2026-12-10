//! The targeting frame of `become` (CR 115.1, 603.2): `SUBJECT becomes the
//! target of STACK-OBJECT`. The subject is either a union of targeted
//! members (this module) or the ability source (`source_event_union.rs`);
//! both share the targeting stack-object selector read here. The enclosing
//! event clause (`event_clause.rs`) owns the trigger word and separator.
//!
//! ```text
//! Subject := Member (("or" | "and/or") Member)*
//! Member  := PLAYER-ACTOR                        -- `you`, `a player`, `an opponent`
//!          | ("a" | "an" | "another" | "at least one") OBJECT-QUERY
//!          | OBJECT-QUERY                        -- after `or`, sharing the
//!                                                   indefinite article of the
//!                                                   previous member (`a player
//!                                                   or permanent`)
//! Verb    := `become` agreeing with the last member (`you become`,
//!            `you or a permanent you control becomes`)
//! ```
//!
//! A player is targeted as a player (CR 115.1, 115.10); a subject that
//! lists a player with permanents observes one occurrence per targeting
//! spell or ability, however many listed members it targets.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    EventActorScope, ObjectControllerScope, ObjectKind, ObjectPredicate, VerbAgreement, VerbLemma,
    consume_lemma, recognize_object_query, try_recognize_event_actor_scope,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum TargetedObjectDomain {
    Permanent,
    Spell,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct TargetedObjectSelectorNode {
    pub domain: TargetedObjectDomain,
    pub predicate: ObjectPredicate,
    /// The selector's controller relation, an optional typed field of the
    /// shared object query: `None` is an object of any controller.
    pub controller: Option<ObjectControllerScope>,
    /// `another PERMANENT`: the ability source is excluded.
    pub exclude_source: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum TargetingStackKind {
    Spell,
    ActivatedAbility,
    TriggeredAbility,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct TargetingStackSelectorNode {
    pub kinds: Vec<TargetingStackKind>,
    /// `you control` / `an opponent controls`; `None` is any controller.
    pub controller: Option<ObjectControllerScope>,
    /// `an instant or sorcery spell`, `an Aura spell`: the characteristics
    /// of the targeting spell, read by the shared object query with its
    /// `spell` noun (CR 109.3). Only with the sole kind `Spell`.
    pub spell_filter: Option<ObjectPredicate>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct BecameTargetEventNode {
    pub objects: Vec<TargetedObjectSelectorNode>,
    /// The player members of the targeted subject (`you`, `you or a
    /// permanent you control`), each a relation to the ability controller.
    pub players: Vec<EventActorScope>,
    pub targeting_stack: TargetingStackSelectorNode,
}

/// The targeted subject: object selectors and player members, and the
/// agreement of `become` with its last member.
struct TargetedSubject {
    objects: Vec<TargetedObjectSelectorNode>,
    players: Vec<EventActorScope>,
    agreement: VerbAgreement,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SubjectState {
    Article,
    Selector,
    ConnectorOrEvent,
    Complete,
}

fn recognize_targeted_object_selectors(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<TargetedSubject> {
    let mut state = SubjectState::Article;
    let mut selectors = Vec::new();
    let mut players = Vec::new();
    let mut agreement = VerbAgreement::ThirdPersonSingular;
    let mut exclude_source = false;
    // The previous member was written with `a`/`an`, which a coordinated
    // object member after `or` may share (`a player or permanent`).
    let mut indefinite_previous = false;
    let mut after_or = false;
    loop {
        state = match state {
            SubjectState::Article => {
                // A player member through the shared event actor (`you`,
                // `a player`, `an opponent`): targeted as a player.
                if let Some(actor) = try_recognize_event_actor_scope(cursor)? {
                    cursor.enter("event.became-target.subject.player");
                    cursor.require(!players.contains(&actor), "a distinct player member")?;
                    players.push(actor);
                    indefinite_previous = actor != EventActorScope::Controller;
                    agreement = if actor == EventActorScope::Controller {
                        VerbAgreement::Base
                    } else {
                        VerbAgreement::ThirdPersonSingular
                    };
                    state = SubjectState::ConnectorOrEvent;
                    continue;
                }
                // `at least one PERMANENT` after a player member (`you
                // and/or at least one permanent you control`): one member
                // of the subject, like `a PERMANENT`.
                if !players.is_empty()
                    && ["at", "least", "one"]
                        .iter()
                        .enumerate()
                        .all(|(offset, word)| {
                            cursor
                                .peek_ahead(offset)
                                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
                        })
                {
                    cursor.enter("event.became-target.subject.at-least-one");
                    cursor.consume_phrase(&["at", "least", "one"])?;
                    exclude_source = false;
                    indefinite_previous = false;
                    agreement = VerbAgreement::ThirdPersonSingular;
                    state = SubjectState::Selector;
                    continue;
                }
                let article_written = cursor.peek().is_some_and(|raw| {
                    raw.eq_ignore_ascii_case("a")
                        || raw.eq_ignore_ascii_case("an")
                        || raw.eq_ignore_ascii_case("another")
                });
                if after_or && indefinite_previous && !article_written {
                    // CR 115.1: `a player or permanent` is `a player or a
                    // permanent`; the shared article is not `another`.
                    cursor.enter("event.became-target.subject.shared-article");
                    exclude_source = false;
                    agreement = VerbAgreement::ThirdPersonSingular;
                    state = SubjectState::Selector;
                    continue;
                }
                cursor.enter("event.became-target.subject.article");
                let article = cursor
                    .peek()
                    .filter(|raw| {
                        raw.eq_ignore_ascii_case("a")
                            || raw.eq_ignore_ascii_case("an")
                            || raw.eq_ignore_ascii_case("another")
                    })
                    .ok_or_else(|| cursor.fail("`a` or `an` before a targeted-object selector"))?
                    .to_string();
                exclude_source = article.eq_ignore_ascii_case("another");
                indefinite_previous = !exclude_source;
                cursor.consume(&article)?;
                agreement = VerbAgreement::ThirdPersonSingular;
                SubjectState::Selector
            }
            SubjectState::Selector => {
                cursor.enter("event.became-target.subject.selector");
                let query = recognize_object_query(cursor)?;
                let domain = if query.predicate.has_domain(ObjectKind::Spell) {
                    cursor.require(
                        query.predicate.supports_domain(ObjectKind::Spell),
                        "a predicate valid for spells",
                    )?;
                    TargetedObjectDomain::Spell
                } else {
                    cursor.require(
                        query.denotes_battlefield_permanents(),
                        "a predicate establishing a permanent or spell domain",
                    )?;
                    TargetedObjectDomain::Permanent
                };
                cursor.require(
                    !(exclude_source && domain == TargetedObjectDomain::Spell),
                    "`another` before a permanent selector (a spell is never the source)",
                )?;
                selectors.push(TargetedObjectSelectorNode {
                    domain,
                    predicate: query.predicate,
                    controller: query.controller,
                    exclude_source,
                });
                SubjectState::ConnectorOrEvent
            }
            SubjectState::ConnectorOrEvent => {
                cursor.enter("event.became-target.subject.connector-or-event");
                if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("or"))
                {
                    cursor.consume("or")?;
                    after_or = true;
                    SubjectState::Article
                } else if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("and/or"))
                {
                    // `you and/or at least one permanent you control`: the
                    // same alternatives, observed once per targeting object.
                    cursor.require(
                        !players.is_empty(),
                        "`and/or` after a player member of the targeted subject",
                    )?;
                    cursor.consume("and/or")?;
                    after_or = false;
                    SubjectState::Article
                } else {
                    SubjectState::Complete
                }
            }
            SubjectState::Complete => {
                cursor.enter("event.became-target.subject.complete");
                cursor.require(
                    !selectors.is_empty() || !players.is_empty(),
                    "at least one targeted member",
                )?;
                return Ok(TargetedSubject {
                    objects: selectors,
                    players,
                    agreement,
                });
            }
        };
    }
}

fn recognize_controller_scope(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ObjectControllerScope> {
    cursor.enter("event.became-target.source-controller.subject");
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("you"))
    {
        cursor.consume("you")?;
        cursor.enter("event.became-target.source-controller.relation");
        cursor.consume("control")?;
        return Ok(ObjectControllerScope::AbilityController);
    }
    cursor.consume("an")?;
    cursor.enter("event.became-target.source-controller.opponent");
    cursor.consume("opponent")?;
    cursor.enter("event.became-target.source-controller.relation");
    cursor.consume("controls")?;
    Ok(ObjectControllerScope::OpponentOfAbilityController)
}

/// A written controller relation of the targeting stack object starts here.
fn controller_scope_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    (word(0, "you") && word(1, "control")) || (word(0, "an") && word(1, "opponent"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StackSourceState {
    Article,
    Kind,
    ConnectorOrController,
    Controller,
    Complete,
}

/// Reads `a spell [or ability] [CONTROLLER]` after `becomes the target of`.
/// The controller relation is an optional typed field: absent, the spell or
/// ability of any player (CR 115.1).
pub(in crate::oracle::canonical) fn recognize_targeting_stack_selector(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<TargetingStackSelectorNode> {
    let mut state = StackSourceState::Article;
    let mut kinds = Vec::new();
    let mut controller = None;
    let mut spell_filter = None;
    loop {
        state = match state {
            StackSourceState::Article => {
                cursor.enter("event.became-target.stack-source.article");
                let article = cursor
                    .peek()
                    .filter(|raw| raw.eq_ignore_ascii_case("a") || raw.eq_ignore_ascii_case("an"))
                    .ok_or_else(|| cursor.fail("`a` or `an` before a stack-source kind"))?
                    .to_string();
                cursor.consume(&article)?;
                StackSourceState::Kind
            }
            StackSourceState::Kind => {
                cursor.enter("event.became-target.stack-source.kind");
                match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
                    Some("spell") => {
                        cursor.consume("spell")?;
                        kinds.push(TargetingStackKind::Spell);
                    }
                    Some("ability") => {
                        cursor.consume("ability")?;
                        kinds.push(TargetingStackKind::ActivatedAbility);
                        kinds.push(TargetingStackKind::TriggeredAbility);
                    }
                    _ if kinds.is_empty() => {
                        // `an instant or sorcery spell [you control]`: the
                        // shared spell query, its controller included.
                        cursor.enter("event.became-target.stack-source.spell-query");
                        let query = recognize_object_query(cursor)?;
                        cursor.require(
                            query.predicate.has_explicit_domain(ObjectKind::Spell)
                                && query.predicate.supports_domain(ObjectKind::Spell)
                                && !query.exclude_source,
                            "a spell query naming the targeting spell's characteristics",
                        )?;
                        kinds.push(TargetingStackKind::Spell);
                        controller = query.controller;
                        spell_filter = Some(query.predicate);
                        // The query owns its controller relation; no
                        // `or ability` member follows a filtered spell.
                        cursor.require(
                            !cursor
                                .peek()
                                .is_some_and(|raw| raw.eq_ignore_ascii_case("or")),
                            "one filtered targeting spell kind",
                        )?;
                        state = StackSourceState::Complete;
                        continue;
                    }
                    _ => return Err(cursor.fail("a spell or ability stack-source kind")),
                }
                StackSourceState::ConnectorOrController
            }
            StackSourceState::ConnectorOrController => {
                cursor.enter("event.became-target.stack-source.connector-or-controller");
                if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("or"))
                {
                    cursor.consume("or")?;
                    StackSourceState::Kind
                } else {
                    StackSourceState::Controller
                }
            }
            StackSourceState::Controller => {
                if controller_scope_starts(cursor) {
                    controller = Some(recognize_controller_scope(cursor)?);
                }
                StackSourceState::Complete
            }
            StackSourceState::Complete => {
                cursor.enter("event.became-target.stack-source.complete");
                kinds.sort_by_key(|kind| match kind {
                    TargetingStackKind::Spell => 0,
                    TargetingStackKind::ActivatedAbility => 1,
                    TargetingStackKind::TriggeredAbility => 2,
                });
                kinds.dedup();
                cursor.require(
                    !kinds.is_empty(),
                    "at least one targeting stack-source kind",
                )?;
                return Ok(TargetingStackSelectorNode {
                    kinds,
                    controller,
                    spell_filter,
                });
            }
        };
    }
}

/// `the target of` at `offset`: the targeting frame of the `become` lemma.
/// A lexical probe that commits nothing.
pub(in crate::oracle::canonical) fn targeting_frame_starts(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> bool {
    ["the", "target", "of"]
        .iter()
        .enumerate()
        .all(|(index, word)| {
            cursor
                .peek_ahead(offset + index)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
}

/// Reads `the target of` after a consumed `become` verb.
pub(in crate::oracle::canonical) fn consume_targeting_relation(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<()> {
    cursor.enter("event.became-target.relation");
    cursor.consume_phrase(&["the", "target", "of"])
}

/// Reads `MEMBER (or|and/or MEMBER)* become(s) the target of STACK` after
/// the trigger word; the enclosing clause owns the separator.
pub(in crate::oracle::canonical) fn recognize_became_target_event(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<BecameTargetEventNode> {
    let start = cursor.checkpoint();
    let subject = recognize_targeted_object_selectors(cursor)?;
    if subject.objects.is_empty() && !targeting_frame_starts(cursor, 1) {
        // A player subject with another verb is a player event (`you
        // become the monarch`): this frame fails where it started, so the
        // player-event reader's diagnostic is the clause's.
        cursor.rollback(start);
        cursor.enter("event.became-target.player-subject");
        return Err(cursor.fail("`become the target of` after a player subject"));
    }
    cursor.enter("event.became-target.action");
    // Only `become(s) the target of` is this frame; another complement of
    // `become` (`becomes tapped`, `become the monarch`) belongs to a later
    // event reader, whose further-reaching diagnostic must not be shadowed
    // by this one.
    cursor.require(
        targeting_frame_starts(cursor, 1),
        "`becomes the target of` after the targeted-object subject",
    )?;
    consume_lemma(cursor, VerbLemma::Become, subject.agreement)?;
    consume_targeting_relation(cursor)?;
    // The targeting object's controller is an optional typed relation, as
    // for the source observer: absent, a spell or ability of any player.
    let targeting_stack = recognize_targeting_stack_selector(cursor)?;
    Ok(BecameTargetEventNode {
        objects: subject.objects,
        players: subject.players,
        targeting_stack,
    })
}

#[cfg(test)]
#[path = "targeting_event_tests.rs"]
mod tests;
