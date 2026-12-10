//! Clauses whose subject is a permanent operand (a declared target, the
//! source, an anaphor, an attached object or a collection) and whose
//! predicate changes that permanent's rules state:
//!
//! ```text
//! Clause    := SUBJECT Predicate
//!            | "All creatures able to block" SUBJECT DURATION "do so" -- CR 509.1c
//!            | "its activated abilities can't be activated" DURATION   -- CR 602.5
//!            | "your life total can't change" DURATION                  -- CR 119.3
//! Predicate := (phases|phase) "out"                         -- CR 702.26b
//!            | (becomes|become) "blocked"                   -- CR 509.1h
//!            | (assigns|assign) "no" "combat" "damage" DURATION -- CR 510.1
//!            | (assigns|assign) (its|their) "combat" "damage" [DURATION]
//!                "as though" (it|they) (wasn't|weren't) "blocked" [DURATION]
//!                                                         -- CR 510.1c
//!            | (assigns|assign) "combat" "damage" "equal" "to" (its|their)
//!                "toughness" "rather" "than" (its|their) "power" DURATION
//!                                                         -- CR 510.1a
//!            | "can't" "be" "regenerated" DURATION          -- CR 701.15
//!            | "can't" "be" "countered" [DURATION]          -- CR 701.6
//!            | (attacks|blocks) [RECIPIENT] WINDOW "if able" -- CR 508.1d, 509.1c
//! ```
//!
//! A coordinated predicate (`... gains haste and assigns ...`) shares the
//! subject the connector proves (`connector::chained_subject`).
//!
//! A requirement, an activation prohibition and a life-total lock are
//! rules an effect sets for a duration (`RuleChangeNode`); each lowers to
//! one engine rule modifier, never to a card-specific operation.
//!
//! The subject is the shared permanent operand; its number selects the
//! verb's agreement (`each` is distributive and singular). A phasing is the
//! ordinary `phase out` keyword action; a combat-damage rule is a temporary
//! marker on each object for the duration (CR 611.2a). The clause claims
//! only after its lemma and particle are read: any other verb stays with the
//! other subject frames.
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    CombatRequirementNode, EffectDurationNode, EffectRecognitionContext, GrantedKeyword,
    LocalEffectNode, LocalObjectReference, PermanentActionAttempt, PermanentEffectReference,
    PermanentKeywordAction, PermanentKeywordActionNode, PermanentOperandNode, SubjectVerbAgreement,
    TemporaryKeywordGrantNode, VerbAgreement, VerbForm, VerbLemma, lookup_verb,
    permanent_operand_is_plural, recognize_contextual_permanent_operand,
    recognize_trailing_or_supplied_duration,
};
use crate::oracle::canonical::automata::{Auxiliary, is_verb_form, lookup_auxiliary};

/// A rule an effect sets for a duration (CR 611.2a).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum RuleChangeNode {
    /// `SUBJECT attacks|blocks [RECIPIENT] WINDOW if able`.
    CombatRequirement(CombatRequirementNode),
    /// `its activated abilities can't be activated DURATION` (CR 602.5):
    /// mana abilities included, as for detain (CR 701.35a).
    ActivationProhibition {
        objects: PermanentOperandNode,
        duration: EffectDurationNode,
    },
    /// `your life total can't change DURATION` (CR 119.3): the ability
    /// controller neither gains nor loses life.
    LifeTotalLock { duration: EffectDurationNode },
    /// `OBJECT can't be countered [DURATION]` (CR 701.6): a declared spell
    /// (or the spell a coordinated predicate shares) can't be countered.
    /// Without a duration the rule lasts while that object is on the stack
    /// (CR 611.2a, 400.7).
    CounterProhibition {
        objects: PermanentOperandNode,
        duration: Option<EffectDurationNode>,
    },
    /// `OBJECTS VERBed this way can't block DURATION` (CR 608.2c, 611.2a):
    /// a rule over the objects an earlier action of the program affected.
    ActionResultRule(ActionResultRuleNode),
}

/// The objects an earlier action of the program affected, restated by a
/// noun (`A creature dealt damage this way`, `Creatures dealt damage this
/// way`), gain restriction markers for a duration. The producer records
/// the objects it actually affected (`bind`, prevented damage is not
/// dealt, CR 615.1); the noun filters them (a damaged planeswalker is no
/// `creature`). The members are fixed when the effect begins (CR 611.2c).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ActionResultRuleNode {
    /// The producing action of the program.
    pub effect_index: usize,
    /// The restated noun.
    pub noun: super::ObjectPredicate,
    pub keywords: Vec<GrantedKeyword>,
    pub duration: EffectDurationNode,
}

impl RuleChangeNode {
    /// The permanents the rule applies to, when it applies to permanents.
    pub(in crate::oracle::canonical) fn objects(&self) -> Option<&PermanentOperandNode> {
        match self {
            Self::CombatRequirement(node) => Some(&node.creatures),
            Self::ActivationProhibition { objects, .. }
            | Self::CounterProhibition { objects, .. } => Some(objects),
            Self::LifeTotalLock { .. } | Self::ActionResultRule(_) => None,
        }
    }

    /// The ordinary duration of the rule; a `this combat` window has none.
    pub(in crate::oracle::canonical) fn duration(&self) -> Option<&EffectDurationNode> {
        match self {
            Self::CombatRequirement(node) => node.duration(),
            Self::ActivationProhibition { duration, .. } | Self::LifeTotalLock { duration } => {
                Some(duration)
            }
            Self::CounterProhibition { duration, .. } => duration.as_ref(),
            Self::ActionResultRule(node) => Some(&node.duration),
        }
    }
}

/// `can't be countered` at the cursor (CR 701.6): the prohibition, the
/// passive auxiliary and the `counter` lemma's past participle.
pub(in crate::oracle::canonical) fn counter_prohibition_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    counter_prohibition_at(cursor, 0)
}

