//! The complement of a damage-dealing event verb (CR 120.1, 120.2):
//!
//! ```text
//! DealtComplement := [Amount] ["combat" | "noncombat"] "damage" ["to" Recipient]
//! Amount          := N "or" "more" | "exactly" N  -- the amount of one record
//! PassiveKind     := [Amount] ["combat" | "noncombat"] "damage"
//!                                                -- the recipient's total
//! Recipient       := Actor                       -- you, a player, an opponent
//!                  | SOURCE                      -- this creature, its name
//!                  | "one" "of" "your" "opponents" -- partitive of `an opponent`
//!                  | ("a" | "an") PermanentQuery -- a creature, a planeswalker, ...
//!                  | "one" "or" "more" ("players" | "opponents" | "of" "your" "opponents")
//!                                                -- a batch of damaged players
//!                  | "one" "or" "more" PermanentCollection -- a batch of permanents
//! Recipients      := Recipient ("or" (Recipient | ElidedRecipient))*
//! ElidedRecipient := "player" | "opponent" | PermanentQuery   -- the shared article
//! ```
//!
//! Recipient alternatives (`to a player or planeswalker`) are alternative
//! occurrences of the event: the enclosing event clause splits them into one
//! occurrence per recipient, so no consumer reads a recipient union.
//!
//! The subject that deals the damage (the source, the attached object or an
//! object query) belongs to the enclosing event; damage kind and recipient
//! are independent attributes shared by every subject.
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    ClauseModality, DamageArguments, DamageClauseArguments, DamageDealer, DamageReplacementContext,
    DamageSourceNode, EventActorScope, LocalTriggerEventNode, ObjectControllerScope, ObjectKind,
    ObjectQueryNode, VerbAgreement, Voice, recognize_damage_source, recognize_object_query,
    recognize_source_reference, recognize_supplied_damage_clause, supplied_damage_frame,
    try_recognize_event_actor_scope,
};

/// Which damage an event, pattern or replacement admits (CR 120.2, 510.2).
/// One modifier type for every damage role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum DamageKind {
    Any,
    Combat,
    Noncombat,
}

/// The optional `combat` / `noncombat` modifier of the damage noun.
pub(in crate::oracle::canonical) fn recognize_damage_kind(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<DamageKind> {
    cursor.enter("damage.kind");
    let kind = match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
        Some("combat") => DamageKind::Combat,
        Some("noncombat") => DamageKind::Noncombat,
        _ => return Ok(DamageKind::Any),
    };
    cursor.advance_to(cursor.position() + 1)?;
    Ok(kind)
}

/// A bound on the amount of damage an event observes (CR 120.1): `N or
/// more` (`minimum`), `exactly N` (`minimum` and `maximum`). Written after
/// an active `deals`, it bounds the one record of one source and recipient;
/// written after a passive `is dealt`, it bounds the total the recipient is
/// dealt by every source in one simultaneous event (`recipient_total`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct DamageAmountBound {
    pub minimum: i64,
    pub maximum: Option<i64>,
    pub recipient_total: bool,
}

/// `N or more` / `exactly N` before the damage noun (a lexical probe).
fn damage_amount_bound_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_at(cursor, 0, "exactly") || (word_at(cursor, 1, "or") && word_at(cursor, 2, "more"))
}

/// The optional amount bound of a damage event, read with the shared numeric
/// atom; `None` when no bound is written (nothing consumed).
fn recognize_damage_amount_bound(
    cursor: &mut OracleTokenCursor<'_>,
    recipient_total: bool,
) -> MachineResult<Option<DamageAmountBound>> {
    if !damage_amount_bound_starts(cursor) {
        return Ok(None);
    }
    cursor.enter("event.dealt-damage.amount");
    let exactly = word_at(cursor, 0, "exactly");
    if exactly {
        cursor.consume("exactly")?;
    }
    let super::NumericAtom::Integer(value) = super::recognize_numeric_atom(cursor)? else {
        return Err(cursor.fail("a literal damage amount"));
    };
    cursor.require(value >= 1, "a positive damage amount")?;
    if !exactly {
        cursor.consume_phrase(&["or", "more"])?;
    }
    Ok(Some(DamageAmountBound {
        minimum: value,
        maximum: exactly.then_some(value),
        recipient_total,
    }))
}

