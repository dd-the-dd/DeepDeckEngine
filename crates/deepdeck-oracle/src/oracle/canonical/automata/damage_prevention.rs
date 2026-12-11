//! Damage prevention action `prevent AMOUNT [combat] damage FRAME` (CR 615).
//!
//! The action owns an amount (`all` or `the next N`), an optional combat
//! restriction, an optional recipient, an optional source and exactly one
//! duration. Each slot is a shared child: numeric atom, target list, player
//! reference, permanent operand and effect duration. The two printed frames
//! (`that would be dealt [to RECIPIENT] [by SOURCE]` and `SOURCE would deal
//! [to RECIPIENT]`) differ only in how the source is introduced.
//!
//! The same amount shield, written as the subject of a passive clause,
//! redirects instead of preventing (CR 614.9):
//!
//! ```text
//! Redirection := AMOUNT [combat] damage that would be dealt SCOPE
//!                (is|are) dealt to PARTY instead
//! ```
//!
//! The scope slots and their children are the prevention frame's; only the
//! consequence differs, so a shield is either prevention or redirection.
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    DamageSourceNode, EffectDurationNode, EffectRecognitionContext, LocalPlayerReference,
    NumericAtom, ObjectQueryNode, PermanentOperandNode, PlayerSetReferenceNode, TargetListNode,
    TargetSelector, damage_target_supported, recognize_contextual_permanent_operand,
    recognize_effect_duration, recognize_numeric_atom, recognize_player_reference,
    recognize_target_list, selector_guarantees_permanent,
};

/// How much damage a prevention shield prevents (CR 615.7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PreventedDamageAmount {
    All,
    Next(NumericAtom),
    /// `that damage`: all the damage of the event the enclosing created
    /// rule observes (CR 615.7). Only that rule's lowering gives it a
    /// meaning; anywhere else it is refused.
    EventDamage,
}

/// A damage recipient or source named by a prevention action. Collections of
/// objects are a different concept (a continuous scope) and never reach here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum DamagePartyNode {
    Targets(TargetListNode),
    Player(LocalPlayerReference),
    Object(PermanentOperandNode),
    /// `a [red] source of your choice` (CR 609.7a): a source the
    /// controller chooses as the effect resolves, read by the shared
    /// damage-source child; the shield applies to that chosen source.
    ChosenSource(DamageSourceNode),
    /// `creatures you control`, `attacking creatures without flying`: the
    /// shared object query, a scope the shield tests when the damage would
    /// be dealt (CR 615.1a). `each creature ...` (`distributive`) is instead
    /// one shield per object the query names as the effect resolves.
    Collection {
        objects: ObjectQueryNode,
        distributive: bool,
    },
    /// `each player`, `each opponent`: one shield per member (CR 615.1a).
    Players(PlayerSetReferenceNode),
    /// `you and creatures you control`, `you and/or permanents you
    /// control`: one scope whose members are alternatives; never nested.
    Group(Vec<DamagePartyNode>),
}