/// `can't be countered [DURATION]` after a subject the parent read: a
/// declared spell or the subject a coordinated predicate shares. A stated
/// duration is the ordinary `this turn` / `until end of turn`; none means
/// the rule lasts while the object stays on the stack. The parent owns the
/// subject's domain: this child never decides that a permanent is a spell.
pub(in crate::oracle::canonical) fn recognize_counter_prohibition_predicate(
    cursor: &mut OracleTokenCursor<'_>,
    objects: PermanentOperandNode,
    context: &EffectRecognitionContext,
) -> MachineResult<RuleChangeNode> {
    cursor.enter("rule-change.counter-prohibition");
    let prohibition = cursor
        .peek()
        .filter(|_| prohibition_word_at(cursor, 0))
        .ok_or_else(|| cursor.fail("`can't`"))?
        .to_owned();
    cursor.consume(&prohibition)?;
    cursor.consume("be")?;
    cursor.enter("rule-change.counter-prohibition.participle");
    let participle = cursor
        .peek()
        .filter(|raw| is_verb_form(raw, VerbLemma::Counter, VerbForm::PastParticiple))
        .ok_or_else(|| cursor.fail("`countered`"))?
        .to_owned();
    cursor.consume(&participle)?;
    cursor.enter("rule-change.counter-prohibition.duration");
    let duration =
        recognize_trailing_or_supplied_duration(cursor, context.preposed_duration.as_ref())?;
    Ok(RuleChangeNode::CounterProhibition {
        objects,
        duration: (duration != EffectDurationNode::Indefinite).then_some(duration),
    })
}

fn prohibition_word_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    cursor.peek_ahead(offset).is_some_and(|raw| {
        lookup_auxiliary(raw).is_some_and(|(auxiliary, _)| auxiliary == Auxiliary::Cannot)
    })
}

/// `activated abilities can't be activated` at `offset`.
fn activation_prohibition_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    word_at(cursor, offset, "activated")
        && word_at(cursor, offset + 1, "abilities")
        && prohibition_word_at(cursor, offset + 2)
        && word_at(cursor, offset + 3, "be")
        && word_at(cursor, offset + 4, "activated")
}

/// `its activated abilities can't be activated DURATION`: `its` names the
/// proven permanent antecedent of the clause (the declared target of the
/// previous action, the source, a bound object).
fn recognize_activation_prohibition(
    cursor: &mut OracleTokenCursor<'_>,
    context: &EffectRecognitionContext,
) -> MachineResult<RuleChangeNode> {
    cursor.enter("rule-change.activation-prohibition.owner");
    cursor.consume("its")?;
    let objects = match super::permanent_subject::proven_permanent_antecedent(context)
        .ok_or_else(|| cursor.fail("a proven permanent antecedent for `its`"))?
    {
        PermanentEffectReference::Source(source) => PermanentOperandNode::Reference(source),
        other => PermanentOperandNode::BoundReference(other),
    };
    cursor.enter("rule-change.activation-prohibition");
    cursor.consume_phrase(&["activated", "abilities"])?;
    let prohibition = cursor
        .peek()
        .ok_or_else(|| cursor.fail("`can't`"))?
        .to_owned();
    cursor.consume(&prohibition)?;
    cursor.consume_phrase(&["be", "activated"])?;
    cursor.enter("rule-change.activation-prohibition.duration");
    let duration =
        recognize_trailing_or_supplied_duration(cursor, context.preposed_duration.as_ref())?;
    cursor.require(
        duration != EffectDurationNode::Indefinite,
        "a duration for the activation prohibition (`this turn`, `until your next turn`)",
    )?;
    Ok(RuleChangeNode::ActivationProhibition { objects, duration })
}

/// `your life total can't change` at the cursor.
fn life_total_lock_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_at(cursor, 0, "your")
        && word_at(cursor, 1, "life")
        && word_at(cursor, 2, "total")
        && prohibition_word_at(cursor, 3)
        && word_at(cursor, 4, "change")
}

fn recognize_life_total_lock(
    cursor: &mut OracleTokenCursor<'_>,
    context: &EffectRecognitionContext,
) -> MachineResult<RuleChangeNode> {
    cursor.enter("rule-change.life-total-lock");
    cursor.consume_phrase(&["your", "life", "total"])?;
    let prohibition = cursor
        .peek()
        .ok_or_else(|| cursor.fail("`can't`"))?
        .to_owned();
    cursor.consume(&prohibition)?;
    cursor.consume("change")?;
    cursor.enter("rule-change.life-total-lock.duration");
    let duration =
        recognize_trailing_or_supplied_duration(cursor, context.preposed_duration.as_ref())?;
    cursor.require(
        duration != EffectDurationNode::Indefinite,
        "a duration for the life-total lock (`until end of turn`, `until your next turn`)",
    )?;
    Ok(RuleChangeNode::LifeTotalLock { duration })
}