/// `[N or more] [combat|noncombat] damage` after a passive `is dealt`: the
/// kind, and the bound on the total the recipient is dealt.
pub(in crate::oracle::canonical) fn recognize_bounded_dealt_damage_complement(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(Option<DamageAmountBound>, DamageKind)> {
    let bound = recognize_damage_amount_bound(cursor, true)?;
    let kind = recognize_dealt_damage_complement(cursor)?;
    Ok((bound, kind))
}

/// `[combat|noncombat] damage`.
pub(in crate::oracle::canonical) fn recognize_dealt_damage_complement(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<DamageKind> {
    let kind = recognize_damage_kind(cursor)?;
    cursor.enter("event.dealt-damage.noun");
    cursor.consume("damage")?;
    Ok(kind)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum DamageRecipient {
    Player(EventActorScope),
    /// The ability's own object (`to this creature`, `to NAME`).
    Source(super::LocalObjectReference),
    Permanent(ObjectQueryNode),
    /// `one or more CREATURES`: the permanents one damage event of the
    /// source dealt damage to, observed once per source and event
    /// (CR 603.2c); no single damaged permanent is bound.
    PermanentBatch(ObjectQueryNode),
    /// `one or more players`, `one or more of your opponents`: the players
    /// one damage event dealt damage to, observed once per event (CR
    /// 603.2c); no single damaged player is bound.
    PlayerBatch(EventActorScope),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct DamageDealtComplement {
    pub kind: DamageKind,
    /// `None` for `deals damage` without a recipient.
    pub recipient: Option<DamageRecipient>,
    /// Further recipient alternatives in written order (`or planeswalker`);
    /// empty for one recipient. The event clause splits them before any
    /// consumer reads `recipient`.
    pub alternatives: Vec<DamageRecipient>,
    /// The written bound on the amount (`deals 5 or more damage`); `None`
    /// for any amount.
    pub amount: Option<DamageAmountBound>,
}

impl DamageDealtComplement {
    /// The established `combat damage to a player` shape.
    pub(in crate::oracle::canonical) fn is_combat_damage_to_any_player(&self) -> bool {
        self.kind == DamageKind::Combat
            && self.recipient == Some(DamageRecipient::Player(EventActorScope::AnyPlayer))
            && self.alternatives.is_empty()
            && self.amount.is_none()
    }

    /// One complement per recipient alternative, in written order; a
    /// complement without alternatives is returned alone.
    pub(in crate::oracle::canonical) fn split_recipients(&self) -> Vec<Self> {
        std::iter::once(self.recipient.clone())
            .chain(self.alternatives.iter().cloned().map(Some))
            .map(|recipient| Self {
                kind: self.kind,
                recipient,
                alternatives: Vec::new(),
                amount: self.amount,
            })
            .collect()
    }
}

/// Whether another recipient alternative follows `or` at `offset`: a player
/// actor, an article, an elided `player`/`opponent`, or a card type sharing
/// the first recipient's article. A lexical probe.
fn recipient_alternative_starts_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    cursor.peek_ahead(offset).is_some_and(|raw| {
        ["you", "a", "an", "player", "opponent"]
            .iter()
            .any(|word| raw.eq_ignore_ascii_case(word))
    }) || cursor
        .token_slice(cursor.position() + offset, cursor.position() + offset + 1)
        .first()
        .is_some_and(|token| token.token_type == "typeWord")
}

/// One recipient: a player actor or an `a`/`an` permanent query. After `or`
/// the article may be elided (`a player or planeswalker`).
fn recognize_damage_recipient(
    cursor: &mut OracleTokenCursor<'_>,
    elided_article: bool,
) -> MachineResult<DamageRecipient> {
    cursor.enter("event.dealt-damage.recipient");
    if let Some(actor) = try_recognize_event_actor_scope(cursor)? {
        return Ok(DamageRecipient::Player(actor));
    }
    // `to this creature`, `to NAME`: the shared source reference (CR
    // 120.3), resolved with the names of the ability's card.
    let names = cursor.source_names().to_vec();
    if !elided_article
        && super::source_reference_starts_at(cursor.position(), cursor.peek(), &names, None)
    {
        cursor.enter("event.dealt-damage.recipient-source");
        return Ok(DamageRecipient::Source(recognize_source_reference(
            cursor, &names, None,
        )?));
    }
    // `one of your opponents` (CR 102.3): the partitive names one member
    // of the ability controller's opponents, the relation of `an opponent`.
    let partitive = ["one", "of", "your", "opponents"];
    if !elided_article
        && partitive.iter().enumerate().all(|(offset, word)| {
            cursor
                .peek_ahead(offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
    {
        cursor.enter("event.dealt-damage.recipient-partitive");
        cursor.consume_phrase(&partitive)?;
        return Ok(DamageRecipient::Player(EventActorScope::Opponent));
    }
    // `one or more CREATURES [you control]` (CR 603.2c): the shared object
    // collection; a batch is never an `or` alternative.
    if !elided_article
        && ["one", "or", "more"]
            .iter()
            .enumerate()
            .all(|(offset, word)| {
                cursor
                    .peek_ahead(offset)
                    .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
            })
    {
        cursor.enter("event.dealt-damage.recipient-batch");
        cursor.consume_phrase(&["one", "or", "more"])?;
        // `one or more players|opponents|of your opponents` (CR 102.3): the
        // player relation of `a player` / `an opponent`, as a batch.
        let players = if word_at(cursor, 0, "players") {
            Some((EventActorScope::AnyPlayer, &["players"][..]))
        } else if word_at(cursor, 0, "opponents") {
            Some((EventActorScope::Opponent, &["opponents"][..]))
        } else if word_at(cursor, 0, "of")
            && word_at(cursor, 1, "your")
            && word_at(cursor, 2, "opponents")
        {
            Some((EventActorScope::Opponent, &["of", "your", "opponents"][..]))
        } else {
            None
        };
        if let Some((actor, words)) = players {
            cursor.enter("event.dealt-damage.recipient-player-batch");
            cursor.consume_phrase(words)?;
            return Ok(DamageRecipient::PlayerBatch(actor));
        }
        let query = super::recognize_object_collection(cursor)?;
        cursor.enter("event.dealt-damage.recipient-domain");
        cursor.require(
            query.predicate.supports_domain(ObjectKind::Permanent)
                && query.predicate.has_nominal_head()
                && !query.exclude_source,
            "a permanent batch recipient with a nominal head",
        )?;
        return Ok(DamageRecipient::PermanentBatch(query));
    }
    if elided_article {
        for (word, actor) in [
            ("player", EventActorScope::AnyPlayer),
            ("opponent", EventActorScope::Opponent),
        ] {
            if cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
            {
                cursor.consume(word)?;
                return Ok(DamageRecipient::Player(actor));
            }
        }
    }
    let article = cursor
        .peek()
        .map(str::to_ascii_lowercase)
        .filter(|raw| raw == "a" || raw == "an");
    match article {
        Some(article) => cursor.consume(&article)?,
        None if elided_article => {}
        None => {
            return Err(cursor.fail("a player, an opponent, you, or `a`/`an` permanent"));
        }
    }
    cursor.enter("event.dealt-damage.recipient-query");
    let query = recognize_object_query(cursor)?;
    cursor.enter("event.dealt-damage.recipient-domain");
    cursor.require(
        query.predicate.supports_domain(ObjectKind::Permanent)
            && query.predicate.has_nominal_head(),
        "a permanent recipient with a nominal head",
    )?;
    Ok(DamageRecipient::Permanent(query))
}

/// Reads the complement after `deal`/`deals`. A recipient is optional: the
/// enclosing envelope owns the following comma.
pub(in crate::oracle::canonical) fn recognize_damage_dealt_complement(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<DamageDealtComplement> {
    let amount = recognize_damage_amount_bound(cursor, false)?;
    let kind = recognize_dealt_damage_complement(cursor)?;
    if !cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("to"))
    {
        return Ok(DamageDealtComplement {
            kind,
            recipient: None,
            alternatives: Vec::new(),
            amount,
        });
    }
    cursor.enter("event.dealt-damage.recipient-relation");
    cursor.consume("to")?;
    let recipient = recognize_damage_recipient(cursor, false)?;
    let mut alternatives = Vec::new();
    while cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("or"))
        && recipient_alternative_starts_at(cursor, 1)
    {
        cursor.enter("event.dealt-damage.recipient-union");
        cursor.consume("or")?;
        let alternative = recognize_damage_recipient(cursor, true)?;
        cursor.enter("event.dealt-damage.recipient-union-distinct");
        cursor.require(
            alternative != recipient && !alternatives.contains(&alternative),
            "distinct recipient alternatives",
        )?;
        alternatives.push(alternative);
    }
    Ok(DamageDealtComplement {
        kind,
        recipient: Some(recipient),
        alternatives,
        amount,
    })
}

/// The subject of `a source [CONTROLLER] deals ...` (CR 120.1: a source of
/// damage is any object, a permanent, a spell or a card): no object domain,
/// only the controller relation of the shared damage-source reader and the
/// exclusion of the ability's own object (`another source`, `a source you
/// control other than this artifact`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct DamageSourceSubject {
    pub controller: Option<ObjectControllerScope>,
    pub exclude_source: bool,
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, word: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
}

/// `a|an|another source` at the cursor: the event-supplied `source` head
/// right after its determiner. A lexical probe; `a red source` and the
/// object nouns (`a creature`) keep their own readers.
pub(in crate::oracle::canonical) fn damage_source_subject_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    (word_at(cursor, 0, "a") || word_at(cursor, 0, "an") || word_at(cursor, 0, "another"))
        && word_at(cursor, 1, "source")
}

/// `SOURCE-SUBJECT deals [combat|noncombat] damage [to RECIPIENT]` after the
/// trigger word (CR 120.1, 603.2): the shared damage-source reader for the
/// subject (`a source you control`, `a source an opponent controls`,
/// `another source`, `a source` alone: any source), an optional `other than
/// SOURCE` exclusion, then the shared damage clause with the event-complement
/// policy. The enclosing clause owns the trigger word and the comma.
pub(in crate::oracle::canonical) fn recognize_damage_source_event(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<LocalTriggerEventNode> {
    cursor.enter("event.damage-source.subject");
    cursor.require(
        damage_source_subject_starts(cursor),
        "`a source`, `another source` or `a source CONTROLLER`",
    )?;
    let context = DamageReplacementContext {
        name_links,
        name_failure,
        attachment_word: None,
    };
    let DamageSourceNode::Objects {
        predicate: None,
        controller,
        mut exclude_source,
        source_noun: true,
    } = recognize_damage_source(cursor, &context)?
    else {
        return Err(cursor.fail("a damage source qualified only by its controller"));
    };
    if word_at(cursor, 0, "other") && word_at(cursor, 1, "than") {
        // `a source you control other than this artifact`: the ability's
        // own object is excluded, as `another` excludes it.
        cursor.enter("event.damage-source.exclusion");
        cursor.require(!exclude_source, "one exclusion of the ability's object")?;
        cursor.consume_phrase(&["other", "than"])?;
        recognize_source_reference(cursor, name_links, name_failure)?;
        exclude_source = true;
    }
    cursor.enter("event.damage-source.verb");
    let frame = supplied_damage_frame(
        VerbAgreement::ThirdPersonSingular,
        Voice::Active,
        ClauseModality::Indicative,
        DamageArguments::EventComplement,
    );
    let complement = match recognize_supplied_damage_clause(cursor, &frame)? {
        Some(DamageClauseArguments::Complement(complement)) => complement,
        _ => return Err(cursor.fail("`deals` and the damage the source deals")),
    };
    cursor.enter("event.damage-source.complete");
    Ok(LocalTriggerEventNode::DamageDealt {
        subject: DamageDealer::Sources(DamageSourceSubject {
            controller,
            exclude_source,
        }),
        complement,
    })
}

/// `SOURCE is dealt N or more [KIND] damage` (CR 120.3): the source as the
/// recipient of a bounded total, the same damage event as `a source deals
/// damage to SOURCE` read once per simultaneous event with the total every
/// source dealt it. An unbounded passive keeps its established source atom
/// (`recognize_source_dealt_damage_event`); this reader claims only a bound.
pub(in crate::oracle::canonical) fn recognize_source_bounded_dealt_damage_event(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<LocalTriggerEventNode> {
    cursor.enter("event.source-dealt-damage.bounded-source");
    let source = recognize_source_reference(cursor, name_links, name_failure)?;
    cursor.enter("event.source-dealt-damage.bounded");
    let frame = supplied_damage_frame(
        VerbAgreement::ThirdPersonSingular,
        Voice::Passive,
        ClauseModality::Indicative,
        DamageArguments::PassiveKind,
    );
    let Some(DamageClauseArguments::BoundedKind(kind, amount)) =
        recognize_supplied_damage_clause(cursor, &frame)?
    else {
        return Err(cursor.fail("`is dealt` and a bounded amount of damage"));
    };
    Ok(LocalTriggerEventNode::DamageDealt {
        subject: DamageDealer::Sources(DamageSourceSubject {
            controller: None,
            exclude_source: false,
        }),
        complement: DamageDealtComplement {
            kind,
            recipient: Some(DamageRecipient::Source(source)),
            alternatives: Vec::new(),
            amount: Some(amount),
        },
    })
}

#[cfg(test)]
#[path = "damage_event_tests.rs"]
mod tests;