impl DamagePartyNode {
    /// One shield per member of the party, fixed as the effect resolves.
    pub(in crate::oracle::canonical) fn is_distributive(&self) -> bool {
        match self {
            Self::Collection { distributive, .. } => *distributive,
            Self::Players(_) => true,
            Self::Group(members) => members.iter().all(Self::is_distributive),
            Self::Targets(_) | Self::Player(_) | Self::Object(_) | Self::ChosenSource(_) => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PreventDamageEffectNode {
    pub amount: PreventedDamageAmount,
    pub combat_only: bool,
    pub recipient: Option<DamagePartyNode>,
    pub source: Option<DamagePartyNode>,
    /// `dealt to and dealt by PARTY`: the recipient party is also a source
    /// whose damage is prevented, two filters over one declaration (CR
    /// 615.1a): damage dealt to it, and damage it deals.
    pub recipient_also_source: bool,
    /// `... is dealt to PARTY instead` (CR 614.9): the damage the shield
    /// covers is dealt to this party rather than prevented.
    pub redirect: Option<DamagePartyNode>,
    pub duration: EffectDurationNode,
    /// `the next N damage ... to any number of targets, divided as you
    /// choose` (CR 601.2d): N is divided among the declared recipients as
    /// they are declared, each target's shield holding its share.
    pub division: Option<super::DamageDivision>,
}

impl PreventDamageEffectNode {
    /// The parties in declaration order: protected recipient, source and
    /// the recipient of redirected damage.
    pub(in crate::oracle::canonical) fn parties(&self) -> [&Option<DamagePartyNode>; 3] {
        [&self.recipient, &self.source, &self.redirect]
    }
}

/// What a damage shield does with the damage it covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShieldConsequence {
    /// `prevent AMOUNT damage ...` (CR 615).
    Prevent,
    /// `AMOUNT damage ... is dealt to PARTY instead` (CR 614.9).
    Redirect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PartyRole {
    Recipient,
    Source,
    /// The party redirected damage is dealt to instead.
    Redirected,
}

fn is_this_turn(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("this"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("turn"))
}

fn starts_target_list(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor.peek().is_some_and(|raw| {
        raw.eq_ignore_ascii_case("target")
            || raw.eq_ignore_ascii_case("another")
            || raw.eq_ignore_ascii_case("up")
            || raw.eq_ignore_ascii_case("any")
    }) || cursor
        .peek_token()
        .is_some_and(|token| token.token_type == "quantity")
}

/// `a|an [QUALIFIERS] source of your choice` at the cursor: the chosen
/// source of a prevention, a lexical probe within the clause.
fn chosen_source_follows(cursor: &OracleTokenCursor<'_>) -> bool {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    (word(0, "a") || word(0, "an"))
        && (1..6).any(|offset| {
            word(offset, "source")
                && word(offset + 1, "of")
                && word(offset + 2, "your")
                && word(offset + 3, "choice")
        })
}

fn recognize_party(
    cursor: &mut OracleTokenCursor<'_>,
    role: PartyRole,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<DamagePartyNode> {
    cursor.enter(match role {
        PartyRole::Recipient => "effect.prevent.recipient",
        PartyRole::Source => "effect.prevent.source",
        PartyRole::Redirected => "effect.redirect-damage.recipient",
    });
    if role != PartyRole::Source
        && cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("you"))
    {
        return Ok(DamagePartyNode::Player(recognize_player_reference(
            cursor, None,
        )?));
    }
    if role == PartyRole::Source && chosen_source_follows(cursor) {
        let source = super::recognize_damage_source(
            cursor,
            &super::DamageReplacementContext {
                name_links,
                name_failure,
                attachment_word: None,
            },
        )?;
        cursor.enter("effect.prevent.source.choice");
        cursor.consume_phrase(&["of", "your", "choice"])?;
        return Ok(DamagePartyNode::ChosenSource(source));
    }
    if starts_target_list(cursor) {
        // A protected recipient slot may hold several targets (`up to two
        // target creatures`, `any number of targets`); the shield frame
        // admits them for `all` damage or a division (CR 601.2d).
        let mut targets = match role {
            PartyRole::Recipient => super::recognize_target_list_with_counts(
                cursor,
                super::TargetCountSupport::Expressed,
            )?,
            PartyRole::Source | PartyRole::Redirected => recognize_target_list(cursor)?,
        };
        cursor.enter("effect.prevent.party.target-slot");
        cursor.require(
            targets.slots.len() == 1,
            "exactly one target slot for a damage prevention party",
        )?;
        let slot = &mut targets.slots[0];
        if let Some(literal) = slot.count.as_ref().and_then(super::TargetCount::literal) {
            slot.cardinality = literal;
            slot.count = None;
        }
        cursor.require(
            role == PartyRole::Recipient || (slot.count.is_none() && slot.cardinality.maximum == 1),
            "exactly one target for a damage source or redirection party",
        )?;
        let selector = &targets.slots[0].selector;
        cursor.require(
            match role {
                PartyRole::Recipient | PartyRole::Redirected => damage_target_supported(selector),
                PartyRole::Source => {
                    !matches!(selector, TargetSelector::Any)
                        && selector_guarantees_permanent(selector)
                }
            },
            match role {
                PartyRole::Recipient | PartyRole::Redirected => {
                    "a player, any target, or a damageable permanent selector"
                }
                PartyRole::Source => "a battlefield permanent as the prevented damage source",
            },
        )?;
        return Ok(DamagePartyNode::Targets(targets));
    }
    // `each player`, `each opponent`, and the bare plurals `players` and
    // `your opponents` (Defend the Hearth): the shared player population;
    // one shield per member (CR 615.1a). The plural names the same players
    // as `each player`; a shield read per member protects each of them.
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    if role == PartyRole::Recipient
        && ((word(0, "each") && (word(1, "player") || word(1, "opponent")))
            || word(0, "players")
            || (word(0, "your") && word(1, "opponents")))
    {
        cursor.enter("effect.prevent.party.players");
        return Ok(DamagePartyNode::Players(
            super::recognize_player_set_reference(cursor)?,
        ));
    }
    let distributive = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("each"));
    let operand =
        recognize_contextual_permanent_operand(cursor, name_links, name_failure, context)?;
    cursor.enter("effect.prevent.party.reference");
    match operand {
        PermanentOperandNode::Reference(_) | PermanentOperandNode::BoundReference(_) => {
            Ok(DamagePartyNode::Object(operand))
        }
        // The shared object query of a collection: a scope of the shield,
        // never a declaration (CR 615.1a). A redirection's new recipient is
        // one object or player (CR 614.9).
        PermanentOperandNode::Collection {
            mut objects,
            exclude_source,
        } if role != PartyRole::Redirected => {
            cursor.enter("effect.prevent.party.collection");
            cursor.require(
                objects.denotes_battlefield_permanents(),
                "a collection explicitly anchored in the battlefield-permanent domain",
            )?;
            objects.exclude_source = exclude_source;
            Ok(DamagePartyNode::Collection {
                objects,
                distributive,
            })
        }
        _ => Err(cursor.fail("one named or referenced object, not a collection of objects")),
    }
}

/// `PARTY (and|and/or) PARTY ...` after `dealt to`: alternative recipients of
/// one shield (CR 615.1a), read transactionally. A member must end where a
/// shield slot or the sentence continues, so `and` that opens the next
/// effect stays with the enclosing sequence.
fn recognize_recipient_parties(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<DamagePartyNode> {
    let first = recognize_party(
        cursor,
        PartyRole::Recipient,
        name_links,
        name_failure,
        context,
    )?;
    let mut members = vec![first];
    loop {
        let connector = cursor
            .peek()
            .filter(|raw| raw.eq_ignore_ascii_case("and") || raw.eq_ignore_ascii_case("and/or"));
        let Some(connector) = connector.map(str::to_string) else {
            break;
        };
        // `dealt to and dealt by`: the other slot, not another recipient.
        if cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("dealt"))
        {
            break;
        }
        let mut trial = cursor.clone();
        trial.enter("effect.prevent.recipient.conjunction");
        if trial.consume(&connector).is_err() {
            break;
        }
        let Ok(member) = recognize_party(
            &mut trial,
            PartyRole::Recipient,
            name_links,
            name_failure,
            context,
        ) else {
            break;
        };
        if !shield_slot_boundary(&trial) {
            break;
        }
        *cursor = trial;
        members.push(member);
    }
    if members.len() == 1 {
        return Ok(members.remove(0));
    }
    cursor.enter("effect.prevent.recipient.group");
    // A target among alternatives has no single declaration here, and a
    // group mixes per-member shields with one shared scope only when every
    // member is of the same kind.
    cursor.require(
        !members
            .iter()
            .any(|member| matches!(member, DamagePartyNode::Targets(_))),
        "target-free alternative recipients of one damage shield",
    )?;
    let distributive = members
        .iter()
        .filter(|member| member.is_distributive())
        .count();
    cursor.require(
        distributive == 0 || distributive == members.len(),
        "alternative recipients that are all per-member or all one shared scope",
    )?;
    Ok(DamagePartyNode::Group(members))
}

/// Tokens that may follow a complete party inside the shield frame.
fn shield_slot_boundary(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor.peek().is_none_or(|raw| {
        matches!(raw, "." | "," | ";")
            || ["this", "by", "is", "are", "until", "and", "and/or"]
                .iter()
                .any(|word| raw.eq_ignore_ascii_case(word))
    })
}

/// Recognizes `prevent AMOUNT [combat] damage ...` through its duration.
/// Punctuation and following effects stay with the enclosing sequence.
pub(in crate::oracle::canonical) fn recognize_prevent_damage_effect(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<PreventDamageEffectNode> {
    cursor.enter("effect.prevent.action");
    let mut trial = cursor.clone();
    trial.consume("prevent")?;
    trial.enter("effect.prevent.amount");
    if trial
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
        && trial
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("damage"))
    {
        // The event, its parties and its lifetime belong to the rule that
        // introduced the sentence.
        trial.enter("effect.prevent.event-damage");
        trial.consume_phrase(&["that", "damage"])?;
        *cursor = trial;
        return Ok(PreventDamageEffectNode {
            amount: PreventedDamageAmount::EventDamage,
            combat_only: false,
            recipient: None,
            source: None,
            recipient_also_source: false,
            redirect: None,
            duration: EffectDurationNode::UntilEndOfCurrentTurn,
            division: None,
        });
    }
    let node = recognize_damage_shield(
        &mut trial,
        name_links,
        name_failure,
        context,
        ShieldConsequence::Prevent,
    )?;
    *cursor = trial;
    Ok(node)
}

/// True at `all|the next N [combat] damage that would ...` whose sentence
/// states `is dealt to ... instead`: the redirection frame owns it. Lexical
/// lookahead within the sentence only; it commits nothing.
pub(in crate::oracle::canonical) fn damage_redirection_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    // `that damage is dealt to PARTY instead`: the event damage of a
    // created next-damage rule (CR 615.7, 614.9).
    if word(0, "that") && word(1, "damage") && word(2, "is") && word(3, "dealt") {
        return true;
    }
    let mut offset = if word(0, "all") {
        1
    } else if word(0, "the") && word(1, "next") && cursor.peek_ahead(2).is_some() {
        3
    } else {
        return false;
    };
    if word(offset, "combat") {
        offset += 1;
    }
    if !(word(offset, "damage") && word(offset + 1, "that")) {
        return false;
    }
    let mut dealt = false;
    while let Some(raw) = cursor.peek_ahead(offset) {
        if matches!(raw, "." | ";" | ":") {
            return false;
        }
        if (raw.eq_ignore_ascii_case("is") || raw.eq_ignore_ascii_case("are"))
            && word(offset + 1, "dealt")
        {
            dealt = true;
        }
        if dealt && raw.eq_ignore_ascii_case("instead") {
            return true;
        }
        offset += 1;
    }
    false
}

/// `all|the next N [combat] damage that would be dealt ... is dealt to
/// PARTY instead` (CR 614.9): one redirection shield. Punctuation and
/// following effects stay with the enclosing sequence.
pub(in crate::oracle::canonical) fn recognize_damage_redirection_effect(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<PreventDamageEffectNode> {
    cursor.enter("effect.redirect-damage.subject");
    let mut trial = cursor.clone();
    if trial
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
    {
        // The event, its parties and its lifetime belong to the rule that
        // introduced the sentence; only the new recipient is read here.
        trial.enter("effect.redirect-damage.event-damage");
        trial.consume_phrase(&["that", "damage", "is", "dealt", "to"])?;
        let party = recognize_party(
            &mut trial,
            PartyRole::Redirected,
            name_links,
            name_failure,
            context,
        )?;
        trial.enter("effect.redirect-damage.instead");
        trial.consume("instead")?;
        *cursor = trial;
        return Ok(PreventDamageEffectNode {
            amount: PreventedDamageAmount::EventDamage,
            combat_only: false,
            recipient: None,
            source: None,
            recipient_also_source: false,
            redirect: Some(party),
            duration: EffectDurationNode::UntilEndOfCurrentTurn,
            division: None,
        });
    }
    let node = recognize_damage_shield(
        &mut trial,
        name_links,
        name_failure,
        context,
        ShieldConsequence::Redirect,
    )?;
    *cursor = trial;
    Ok(node)
}

/// The amount, kind, scope and duration of one damage shield, then its
/// consequence: nothing more for a prevention, `is dealt to PARTY instead`
/// for a redirection.
fn recognize_damage_shield(
    trial: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
    consequence: ShieldConsequence,
) -> MachineResult<PreventDamageEffectNode> {
    let amount = if trial
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("all"))
    {
        trial.consume("all")?;
        PreventedDamageAmount::All
    } else {
        trial.consume_phrase(&["the", "next"])?;
        PreventedDamageAmount::Next(recognize_numeric_atom(trial)?)
    };
    trial.enter("effect.prevent.damage-kind");
    let combat_only = trial
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("combat"));
    if combat_only {
        trial.consume("combat")?;
    }
    trial.consume("damage")?;