/// Runs a frame child transactionally: the claim was made lexically, so a
/// failure belongs to the child.
fn claimed(
    cursor: &mut OracleTokenCursor<'_>,
    read: impl FnOnce(&mut OracleTokenCursor<'_>) -> MachineResult<LocalEffectNode>,
) -> PermanentActionAttempt {
    let mut trial = cursor.clone();
    match read(&mut trial) {
        Ok(node) => {
            *cursor = trial;
            PermanentActionAttempt::Parsed(node)
        }
        Err(failure) => PermanentActionAttempt::FailedCommitted(failure),
    }
}

/// The verb agreement of a requirement after `subject`: the bare verb after
/// a causative `have`, the plural verb after a plural (not distributive)
/// subject, the singular verb otherwise.
fn requirement_agreement(
    subject: &PermanentOperandNode,
    distributive: bool,
    context: &EffectRecognitionContext,
) -> VerbAgreement {
    if context.subject_verb_agreement == SubjectVerbAgreement::BareInfinitive
        || (permanent_operand_is_plural(subject) && !distributive)
    {
        VerbAgreement::Base
    } else {
        VerbAgreement::ThirdPersonSingular
    }
}

/// The predicate a permanent subject takes in this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ObjectRulePredicate {
    PhaseOut,
    AssignsNoCombatDamage,
    /// `can't be regenerated DURATION` (CR 701.15): no regeneration shield
    /// replaces the object's destruction while the marker lasts.
    CannotBeRegenerated,
    /// `becomes blocked` (CR 509.1h): the ordinary keyword action. A
    /// following `by` names a blocker and is not this predicate.
    BecomeBlocked,
    /// `assigns its combat damage [DURATION] as though it weren't blocked`
    /// (CR 510.1c): a temporary marker on each object.
    AssignsAsThoughUnblocked,
    /// `assigns combat damage equal to its toughness rather than its power`
    /// (CR 510.1a): a temporary marker on each object.
    AssignsUsingToughness,
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

/// The predicate whose lemma and marker words start at the cursor, in any
/// agreement, with the verb form it is written in.
fn predicate_at(cursor: &OracleTokenCursor<'_>) -> Option<(ObjectRulePredicate, Vec<VerbForm>)> {
    let verb = cursor.peek()?;
    // The modal prohibition takes no agreement: every subject number writes
    // `can't be regenerated`.
    if lookup_auxiliary(verb).is_some_and(|(auxiliary, _)| auxiliary == Auxiliary::Cannot)
        && word_at(cursor, 1, "be")
        && cursor
            .peek_ahead(2)
            .is_some_and(|raw| is_verb_form(raw, VerbLemma::Regenerate, VerbForm::PastParticiple))
    {
        return Some((
            ObjectRulePredicate::CannotBeRegenerated,
            vec![VerbForm::Base, VerbForm::ThirdPersonSingular],
        ));
    }
    if let Some((_, forms)) = lookup_verb(verb, &[VerbLemma::Phase])
        && word_at(cursor, 1, "out")
    {
        return Some((ObjectRulePredicate::PhaseOut, forms));
    }
    if let Some((_, forms)) = lookup_verb(verb, &[VerbLemma::Become])
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| is_verb_form(raw, VerbLemma::Block, VerbForm::PastParticiple))
        && !word_at(cursor, 2, "by")
    {
        return Some((ObjectRulePredicate::BecomeBlocked, forms));
    }
    if let Some((_, forms)) = lookup_verb(verb, &[VerbLemma::Assign]) {
        if word_at(cursor, 1, "no") && word_at(cursor, 2, "combat") && word_at(cursor, 3, "damage")
        {
            return Some((ObjectRulePredicate::AssignsNoCombatDamage, forms));
        }
        if possessive_at(cursor, 1).is_some()
            && word_at(cursor, 2, "combat")
            && word_at(cursor, 3, "damage")
        {
            return Some((ObjectRulePredicate::AssignsAsThoughUnblocked, forms));
        }
        if word_at(cursor, 1, "combat")
            && word_at(cursor, 2, "damage")
            && word_at(cursor, 3, "equal")
            && word_at(cursor, 4, "to")
        {
            return Some((ObjectRulePredicate::AssignsUsingToughness, forms));
        }
    }
    None
}

/// The number a possessive determiner `its|their` agrees with at `offset`:
/// `Some(true)` for the plural `their`.
fn possessive_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<bool> {
    if word_at(cursor, offset, "its") {
        Some(false)
    } else if word_at(cursor, offset, "their") {
        Some(true)
    } else {
        None
    }
}

/// Consumes the possessive determiner that agrees with the subject's number
/// (`each creature ... its`, `creatures ... their`).
fn consume_agreeing_possessive(
    cursor: &mut OracleTokenCursor<'_>,
    plural: bool,
) -> MachineResult<()> {
    let expected = if plural { "their" } else { "its" };
    cursor.require(
        possessive_at(cursor, 0) == Some(plural),
        if plural {
            "`their` agreeing with the plural subject"
        } else {
            "`its` agreeing with the singular subject"
        },
    )?;
    cursor.consume(expected)
}

/// `wasn't|weren't`, with either apostrophe.
fn is_negated_past_be(raw: &str) -> bool {
    let normalized = raw.replace('\u{2019}', "'");
    normalized.eq_ignore_ascii_case("weren't") || normalized.eq_ignore_ascii_case("wasn't")
}

/// An ordinary temporary duration, read where the clause states it or
/// supplied by a preposed `until end of turn`; never twice and never absent.
fn required_rule_duration(
    cursor: &mut OracleTokenCursor<'_>,
    stated: Option<EffectDurationNode>,
    context: &EffectRecognitionContext,
    expected: &'static str,
) -> MachineResult<EffectDurationNode> {
    let duration = match stated {
        Some(duration) => {
            cursor.require(
                context.preposed_duration.is_none() && !super::effect_duration_starts(cursor),
                "one duration for the combat-damage rule",
            )?;
            duration
        }
        None => {
            recognize_trailing_or_supplied_duration(cursor, context.preposed_duration.as_ref())?
        }
    };
    cursor.require(duration != EffectDurationNode::Indefinite, expected)?;
    Ok(duration)
}

/// `SUBJECT phases out` / `SUBJECT assigns no combat damage this turn`. The
/// subject is tentative until the predicate's lemma is read.
pub(in crate::oracle::canonical) fn try_recognize_object_rule_clause(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> PermanentActionAttempt {
    // Frames claimed by their own head words, before any subject is read.
    if super::all_able_blockers_starts(cursor) {
        return claimed(cursor, |cursor| {
            super::recognize_all_able_blockers(cursor, name_links, name_failure, context)
                .map(LocalEffectNode::TemporaryKeywordGrant)
        });
    }
    if word_at(cursor, 0, "its") && activation_prohibition_at(cursor, 1) {
        return claimed(cursor, |cursor| {
            recognize_activation_prohibition(cursor, context).map(LocalEffectNode::RuleChange)
        });
    }
    if life_total_lock_starts(cursor) {
        return claimed(cursor, |cursor| {
            recognize_life_total_lock(cursor, context).map(LocalEffectNode::RuleChange)
        });
    }
    // `X gains haste until end of turn and attacks this combat if able`:
    // the coordinated verb shares the previous action's proven subject.
    let chained = super::chained_subject(context);
    if let Some(subject) = chained.clone()
        && super::combat_requirement_starts(cursor)
    {
        let agreement = requirement_agreement(&subject, false, context);
        return claimed(cursor, |cursor| {
            super::recognize_combat_requirement(
                cursor,
                subject,
                agreement,
                name_links,
                name_failure,
                context,
            )
            .map(|node| LocalEffectNode::RuleChange(RuleChangeNode::CombatRequirement(node)))
        });
    }
    // `Target spell becomes black and can't be countered this turn`: the
    // counter prohibition of the subject the coordinated predicate shares
    // (the sequence installs a declared spell only before this predicate).
    if let Some(subject) = chained.clone()
        && counter_prohibition_starts(cursor)
    {
        return claimed(cursor, |cursor| {
            recognize_counter_prohibition_predicate(cursor, subject, context)
                .map(LocalEffectNode::RuleChange)
        });
    }
    // `... gets +2/+0 and assigns combat damage equal to its toughness ...`:
    // a rule predicate coordinated with the previous action's subject.
    if let Some(subject) = chained
        && let Some((predicate, forms)) = predicate_at(cursor)
        && predicate != ObjectRulePredicate::CannotBeRegenerated
    {
        return claimed(cursor, |cursor| {
            recognize_object_rule_predicate(cursor, predicate, &forms, subject, false, context)
        });
    }
    let distributive = word_at(cursor, 0, "each");
    let mut subject_end = cursor.clone();
    let subject = match recognize_contextual_permanent_operand(
        &mut subject_end,
        name_links,
        name_failure,
        context,
    ) {
        Ok(subject) => subject,
        Err(failure) => return PermanentActionAttempt::RejectedCandidate(failure),
    };
    if super::combat_requirement_starts(&subject_end) {
        // `Target creature blocks this creature this turn if able`: the
        // subject's requirement, claimed by its verb and `if able`.
        let agreement = requirement_agreement(&subject, distributive, context);
        let mut trial = subject_end;
        return match super::recognize_combat_requirement(
            &mut trial,
            subject,
            agreement,
            name_links,
            name_failure,
            context,
        ) {
            Ok(node) => {
                *cursor = trial;
                PermanentActionAttempt::Parsed(LocalEffectNode::RuleChange(
                    RuleChangeNode::CombatRequirement(node),
                ))
            }
            Err(failure) => PermanentActionAttempt::FailedCommitted(failure),
        };
    }
    let Some((predicate, forms)) = predicate_at(&subject_end) else {
        return PermanentActionAttempt::NotClaimed;
    };
    // Without a duration, `It can't be regenerated.` is the amendment of a
    // destruction (CR 701.19c), owned by the destroy frames: no claim here.
    if predicate == ObjectRulePredicate::CannotBeRegenerated
        && context.preposed_duration.is_none()
        && !(word_at(&subject_end, 3, "this") || word_at(&subject_end, 3, "until"))
    {
        return PermanentActionAttempt::NotClaimed;
    }
    let mut trial = subject_end;
    match recognize_object_rule_predicate(
        &mut trial,
        predicate,
        &forms,
        subject,
        distributive,
        context,
    ) {
        Ok(node) => {
            *cursor = trial;
            PermanentActionAttempt::Parsed(node)
        }
        Err(failure) => PermanentActionAttempt::FailedCommitted(failure),
    }
}

/// `NAME and up to one other target creature can't be blocked this turn`,
/// `this creature and target creature you control each get +1/+1 until
/// end of turn` (CR 608.2c, 611.2a): a coordinated subject of one singular
/// object (the source or a bound anaphor) and a second permanent operand.
///
/// ```text
/// Coordinated := SINGULAR "and" OPERAND ["each" | "both"] PREDICATE
/// PREDICATE   := get ... | gain ... | COMBAT-CLAUSE | become ... | don't untap ...
/// ```
///
/// The plural predicate is the shared verb-chain predicate of a supplied
/// subject (`permanent_action.rs`), read once per member from the same
/// start; both members must end at the same token. One ordinary action per
/// member results, in written order; no combined operation exists.
/// `Ok(None)` makes no claim (the subject or the predicate start is not
/// this frame's); once the predicate starts, failures are committed.
pub(in crate::oracle::canonical) fn try_recognize_coordinated_object_subjects(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<Option<Vec<LocalEffectNode>>> {
    if context.subject_verb_agreement != SubjectVerbAgreement::Finite {
        return Ok(None);
    }
    let mut first_end = cursor.clone();
    let Ok(first) =
        recognize_contextual_permanent_operand(&mut first_end, name_links, name_failure, context)
    else {
        return Ok(None);
    };
    let singular_first = match &first {
        PermanentOperandNode::Reference(_) => true,
        PermanentOperandNode::BoundReference(reference) => super::singular_reference(*reference),
        _ => false,
    };
    if !singular_first || !word_at(&first_end, 0, "and") {
        return Ok(None);
    }
    let mut second_end = first_end.clone();
    if second_end.advance_to(second_end.position() + 1).is_err() {
        return Ok(None);
    }
    let Ok(second) =
        recognize_contextual_permanent_operand(&mut second_end, name_links, name_failure, context)
    else {
        return Ok(None);
    };
    let second_end_position = second_end.position();
    let mut predicate_start = second_end;
    if word_at(&predicate_start, 0, "each") || word_at(&predicate_start, 0, "both") {
        let _ = predicate_start.advance_to(predicate_start.position() + 1);
    }
    if !coordinated_predicate_starts(&predicate_start) {
        return Ok(None);
    }
    // `other` and `it` in the second subject name the first one (CR
    // 608.2c), which the shared operand reader resolves only when the first
    // subject is the source: there `other` excludes it and `it` reads it.
    // Another first subject (`enchanted creature and other creatures that
    // share a creature type with it`) has no such binding yet.
    let first_is_source = matches!(
        &first,
        PermanentOperandNode::Reference(LocalObjectReference::SourceSelf)
            | PermanentOperandNode::BoundReference(PermanentEffectReference::Source(
                LocalObjectReference::SourceSelf
            ))
    );
    if !first_is_source {
        let mut second_start = first_end.clone();
        second_start.advance_to(second_start.position() + 1)?;
        let width = second_end_position - second_start.position();
        if (0..width).any(|offset| {
            second_start.peek_ahead(offset).is_some_and(|raw| {
                ["other", "another", "it", "its", "it's"]
                    .iter()
                    .any(|word| raw.eq_ignore_ascii_case(word))
            })
        }) {
            second_start.enter("object-rule.coordinated-subjects.relative-second");
            return Err(second_start.fail(
                "a second coordinated subject relative to a first subject other than the source (`other` / `it` naming that subject, CR 608.2c; unsupported)",
            ));
        }
    }
    // The subjects and a plural predicate this frame reads own the clause.
    for member in [&first, &second] {
        if let Some(failure) = super::permanent_action::subject_context_failure(
            cursor,
            member,
            &predicate_start,
            context,
        ) {
            return Err(failure);
        }
    }
    let mut nodes = Vec::with_capacity(2);
    let mut end: Option<OracleTokenCursor<'_>> = None;
    for member in [first, second] {
        let mut trial = predicate_start.clone();
        trial.enter("object-rule.coordinated-subjects.predicate");
        match super::permanent_action::recognize_verb_chain_action(
            &mut trial,
            member,
            VerbAgreement::Base,
            super::TypeChangeNumber::Plural,
            name_links,
            name_failure,
            context,
        ) {
            PermanentActionAttempt::Parsed(node) => nodes.push(node),
            PermanentActionAttempt::FailedCommitted(failure)
            | PermanentActionAttempt::RejectedCandidate(failure) => return Err(failure),
            PermanentActionAttempt::NotClaimed => {
                return Err(trial.fail("a plural predicate shared by the coordinated subjects"));
            }
        }
        // One written choice (`each become the color of your choice`) is
        // one decision shared by every subject (CR 608.2d); the predicate
        // read once per member would declare it once per member.
        if let Some(LocalEffectNode::BecomeTypes(change)) = nodes.last()
            && change.declares_resolution_choice()
        {
            trial.enter("object-rule.coordinated-subjects.shared-choice");
            return Err(trial.fail(
                "a shared predicate without a resolution choice (one choice for every coordinated subject is not lowered; unsupported)",
            ));
        }
        if let Some(previous) = &end {
            trial.enter("object-rule.coordinated-subjects.shared-predicate");
            trial.require(
                trial.position() == previous.position(),
                "the same predicate read for every coordinated subject",
            )?;
        }
        end = Some(trial);
    }
    if let Some(end) = end {
        *cursor = end;
    }
    Ok(Some(nodes))
}

/// The plural predicates a coordinated object subject shares: a stat
/// change, a keyword grant, the combat clause, a characteristic change or
/// the negated untap clause. Lexical lookahead only.
fn coordinated_predicate_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor.peek().is_some_and(|raw| {
        is_verb_form(raw, VerbLemma::Get, VerbForm::Base)
            || is_verb_form(raw, VerbLemma::Gain, VerbForm::Base)
    }) || super::combat_clause_starts(cursor)
        || super::untap_restriction_starts(cursor)
        || super::become_types::characteristic_change_verb_starts(
            cursor,
            VerbAgreement::Base,
            super::TypeChangeNumber::Plural,
        )
}

fn recognize_object_rule_predicate(
    cursor: &mut OracleTokenCursor<'_>,
    predicate: ObjectRulePredicate,
    forms: &[VerbForm],
    subject: PermanentOperandNode,
    distributive: bool,
    context: &EffectRecognitionContext,
) -> MachineResult<LocalEffectNode> {
    cursor.enter("object-rule.agreement");
    // A plural subject takes the base form; a singular or distributive
    // (`each creature ...`) subject the third person singular; the object of
    // a causative `have` the bare infinitive whatever its number.
    let plural = permanent_operand_is_plural(&subject) && !distributive;
    let bare = context.subject_verb_agreement == SubjectVerbAgreement::BareInfinitive;
    let expected = if plural || bare {
        VerbForm::Base
    } else {
        VerbForm::ThirdPersonSingular
    };
    cursor.require(
        forms.contains(&expected),
        match expected {
            VerbForm::Base => "the plural verb form a plural subject requires",
            _ => "the singular verb form a singular subject requires",
        },
    )?;
    cursor.require(
        !(bare && predicate == ObjectRulePredicate::BecomeBlocked),
        "a subject that becomes blocked itself, not the object of `have`",
    )?;
    cursor.advance_to(cursor.position() + 1)?;
    match predicate {
        ObjectRulePredicate::CannotBeRegenerated => {
            cursor.enter("object-rule.cannot-be-regenerated");
            cursor.consume("be")?;
            cursor.advance_to(cursor.position() + 1)?;
            cursor.enter("object-rule.cannot-be-regenerated.duration");
            let duration = recognize_trailing_or_supplied_duration(
                cursor,
                context.preposed_duration.as_ref(),
            )?;
            // `It can't be regenerated.` after `destroy` amends that
            // destruction (CR 701.19c); it is not a lasting rule here.
            cursor.require(
                duration != EffectDurationNode::Indefinite,
                "a duration for the regeneration prohibition (`this turn`)",
            )?;
            Ok(LocalEffectNode::TemporaryKeywordGrant(
                TemporaryKeywordGrantNode {
                    objects: subject,
                    keywords: vec![GrantedKeyword::CantBeRegenerated],
                    abilities: Vec::new(),
                    duration,
                },
            ))
        }
        ObjectRulePredicate::PhaseOut => {
            cursor.enter("object-rule.phase-out");
            cursor.consume("out")?;
            Ok(LocalEffectNode::PermanentKeywordAction(
                PermanentKeywordActionNode {
                    action: PermanentKeywordAction::PhaseOut,
                    targets: subject,
                    quantity: None,
                },
            ))
        }
        ObjectRulePredicate::BecomeBlocked => {
            cursor.enter("object-rule.become-blocked");
            cursor.consume("blocked")?;
            Ok(LocalEffectNode::PermanentKeywordAction(
                PermanentKeywordActionNode {
                    action: PermanentKeywordAction::BecomeBlocked,
                    targets: subject,
                    quantity: None,
                },
            ))
        }
        ObjectRulePredicate::AssignsAsThoughUnblocked => {
            cursor.enter("object-rule.as-though-unblocked");
            consume_agreeing_possessive(cursor, plural)?;
            cursor.consume_phrase(&["combat", "damage"])?;
            cursor.enter("object-rule.as-though-unblocked.window");
            // `assign their combat damage this turn as though ...`: the
            // window may stand between the object and `as though`, either a
            // written `until`/`for as long as` duration or `this turn`.
            let this_turn = cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("this"))
                && cursor
                    .peek_ahead(1)
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("turn"));
            let stated = if this_turn || super::effect_duration_starts(cursor) {
                Some(super::recognize_effect_duration(cursor)?)
            } else {
                None
            };
            cursor.enter("object-rule.as-though-unblocked.as-though");
            cursor.consume_phrase(&["as", "though"])?;
            cursor.consume(if plural { "they" } else { "it" })?;
            let negated = cursor
                .peek()
                .filter(|raw| is_negated_past_be(raw))
                .map(str::to_owned)
                .ok_or_else(|| cursor.fail("`weren't blocked`"))?;
            cursor.consume(&negated)?;
            cursor.consume("blocked")?;
            cursor.enter("object-rule.as-though-unblocked.duration");
            let duration = required_rule_duration(
                cursor,
                stated,
                context,
                "a duration for the combat-damage rule (`this turn`)",
            )?;
            Ok(LocalEffectNode::TemporaryKeywordGrant(
                TemporaryKeywordGrantNode {
                    objects: subject,
                    keywords: vec![GrantedKeyword::AssignsCombatDamageAsThoughUnblocked],
                    abilities: Vec::new(),
                    duration,
                },
            ))
        }
        ObjectRulePredicate::AssignsUsingToughness => {
            cursor.enter("object-rule.toughness-damage");
            cursor.consume_phrase(&["combat", "damage", "equal", "to"])?;
            consume_agreeing_possessive(cursor, plural)?;
            cursor.consume_phrase(&["toughness", "rather", "than"])?;
            consume_agreeing_possessive(cursor, plural)?;
            cursor.consume("power")?;
            cursor.enter("object-rule.toughness-damage.duration");
            let duration = required_rule_duration(
                cursor,
                None,
                context,
                "a duration for the combat-damage rule (`this turn`)",
            )?;
            Ok(LocalEffectNode::TemporaryKeywordGrant(
                TemporaryKeywordGrantNode {
                    objects: subject,
                    keywords: vec![GrantedKeyword::AssignsCombatDamageUsingToughness],
                    abilities: Vec::new(),
                    duration,
                },
            ))
        }
        ObjectRulePredicate::AssignsNoCombatDamage => {
            cursor.enter("object-rule.no-combat-damage");
            cursor.consume_phrase(&["no", "combat", "damage"])?;
            cursor.enter("object-rule.no-combat-damage.duration");
            let duration = recognize_trailing_or_supplied_duration(
                cursor,
                context.preposed_duration.as_ref(),
            )?;
            cursor.require(
                duration != EffectDurationNode::Indefinite,
                "a duration for the combat-damage rule (`this turn`)",
            )?;
            Ok(LocalEffectNode::TemporaryKeywordGrant(
                TemporaryKeywordGrantNode {
                    objects: subject,
                    keywords: vec![GrantedKeyword::AssignsNoCombatDamage],
                    abilities: Vec::new(),
                    duration,
                },
            ))
        }
    }
}