    let mut recipient = None;
    let mut source = None;
    let mut recipient_also_source = false;
    let mut duration = None;
    let mut division = None;
    trial.enter("effect.prevent.frame");
    if trial
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
        && trial
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("would"))
    {
        trial.consume("that")?;
        super::recognize_relative_damage_clause(trial, super::Voice::Passive)?;
    } else {
        // `damage that SOURCE would deal`: the relative pronoun before the
        // source subject of the active relative clause.
        if trial
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
        {
            trial.enter("effect.prevent.frame.relative-source");
            trial.consume("that")?;
        }
        source = Some(recognize_party(
            trial,
            PartyRole::Source,
            name_links,
            name_failure,
            context,
        )?);
        trial.enter("effect.prevent.frame.would-deal");
        super::recognize_relative_damage_clause(trial, super::Voice::Active)?;
    }
    // The recipient, the `by SOURCE` phrase and the duration are independent
    // optional slots; each may appear once, in any printed order.
    loop {
        trial.enter("effect.prevent.clause");
        if is_this_turn(&trial) {
            trial.require(duration.is_none(), "exactly one duration")?;
            duration = Some(recognize_effect_duration(trial)?);
        } else if ["to", "and", "dealt", "by"]
            .iter()
            .enumerate()
            .all(|(offset, word)| {
                trial
                    .peek_ahead(offset)
                    .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
            })
        {
            // `dealt to and dealt by PARTY`: one party in both roles. Its
            // source role needs an object, which the shield filter names by
            // the same declaration.
            trial.enter("effect.prevent.to-and-by");
            trial.require(
                recipient.is_none() && source.is_none(),
                "one party both dealt and dealing the prevented damage",
            )?;
            trial.consume_phrase(&["to", "and", "dealt", "by"])?;
            let party = recognize_party(
                trial,
                PartyRole::Recipient,
                name_links,
                name_failure,
                context,
            )?;
            trial.enter("effect.prevent.to-and-by.object");
            trial.require(
                match &party {
                    DamagePartyNode::Targets(targets) => {
                        selector_guarantees_permanent(&targets.slots[0].selector)
                    }
                    DamagePartyNode::Object(_) => true,
                    DamagePartyNode::Player(_)
                    | DamagePartyNode::ChosenSource(_)
                    | DamagePartyNode::Collection { .. }
                    | DamagePartyNode::Players(_)
                    | DamagePartyNode::Group(_) => false,
                },
                "a permanent that is dealt damage and deals damage",
            )?;
            recipient = Some(party);
            recipient_also_source = true;
        } else if trial
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("to"))
        {
            trial.require(recipient.is_none(), "exactly one damage recipient")?;
            trial.consume("to")?;
            recipient = Some(recognize_recipient_parties(
                trial,
                name_links,
                name_failure,
                context,
            )?);
        } else if trial
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("by"))
        {
            trial.require(
                source.is_none() && !recipient_also_source,
                "exactly one damage source",
            )?;
            trial.consume("by")?;
            source = Some(recognize_party(
                trial,
                PartyRole::Source,
                name_links,
                name_failure,
                context,
            )?);
        } else if trial.peek() == Some(",")
            && trial
                .peek_ahead(1)
                .is_some_and(|raw| raw.eq_ignore_ascii_case("divided"))
        {
            // `, divided as you choose`: the amount is divided among the
            // declared recipients (CR 601.2d).
            trial.enter("effect.prevent.division");
            trial.require(division.is_none(), "exactly one division")?;
            trial.consume(",")?;
            let policy = super::recognize_damage_division(trial)?;
            // A shield records one announced split; `evenly, rounded down`
            // has no prevention reading on any card and stays refused.
            trial.enter("effect.prevent.division.policy");
            trial.require(
                policy == super::DamageDivision::Chosen,
                "`divided as you choose` for a next-N prevention shield",
            )?;
            division = Some(policy);
        } else {
            break;
        }
    }
    let redirect = match consequence {
        ShieldConsequence::Prevent => None,
        ShieldConsequence::Redirect => {
            trial.enter("effect.redirect-damage.consequence");
            let verb = trial
                .peek()
                .filter(|raw| raw.eq_ignore_ascii_case("is") || raw.eq_ignore_ascii_case("are"))
                .ok_or_else(|| trial.fail("`is dealt to` the redirected damage's recipient"))?
                .to_string();
            trial.consume(&verb)?;
            trial.consume_phrase(&["dealt", "to"])?;
            let party = recognize_party(
                trial,
                PartyRole::Redirected,
                name_links,
                name_failure,
                context,
            )?;
            trial.enter("effect.redirect-damage.instead");
            trial.consume("instead")?;
            Some(party)
        }
    };
    trial.enter("effect.prevent.duration");
    let duration = trial.require_value(duration, "the duration `this turn`")?;
    trial.require(
        duration == EffectDurationNode::UntilEndOfCurrentTurn,
        "a damage prevention that lasts for the current turn",
    )?;
    trial.require(
        context.preposed_duration.is_none(),
        "no sentence-level duration for a damage prevention",
    )?;
    let targeted =
        |party: &Option<DamagePartyNode>| matches!(party, Some(DamagePartyNode::Targets(_)));
    trial.enter("effect.prevent.targets");
    trial.require(
        !(targeted(&recipient) && targeted(&source)),
        "at most one target declaration in a damage prevention",
    )?;
    // Several declared recipients: each is protected from all damage, or
    // the next N damage is divided among them; a shared next-N shield over
    // several declared objects has no single reading.
    let plural_recipient = match &recipient {
        Some(DamagePartyNode::Targets(targets)) => targets
            .slots
            .first()
            .is_some_and(|slot| slot.count.is_some() || slot.cardinality.maximum > 1),
        _ => false,
    };
    trial.enter("effect.prevent.division.validation");
    match division {
        Some(_) => trial.require(
            plural_recipient
                && matches!(amount, PreventedDamageAmount::Next(_))
                && consequence == ShieldConsequence::Prevent
                && !recipient_also_source,
            "the next N damage divided among one declared recipient slot",
        )?,
        None => trial.require(
            !plural_recipient || amount == PreventedDamageAmount::All,
            "`all` damage, or a division, over several declared recipients",
        )?,
    }
    Ok(PreventDamageEffectNode {
        amount,
        combat_only,
        recipient,
        source,
        recipient_also_source,
        redirect,
        duration,
        division,
    })
}

#[cfg(test)]
#[path = "damage_prevention_tests.rs"]
mod tests;