/// True when `remove OBJECTS from combat` starts here: the `remove` lemma
/// whose clause reaches `from combat` without a counter noun.
pub(in crate::oracle::canonical) fn remove_from_combat_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    if !cursor.peek().is_some_and(|raw| {
        crate::oracle::canonical::automata::is_verb_form(raw, VerbLemma::Remove, VerbForm::Base)
    }) {
        return false;
    }
    for offset in 1.. {
        let Some(raw) = cursor.peek_ahead(offset) else {
            return false;
        };
        if matches!(raw, "." | ";" | ":")
            || raw.eq_ignore_ascii_case("counter")
            || raw.eq_ignore_ascii_case("counters")
        {
            return false;
        }
        if raw.eq_ignore_ascii_case("from") {
            return word_at(cursor, offset + 1, "combat");
        }
    }
    false
}

/// `remove OBJECTS from combat` (CR 506.4): the objects are the shared
/// permanent operand; the action is the ordinary keyword-action node.
pub(in crate::oracle::canonical) fn recognize_remove_from_combat(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<PermanentKeywordActionNode> {
    cursor.enter("effect.remove-from-combat.verb");
    crate::oracle::canonical::automata::consume_lemma(
        cursor,
        VerbLemma::Remove,
        crate::oracle::canonical::automata::VerbAgreement::Base,
    )?;
    cursor.enter("effect.remove-from-combat.objects");
    let targets =
        recognize_contextual_permanent_operand(cursor, name_links, name_failure, context)?;
    cursor.enter("effect.remove-from-combat.relation");
    cursor.consume_phrase(&["from", "combat"])?;
    Ok(PermanentKeywordActionNode {
        action: PermanentKeywordAction::RemoveFromCombat,
        targets,
        quantity: None,
    })
}

/// A sentence restating the spell a next-spell rule just named (`The next
/// creature spell you cast this turn can be cast as though it had flash.
/// That spell can't be countered. That creature enters with an additional
/// +1/+1 counter on it.`): one more modification of the same matched cast,
/// applied by the one rule when it is consumed (CR 611.2a). The spell is
/// not on the stack when the rule is made, so no ordinary object operand
/// can reach it; the rider belongs to the rule that names it.
///
/// ```text
/// Rider   := "that" Nominal (CounterProhibition | Entry)
/// Nominal := a singular nominal the rule's spell query implies
/// CounterProhibition := "can't" "be" "countered"            -- CR 701.6
/// Entry   := "enters" EntryCounters (shared, one counter kind)
///                                         -- CR 614.1c, 400.7
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum NextSpellRider {
    /// `That spell can't be countered.`
    CantBeCountered,
    /// `That creature enters with an additional +1/+1 counter on it.`: the
    /// permanent the matched spell becomes enters with `count` more
    /// `counter` counters (a positive literal; the rule is made before the
    /// spell exists, so no quantity is read from it).
    EntersWithCounters {
        counter: crate::oracle::counter_name::CounterName,
        count: i64,
    },
}

/// `can't be countered` at `offset`: the prohibition, the passive auxiliary
/// and the `counter` lemma's past participle.
fn counter_prohibition_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    prohibition_word_at(cursor, offset)
        && word_at(cursor, offset + 1, "be")
        && cursor
            .peek_ahead(offset + 2)
            .is_some_and(|raw| is_verb_form(raw, VerbLemma::Counter, VerbForm::PastParticiple))
}

/// The spell query of the next-spell rule `effect` makes, if it makes one.
fn next_spell_antecedent(effect: &LocalEffectNode) -> Option<&super::ObjectPredicate> {
    match effect {
        LocalEffectNode::TemporaryPlayerPermission(node) => match &node.rule {
            super::TemporaryRuleNode::NextSpell { spells, .. } => Some(spells),
            _ => None,
        },
        _ => None,
    }
}

/// The singular nominal after a demonstrative `that` at the cursor.
fn demonstrative_nominal(cursor: &OracleTokenCursor<'_>) -> Option<super::TargetNominal> {
    if !word_at(cursor, 0, "that") {
        return None;
    }
    let (nominal, number) = super::nominal_number(cursor.peek_ahead(1)?)?;
    (number == super::GrammaticalNumber::Singular).then_some(nominal)
}

/// Whether `nominal` names the spell a next-spell rule over `spells`
/// matches: `spell` itself, or a nominal the query implies (`creature`
/// after `the next creature spell`).
fn nominal_names_next_spell(
    spells: &super::ObjectPredicate,
    nominal: super::TargetNominal,
) -> bool {
    nominal == super::TargetNominal::Domain(super::ObjectKind::Spell)
        || super::predicate_names_nominal(spells, nominal)
}

/// Lexical lookahead for a rider: the sentence just closed made a
/// next-spell rule, a demonstrative names its spell, and one rider
/// predicate head follows. Without that antecedent the sentence stays with
/// the ordinary subject frames, which keep their own diagnostics.
pub(in crate::oracle::canonical) fn next_spell_rider_starts(
    cursor: &OracleTokenCursor<'_>,
    antecedent: Option<&LocalEffectNode>,
) -> bool {
    let (Some(spells), Some(nominal)) = (
        antecedent.and_then(next_spell_antecedent),
        demonstrative_nominal(cursor),
    ) else {
        return false;
    };
    nominal_names_next_spell(spells, nominal)
        && (counter_prohibition_at(cursor, 2)
            || (word_at(cursor, 2, "enters") && word_at(cursor, 3, "with")))
}

/// Reads one rider and records it on the next-spell rule it restates. A
/// quantity, counter or nominal the rule cannot apply fails explicitly.
pub(in crate::oracle::canonical) fn recognize_next_spell_rider(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<&mut LocalEffectNode>,
) -> MachineResult<()> {
    cursor.enter("effect.next-spell-rider.antecedent");
    let Some(LocalEffectNode::TemporaryPlayerPermission(node)) = antecedent else {
        return Err(cursor.fail("a next-spell rule the sentence restates"));
    };
    let super::TemporaryRuleNode::NextSpell { spells, riders, .. } = &mut node.rule else {
        return Err(cursor.fail("a next-spell rule the sentence restates"));
    };
    cursor.enter("effect.next-spell-rider.subject");
    let nominal = demonstrative_nominal(cursor);
    let nominal = cursor.require_value(nominal, "`that` and a singular nominal")?;
    cursor.require(
        nominal_names_next_spell(spells, nominal),
        "a nominal the next spell's query implies",
    )?;
    let noun = cursor
        .peek_ahead(1)
        .ok_or_else(|| cursor.fail("the restated spell's nominal"))?
        .to_owned();
    cursor.consume("that")?;
    cursor.consume(&noun)?;
    if counter_prohibition_at(cursor, 0) {
        cursor.enter("effect.next-spell-rider.counter-prohibition");
        let prohibition = cursor
            .peek()
            .ok_or_else(|| cursor.fail("`can't`"))?
            .to_owned();
        cursor.consume(&prohibition)?;
        cursor.consume("be")?;
        let participle = cursor
            .peek()
            .ok_or_else(|| cursor.fail("`countered`"))?
            .to_owned();
        cursor.consume(&participle)?;
        riders.push(NextSpellRider::CantBeCountered);
        return Ok(());
    }
    // The permanent the spell becomes is a new object (CR 400.7): only a
    // permanent nominal names it.
    cursor.enter("effect.next-spell-rider.entry");
    cursor.require(
        matches!(nominal, super::TargetNominal::CardType(card_type) if card_type.is_permanent_type()),
        "a permanent nominal for the permanent the next spell becomes",
    )?;
    cursor.consume("enters")?;
    let counters = super::recognize_scaled_entry_counters(cursor)?;
    cursor.enter("effect.next-spell-rider.entry.counter");
    let [super::EntryCounterNode { counter, count }] =
        <[super::EntryCounterNode; 1]>::try_from(counters)
            .map_err(|_| cursor.fail("one counter kind the next spell's permanent enters with"))?;
    let count = match count {
        super::NumericExpression::Atom(super::NumericAtom::Integer(count)) if count > 0 => count,
        _ => {
            return Err(cursor.fail("a positive literal counter quantity"));
        }
    };
    riders.push(NextSpellRider::EntersWithCounters { counter, count });
    Ok(())
}

/// The restriction markers a restated result takes, and the width of the
/// predicate: `can't be regenerated` (CR 701.15), `can't block`, `can't
/// attack`, `can't attack or block` (CR 508.1c, 509.1b).
fn result_rule_keywords_at(cursor: &OracleTokenCursor<'_>) -> Option<(Vec<GrantedKeyword>, usize)> {
    if !prohibition_word_at(cursor, 0) {
        return None;
    }
    let base = |offset: usize, lemma: VerbLemma| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| is_verb_form(raw, lemma, VerbForm::Base))
    };
    if word_at(cursor, 1, "be")
        && cursor
            .peek_ahead(2)
            .is_some_and(|raw| is_verb_form(raw, VerbLemma::Regenerate, VerbForm::PastParticiple))
    {
        return Some((vec![GrantedKeyword::CantBeRegenerated], 3));
    }
    if base(1, VerbLemma::Attack) && word_at(cursor, 2, "or") && base(3, VerbLemma::Block) {
        return Some((
            vec![GrantedKeyword::CantAttack, GrantedKeyword::CantBlock],
            4,
        ));
    }
    if base(1, VerbLemma::Attack) {
        return Some((vec![GrantedKeyword::CantAttack], 2));
    }
    if base(1, VerbLemma::Block) {
        return Some((vec![GrantedKeyword::CantBlock], 2));
    }
    None
}

/// An optional indefinite article before a singular restated noun (`A
/// creature dealt damage this way`).
fn consume_indefinite_article(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    if word_at(cursor, 0, "a") || word_at(cursor, 0, "an") {
        let article = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&article)?;
    }
    Ok(())
}

/// The restated results this frame reads: permanents an action dealt
/// damage to (CR 120.3). Other verbs keep their own frames (a destruction's
/// `can't be regenerated` rider, `destroy_regeneration.rs`).
fn result_rule_verb(verb: super::ActionResultVerb) -> bool {
    verb == super::ActionResultVerb::DealtDamage
}

/// Lexical lookahead: a restated result of this frame's verbs followed by
/// one of its predicates. It proves no antecedent.
pub(in crate::oracle::canonical) fn action_result_rule_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let mut trial = cursor.clone();
    consume_indefinite_article(&mut trial).is_ok()
        && super::action_result_reference_starts(&trial)
        && super::recognize_action_result_reference(&mut trial)
            .is_ok_and(|reference| result_rule_verb(reference.verb))
        && result_rule_keywords_at(&trial).is_some()
}

/// Reads `[a|an] OBJECTS VERBed this way PREDICATE DURATION`. The program
/// owns its earlier actions, so it passes them: the nearest earlier action
/// of the restated verb is the producer, never skipped for an older one.
/// A noun outside the permanent domain, an adjunct, or a missing or
/// indefinite duration fails explicitly.
pub(in crate::oracle::canonical) fn recognize_action_result_rule(
    cursor: &mut OracleTokenCursor<'_>,
    effects: &[LocalEffectNode],
) -> MachineResult<RuleChangeNode> {
    cursor.enter("rule-change.action-result.objects");
    consume_indefinite_article(cursor)?;
    let reference = super::recognize_action_result_reference(cursor)?;
    super::require_no_result_adjuncts(cursor, &reference)?;
    cursor.enter("rule-change.action-result.antecedent");
    cursor.require(
        result_rule_verb(reference.verb),
        "a restated result of permanents an action dealt damage to",
    )?;
    let producer = effects
        .iter()
        .rposition(|effect| super::action_result_verb_produced_by(reference.verb, effect));
    let effect_index = cursor.require_value(
        producer,
        "an earlier action of this program whose affected objects the phrase restates",
    )?;
    cursor.require(
        reference
            .predicate
            .is_in_domain(super::ObjectKind::Permanent),
        "a permanent noun for the restated objects",
    )?;
    cursor.enter("rule-change.action-result.predicate");
    let (keywords, width) = cursor.require_value(
        result_rule_keywords_at(cursor),
        "`can't be regenerated`, `can't block`, `can't attack` or `can't attack or block`",
    )?;
    for _ in 0..width {
        let raw = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&raw)?;
    }
    cursor.enter("rule-change.action-result.duration");
    let duration = recognize_trailing_or_supplied_duration(cursor, None)?;
    cursor.require(
        duration != EffectDurationNode::Indefinite,
        "a duration for the rule over the restated objects",
    )?;
    Ok(RuleChangeNode::ActionResultRule(ActionResultRuleNode {
        effect_index,
        noun: reference.predicate,
        keywords,
        duration,
    }))
}

#[cfg(test)]
#[path = "object_rule_clause_tests.rs"]
mod tests;
