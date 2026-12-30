//! Ordinary action payloads share one subject grammar and lexical binding.
use super::super::{MachineFailure, OracleTokenCursor};
use super::*;
use crate::oracle::canonical::automata::{VerbAgreement, VerbForm, VerbLemma, is_verb_form};
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

pub(in crate::oracle::canonical) enum PermanentActionAttempt {
    NotClaimed,
    RejectedCandidate(MachineFailure),
    FailedCommitted(MachineFailure),
    Parsed(LocalEffectNode),
}

pub(in crate::oracle::canonical) fn ordinary_keyword_subject(
    node: TemporaryKeywordGrantNode,
) -> TemporaryKeywordGrantNode<PermanentOperandNode> {
    let objects = match node.objects {
        TemporaryKeywordGrantObjectsNode::Targets(targets) => {
            PermanentOperandNode::Targets(targets)
        }
        TemporaryKeywordGrantObjectsNode::ControlledSet(set) => PermanentOperandNode::Collection {
            objects: ObjectQueryNode {
                predicate: set.predicate,
                controller: Some(set.controller),
                exclude_source: false,
            },
            exclude_source: false,
        },
    };
    TemporaryKeywordGrantNode {
        objects,
        keywords: node.keywords,
        abilities: node.abilities,
        duration: node.duration,
    }
}

/// True when the operand denotes several permanents: a collection, several
/// target slots, or a slot whose maximum exceeds one.
pub(in crate::oracle::canonical) fn permanent_operand_is_plural(
    operand: &PermanentOperandNode,
) -> bool {
    match operand {
        PermanentOperandNode::Targets(targets) => {
            targets.slots.len() > 1
                || targets
                    .slots
                    .iter()
                    .any(|slot| slot.cardinality.maximum > 1)
        }
        PermanentOperandNode::Collection { .. } | PermanentOperandNode::RestatedResult { .. } => {
            true
        }
        // `those creatures` / `they` naming a declared target set.
        PermanentOperandNode::BoundReference(PermanentEffectReference::TargetSet(_)) => true,
        PermanentOperandNode::BoundReference(_)
        | PermanentOperandNode::Reference(_)
        | PermanentOperandNode::CopiedCardTarget(_)
        | PermanentOperandNode::CopiedCostPaidObject(_) => false,
        // A choice of several permanents on resolution (CR 608.2d).
        PermanentOperandNode::Chosen(choice) => !choice.singular(),
    }
}

/// A recognized subject plus the immediately following action owns the claim
/// (S3: object subject x lemma). The payload child receives its typed
/// subject and end cursor, without reparsing.
pub(in crate::oracle::canonical) fn try_recognize_permanent_action(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> PermanentActionAttempt {
    let bare = context.subject_verb_agreement == SubjectVerbAgreement::BareInfinitive;
    // The shared subject of a coordinated predicate agrees with its own
    // number: a declared set or a collection takes the base verb.
    let chain = super::chained_subject(context).map(|subject| {
        let (agreement, number) = characteristic_subject_agreement(&subject, false, bare);
        (subject, agreement, number)
    });
    // `... and perpetually gains ...`: the chained predicate restates the
    // lifetime adverb before its verb (`duration.rs`).
    if let Some((subject, chain_agreement, chain_number)) = chain.clone()
        && super::lifetime_adverb_starts(cursor)
    {
        let mut trial = cursor.clone();
        let lifetime = match super::recognize_lifetime_adverb(
            &mut trial,
            context.preposed_duration.as_ref(),
        ) {
            Ok(lifetime) => lifetime,
            Err(failure) => return PermanentActionAttempt::FailedCommitted(failure),
        };
        if !super::lifetime_predicate_starts(&trial) {
            trial.enter("permanent-action.lifetime.predicate");
            return PermanentActionAttempt::FailedCommitted(
                trial.fail("a characteristic, stat or ability change the lifetime adverb scopes"),
            );
        }
        let chained = EffectRecognitionContext {
            preposed_duration: Some(lifetime),
            ..context.clone()
        };
        let attempt = recognize_verb_chain_action(
            &mut trial,
            subject,
            chain_agreement,
            chain_number,
            name_links,
            name_failure,
            &chained,
        );
        if matches!(attempt, PermanentActionAttempt::Parsed(_)) {
            *cursor = trial;
        }
        return attempt;
    }
    if let Some((subject, chain_agreement, chain_number)) = chain
        && (cursor.peek().is_some_and(|raw| {
            is_verb_form(raw, VerbLemma::Gain, chain_agreement.form())
                || is_verb_form(raw, VerbLemma::Get, chain_agreement.form())
        }) || super::stative_grant_window_follows(cursor, 0)
            // The stative grant of a chain with a stated window (`... and
            // has trample for as long as ...`, CR 611.2b).
            || super::become_types::characteristic_change_verb_starts(
            cursor,
            chain_agreement,
            chain_number,
        ) || super::become_types::possessed_base_power_toughness_starts(cursor)
            || (!bare && super::combat_clause_starts(cursor))
            // `... deals 2 damage to any target and doesn't untap during
            // your next untap step` (CR 502.3): the negated untap clause of
            // the same subject.
            || (!bare && super::untap_restriction_starts(cursor)))
    {
        return recognize_verb_chain_action(
            cursor,
            subject,
            chain_agreement,
            chain_number,
            name_links,
            name_failure,
            context,
        );
    }
    // `Its base power and toughness are 1/1.` / `It's an enchantment.`: a
    // characteristic of the proven antecedent of a new sentence.
    if let Some(attempt) = try_recognize_antecedent_characteristic(cursor, context) {
        return attempt;
    }
    // `those creatures fight each other`: a reciprocal over two objects.
    if let Some(read) = super::permanent_subject::recognize_reciprocal_fight(cursor, context) {
        return match read {
            Ok(node) => PermanentActionAttempt::Parsed(LocalEffectNode::Fight(node)),
            Err(failure) => PermanentActionAttempt::FailedCommitted(failure),
        };
    }
    // `They're 2/2 Cyberman artifact creatures.`: the same copula over the
    // object set the preceding action declared or produced.
    if let Some(attempt) =
        try_recognize_plural_antecedent_copula(cursor, name_links, name_failure, context)
    {
        return attempt;
    }
    // `each QUERY` is a distributive, grammatically singular subject
    // (`each land you control becomes a creature`); `all QUERY` is plural.
    let distributive_subject = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("each"));
    let mut subject_end = cursor.clone();
    let subject = match recognize_contextual_permanent_operand(
        &mut subject_end,
        name_links,
        name_failure,
        context,
    ) {
        Ok(subject) => subject,
        // A demonstrative subject (`that creature`, `those creatures`, `that
        // token`) is read by this frame only: its unresolved antecedent is
        // the clause's diagnostic. `they` may still be a player subject.
        Err(failure)
            if super::demonstrative_binding_failure(&failure)
                && !cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("they")) =>
        {
            return PermanentActionAttempt::FailedCommitted(failure);
        }
        Err(failure) => return PermanentActionAttempt::RejectedCandidate(failure),
    };
    // A floating `each` after a plural subject distributes the action over
    // its members (`Up to two target creatures each get +2/+2`, `Up to two
    // target Swamps each become 3/5 Treefolk Warrior creatures`, `each have
    // base power and toughness 3/3`). Each
    // member already receives its own modification, so the quantifier adds
    // no operation; a singular subject keeps rejecting it.
    if subject_end
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("each"))
        && permanent_operand_is_plural(&subject)
        && subject_end.peek_ahead(1).is_some_and(|raw| {
            is_verb_form(raw, VerbLemma::Get, VerbForm::Base)
                || is_verb_form(raw, VerbLemma::Gain, VerbForm::Base)
                || is_verb_form(raw, VerbLemma::Become, VerbForm::Base)
                // `up to two target creatures each have base power and
                // toughness 3/3`: the stated characteristic of each member.
                || is_verb_form(raw, VerbLemma::Have, VerbForm::Base)
        })
    {
        subject_end.enter("permanent-action.distributive-each");
        if let Err(failure) = subject_end.consume("each") {
            return PermanentActionAttempt::RejectedCandidate(failure);
        }
    }
    // `SUBJECT perpetually VERBs ...`: the pre-verb lifetime adverb is the
    // clause's duration (`duration.rs`). The characteristic, stat and grant
    // frames below read it as a supplied duration; no other frame of this
    // subject bears a lifetime.
    let lifetime_read = super::lifetime_adverb_starts(&subject_end);
    let lifetime_context;
    let context = if lifetime_read {
        match super::recognize_lifetime_adverb(&mut subject_end, context.preposed_duration.as_ref())
        {
            Ok(lifetime) => {
                lifetime_context = EffectRecognitionContext {
                    preposed_duration: Some(lifetime),
                    ..context.clone()
                };
                &lifetime_context
            }
            Err(failure) => return PermanentActionAttempt::FailedCommitted(failure),
        }
    } else {
        context
    };
    if lifetime_read && !super::lifetime_predicate_starts(&subject_end) {
        subject_end.enter("permanent-action.lifetime.predicate");
        return PermanentActionAttempt::FailedCommitted(subject_end.fail(
            "a characteristic, stat or ability change the lifetime adverb scopes (`gets`, `gains`, `becomes`, `loses`, `has`)",
        ));
    }
    let action_offset = usize::from(
        subject_end
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("also")),
    );
    let Some(action) = subject_end.peek_ahead(action_offset) else {
        return PermanentActionAttempt::NotClaimed;
    };
    if action_offset == 0 && super::untap_restriction_starts(&subject_end) {
        // `SUBJECT doesn't untap during ...`: the negated untap clause owns
        // the claim; the subject's number selects the negation.
        if let Some(failure) = subject_context_failure(cursor, &subject, &subject_end, context) {
            return PermanentActionAttempt::FailedCommitted(failure);
        }
        let number = match &subject {
            PermanentOperandNode::BoundReference(_) | PermanentOperandNode::Reference(_) => {
                super::SubjectNumber::Written
            }
            operand if permanent_operand_is_plural(operand) => super::SubjectNumber::Plural,
            _ => super::SubjectNumber::Singular,
        };
        let mut trial = subject_end.clone();
        return match super::recognize_untap_restriction(
            &mut trial,
            subject,
            number,
            name_links,
            name_failure,
        ) {
            Ok(node) => {
                *cursor = trial;
                PermanentActionAttempt::Parsed(LocalEffectNode::UntapRestriction(node))
            }
            Err(failure) => PermanentActionAttempt::FailedCommitted(failure),
        };
    }
    if action_offset == 0 && PermanentKeywordAction::from_subject_verb(action).is_some() {
        // `SUBJECT explores|connives|endures`: the subject and verb own the
        // claim; the keyword child reads its own numeric argument.
        if let Some(failure) = subject_context_failure(cursor, &subject, &subject_end, context) {
            return PermanentActionAttempt::FailedCommitted(failure);
        }
        let mut trial = subject_end.clone();
        return match super::recognize_subject_keyword_action(&mut trial, subject, None) {
            Ok(node) => {
                *cursor = trial;
                PermanentActionAttempt::Parsed(LocalEffectNode::PermanentKeywordAction(node))
            }
            Err(failure) => PermanentActionAttempt::FailedCommitted(failure),
        };
    }
    // `SUBJECT becomes DESIGNATION` (CR 701.37b, 702.112b): the registry
    // names the designation; the subject is the shared permanent operand.
    if action_offset == 0
        && !bare
        && !lifetime_read
        && is_verb_form(action, VerbLemma::Become, VerbForm::ThirdPersonSingular)
        && let Some(designation) = subject_end
            .peek_ahead(1)
            .and_then(|word| super::PermanentDesignation::from_adjective(&word))
            .filter(|designation| designation.given_by_becomes())
    {
        if let Some(failure) = subject_context_failure(cursor, &subject, &subject_end, context) {
            return PermanentActionAttempt::FailedCommitted(failure);
        }
        let mut trial = subject_end.clone();
        trial.enter("permanent-action.designation");
        let consumed = trial
            .consume("becomes")
            .and_then(|_| trial.consume(designation.flag()))
            .and_then(|_| {
                // CR 702.171b: `becomes saddled until end of turn` restates
                // the designation's own lifetime; it is no second duration.
                let until_end_of_turn =
                    ["until", "end", "of", "turn"]
                        .iter()
                        .enumerate()
                        .all(|(offset, word)| {
                            trial
                                .peek_ahead(offset)
                                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
                        });
                if designation.lasts_until_end_of_turn() && until_end_of_turn {
                    trial.consume_phrase(&["until", "end", "of", "turn"])
                } else {
                    Ok(())
                }
            });
        return match consumed {
            Ok(_) => {
                *cursor = trial;
                PermanentActionAttempt::Parsed(LocalEffectNode::PermanentKeywordAction(
                    PermanentKeywordActionNode {
                        action: PermanentKeywordAction::BecomeDesignated(designation),
                        targets: subject,
                        quantity: None,
                    },
                ))
            }
            Err(failure) => PermanentActionAttempt::FailedCommitted(failure),
        };
    }
    // `That land is a Swamp.`, `That creature is a black Zombie ...`, `Those
    // creatures are Zombies ...`: the copula of a reference subject states
    // its characteristics with the same complement as `becomes`.
    let (_, copula_number) = characteristic_subject_agreement(&subject, false, false);
    if action_offset == 0
        && matches!(
            subject,
            PermanentOperandNode::BoundReference(_) | PermanentOperandNode::Reference(_)
        )
        && action.eq_ignore_ascii_case(match copula_number {
            super::TypeChangeNumber::Singular => "is",
            super::TypeChangeNumber::Plural => "are",
        })
    {
        let mut after_copula = subject_end.clone();
        if after_copula.advance_to(after_copula.position() + 1).is_ok()
            && copula_complement_starts(&after_copula, copula_number)
        {
            if let Some(failure) = subject_context_failure(cursor, &subject, &subject_end, context)
            {
                return PermanentActionAttempt::FailedCommitted(failure);
            }
            let mut trial = subject_end.clone();
            return match recognize_reference_copula(
                &mut trial,
                subject,
                copula_number,
                false,
                context,
            ) {
                Ok(node) => {
                    *cursor = trial;
                    PermanentActionAttempt::Parsed(LocalEffectNode::BecomeTypes(node))
                }
                Err(failure) => PermanentActionAttempt::FailedCommitted(failure),
            };
        }
    }
    // `It has flying and is an Angel in addition to its other types.`: the
    // stative `has` of a reference subject coordinated with its copula is
    // one characteristic change (CR 205.1, 613.1f), the same change as
    // `gains flying and becomes an Angel`; the keywords share the copula's
    // lifetime. A stative `has` without that copula stays unclaimed here.
    if action_offset == 0
        && matches!(
            subject,
            PermanentOperandNode::BoundReference(_) | PermanentOperandNode::Reference(_)
        )
        && stative_have_with_copula_starts(&subject_end, copula_number)
    {
        if let Some(failure) = subject_context_failure(cursor, &subject, &subject_end, context) {
            return PermanentActionAttempt::FailedCommitted(failure);
        }
        let mut trial = subject_end.clone();
        return match recognize_stative_have_with_copula(&mut trial, subject, copula_number, context)
        {
            Ok(node) => {
                *cursor = trial;
                PermanentActionAttempt::Parsed(LocalEffectNode::BecomeTypes(node))
            }
            Err(failure) => PermanentActionAttempt::FailedCommitted(failure),
        };
    }
    let Some(predicate) = classify_permanent_predicate(
        &subject_end,
        action,
        action_offset,
        bare,
        &subject,
        distributive_subject,
        context,
    ) else {
        return PermanentActionAttempt::NotClaimed;
    };
    if predicate == PermanentPredicate::KeywordGrant
        && action_offset == 0
        && all_basic_land_types_follow(&subject_end)
    {
        if let Some(failure) = subject_context_failure(cursor, &subject, &subject_end, context) {
            return PermanentActionAttempt::FailedCommitted(failure);
        }
        let mut trial = subject_end.clone();
        return match recognize_all_basic_land_types_gain(&mut trial, subject, context) {
            Ok(node) => {
                *cursor = trial;
                PermanentActionAttempt::Parsed(LocalEffectNode::BecomeTypes(node))
            }
            Err(failure) => PermanentActionAttempt::FailedCommitted(failure),
        };
    }
    if lifetime_read
        && matches!(
            predicate,
            PermanentPredicate::Combat | PermanentPredicate::DealDamage | PermanentPredicate::Fight
        )
    {
        subject_end.enter("permanent-action.lifetime.predicate");
        return PermanentActionAttempt::FailedCommitted(
            subject_end.fail("a characteristic, stat or ability change the lifetime adverb scopes"),
        );
    }
    match predicate {
        PermanentPredicate::Combat => {
            // The shared combat clause owns everything after the subject; its
            // markers are granted to the subject for the clause's duration.
            if let Some(failure) = subject_context_failure(cursor, &subject, &subject_end, context)
            {
                return PermanentActionAttempt::FailedCommitted(failure);
            }
            let mut trial = subject_end.clone();
            match super::recognize_temporary_combat_clause(
                &mut trial,
                context.preposed_duration.as_ref(),
            ) {
                Ok(grant) => {
                    *cursor = trial;
                    PermanentActionAttempt::Parsed(LocalEffectNode::TemporaryKeywordGrant(
                        TemporaryKeywordGrantNode {
                            objects: subject,
                            keywords: grant.keywords,
                            abilities: grant.abilities,
                            duration: grant.duration,
                        },
                    ))
                }
                Err(failure) => PermanentActionAttempt::FailedCommitted(failure),
            }
        }
        PermanentPredicate::CharacteristicChange => {
            // `each ... loses all abilities` keeps its set-binding owner, so a
            // later `those creatures` still names the same bound set.
            if matches!(subject, PermanentOperandNode::Collection { .. })
                && is_verb_form(action, VerbLemma::Lose, VerbForm::ThirdPersonSingular)
            {
                return PermanentActionAttempt::NotClaimed;
            }
            // A type-change frame is only a candidate: other readers own the
            // `becomes a P/T ...` animation shapes, so a non-matching type list
            // must not commit this parent.
            let (agreement, number) =
                characteristic_subject_agreement(&subject, distributive_subject, bare);
            // The subject is the clause subject a possessive `its` names in
            // a stated amount (`with power and toughness each equal to its
            // mana value`), never an earlier antecedent.
            let mut trial = subject_end.clone();
            let clause_subject = super::damage_source_subject(&subject_end, &subject);
            let fragment = match quote_grantee_scope(&subject, || {
                super::with_clause_subject(&mut trial, clause_subject, |trial| {
                    super::become_types::recognize_become_types_subject(
                        trial,
                        |_| Ok(subject.clone()),
                        // A copy reads only copiable values (CR 707.2), in any
                        // zone: the shared copied-object reference also names a
                        // card the program moved or a departed event object.
                        |cursor| {
                            super::permanent_subject::recognize_copied_object_operand(
                                cursor,
                                name_links,
                                name_failure,
                                context,
                            )
                        },
                        context.preposed_duration.as_ref(),
                        agreement,
                        number,
                    )
                })
            }) {
                Ok(fragment) => fragment,
                // The subject and a verb with a complement this frame owns
                // claimed the clause: the frame's own failure is the
                // clause's diagnostic, never a generic unread verb.
                Err(failure) => return PermanentActionAttempt::FailedCommitted(failure),
            };
            if let Some(failure) = subject_context_failure(cursor, &subject, &subject_end, context)
            {
                return PermanentActionAttempt::FailedCommitted(failure);
            }
            *cursor = trial;
            PermanentActionAttempt::Parsed(LocalEffectNode::BecomeTypes(fragment.node))
        }
        PermanentPredicate::DealDamage | PermanentPredicate::Fight => {
            if let Some(failure) = subject_context_failure(cursor, &subject, &subject_end, context)
            {
                return PermanentActionAttempt::FailedCommitted(failure);
            }
            let mut trial = subject_end.clone();
            let result = if predicate == PermanentPredicate::DealDamage {
                recognize_damage_predicate(
                    &mut trial,
                    subject.clone(),
                    context.subject_verb_agreement,
                )
                .map(LocalEffectNode::DealDamage)
            } else {
                recognize_fight_predicate(
                    &mut trial,
                    subject.clone(),
                    name_links,
                    name_failure,
                    context,
                )
                .map(LocalEffectNode::Fight)
            };
            match result {
                Ok(node) => {
                    *cursor = trial;
                    PermanentActionAttempt::Parsed(node)
                }
                Err(failure) => PermanentActionAttempt::FailedCommitted(failure),
            }
        }
        PermanentPredicate::KeywordGrant | PermanentPredicate::ModifyStats => {
            if let Some(failure) = subject_context_failure(cursor, &subject, &subject_end, context)
            {
                return PermanentActionAttempt::FailedCommitted(failure);
            }
            let mut trial = cursor.clone();
            // `also` before `gets` belongs to the clause, not the stat frame.
            let mut subject_end = subject_end.clone();
            if predicate == PermanentPredicate::ModifyStats && action_offset == 1 {
                subject_end.enter("permanent-action.also");
                if let Err(failure) = subject_end.consume("also") {
                    return PermanentActionAttempt::FailedCommitted(failure);
                }
            }
            let result = if predicate == PermanentPredicate::KeywordGrant
                && !super::temporary_power_toughness::granted_stats_coordination_starts(
                    &subject_end,
                ) {
                super::keyword_grant::recognize_temporary_keyword_grant_subject(
                    &mut trial,
                    |cursor| {
                        *cursor = subject_end.clone();
                        Ok(subject.clone())
                    },
                    false,
                    context.preposed_duration.as_ref(),
                )
                .map(LocalEffectNode::TemporaryKeywordGrant)
            } else {
                super::temporary_power_toughness::recognize_temporary_power_toughness_subject(
                    &mut trial,
                    |cursor| {
                        *cursor = subject_end.clone();
                        Ok(subject.clone())
                    },
                    context.preposed_duration.as_ref(),
                )
                .map(|fragment| LocalEffectNode::ModifyStats(fragment.node))
            };
            match result {
                Ok(node) => {
                    *cursor = trial;
                    PermanentActionAttempt::Parsed(node)
                }
                Err(failure) => PermanentActionAttempt::FailedCommitted(failure),
            }
        }
    }
}

/// The predicate frame a permanent subject's clause opens (S3: the object
/// subject x the lemma of its verb). One typed choice replaces a set of
/// independent claims; the frames are tried in this order of precedence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PermanentPredicate {
    /// The shared combat clause (`can't block`, `attacks each combat`).
    Combat,
    /// `becomes TYPES` / `loses all abilities` / `has base P/T` (layers 4-7).
    CharacteristicChange,
    /// `deals AMOUNT damage` (CR 120.1).
    DealDamage,
    /// `fights OBJECT` (CR 701.14).
    Fight,
    /// `gain(s) KEYWORDS` (CR 611.2).
    KeywordGrant,
    /// `get(s) +N/+N` (CR 611.2, 613.4c).
    ModifyStats,
}

/// The verb form the clause requires after the subject: the bare verb after
/// a causative (`have target creature get`), else either number of the
/// finite verb (`it gets`, `creatures ... get`).
fn finite_or_bare(raw: &str, lemma: VerbLemma, bare: bool) -> bool {
    is_verb_form(raw, lemma, VerbForm::Base)
        || (!bare && is_verb_form(raw, lemma, VerbForm::ThirdPersonSingular))
}

/// Classifies the predicate after a permanent subject from the verb
/// lexicon and the shared clause starts. `None` makes no claim.
fn classify_permanent_predicate(
    subject_end: &OracleTokenCursor<'_>,
    action: &str,
    action_offset: usize,
    bare: bool,
    subject: &PermanentOperandNode,
    distributive_subject: bool,
    context: &EffectRecognitionContext,
) -> Option<PermanentPredicate> {
    // Only `gain` admits the adverb `also` before it.
    let adjacent = action_offset == 0;
    if adjacent && !bare && super::combat_clause_starts(subject_end) {
        return Some(PermanentPredicate::Combat);
    }
    let (agreement, number) = characteristic_subject_agreement(subject, distributive_subject, bare);
    if adjacent
        && super::become_types::characteristic_change_verb_starts(subject_end, agreement, number)
    {
        return Some(PermanentPredicate::CharacteristicChange);
    }
    // `deals AMOUNT damage`: claimed when the shared damage clause starts
    // after the subject (the clause owns the verb form and its frame).
    if adjacent
        && matches!(
            subject,
            PermanentOperandNode::Targets(_) | PermanentOperandNode::BoundReference(_)
        )
        && super::clause_starts(
            subject_end,
            &super::damage_effect_clause_frame(context.subject_verb_agreement),
        )
    {
        return Some(PermanentPredicate::DealDamage);
    }
    if adjacent
        && (is_verb_form(action, VerbLemma::Fight, VerbForm::Base)
            || is_verb_form(action, VerbLemma::Fight, VerbForm::ThirdPersonSingular))
    {
        return Some(PermanentPredicate::Fight);
    }
    // A plural (not distributive) collection takes the base form of its
    // verb (`Equipped creatures you control gain ...`); a singular form
    // after it is not this predicate's agreement and is not claimed.
    let plural_collection =
        !distributive_subject && matches!(subject, PermanentOperandNode::Collection { .. });
    let bare = bare || plural_collection;
    if finite_or_bare(action, VerbLemma::Gain, bare) {
        return Some(PermanentPredicate::KeywordGrant);
    }
    // `For as long as STATE, it has "..."`, `That creature has indestructible
    // for as long as ...` (CR 611.2b): the stative `has` states the same
    // grant as `gains` within a stated window; the grant reader refuses it
    // without one.
    if adjacent
        && finite_or_bare(action, VerbLemma::Have, bare)
        && (context.preposed_duration.is_some()
            || super::stative_grant_window_follows(subject_end, 0))
    {
        return Some(PermanentPredicate::KeywordGrant);
    }
    // `It also gets +1/+0 ...` (CR 611.2): the additive adverb before a
    // finite stat change, as before `gain`; the stat frame reads the verb.
    if (adjacent || !bare) && finite_or_bare(action, VerbLemma::Get, bare) {
        return Some(PermanentPredicate::ModifyStats);
    }
    None
}

/// Whether `gain(s) all basic land types` stands at the end of the subject.
fn all_basic_land_types_follow(subject_end: &OracleTokenCursor<'_>) -> bool {
    ["all", "basic", "land", "types"]
        .iter()
        .enumerate()
        .all(|(offset, word)| {
            subject_end
                .peek_ahead(offset + 1)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
}

/// `gain(s) all basic land types [DURATION]`: the subject has each of the
/// five basic land types (CR 305.6) in addition to its other types, the
/// same characteristic change as `becomes a Plains Island Swamp Mountain
/// Forest in addition to its other types`.
fn recognize_all_basic_land_types_gain(
    cursor: &mut OracleTokenCursor<'_>,
    subject: PermanentOperandNode,
    context: &EffectRecognitionContext,
) -> Result<BecomeTypesNode<PermanentOperandNode>, MachineFailure> {
    use crate::oracle::characteristic_vocabulary::BasicLandSubtype;
    cursor.enter("permanent-action.gain-basic-land-types");
    cursor.advance_to(cursor.position() + 1)?;
    cursor.consume_phrase(&["all", "basic", "land", "types"])?;
    let mut node = BecomeTypesNode::empty(subject);
    node.subtypes = [
        BasicLandSubtype::Plains,
        BasicLandSubtype::Island,
        BasicLandSubtype::Swamp,
        BasicLandSubtype::Mountain,
        BasicLandSubtype::Forest,
    ]
    .map(super::TypeChangeSubtype::BasicLand)
    .to_vec();
    node.retention = super::TypeChangeRetention::InAdditionToOtherTypes;
    cursor.enter("permanent-action.gain-basic-land-types.duration");
    if context.preposed_duration.is_some()
        || cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("until"))
    {
        node.duration = Some(super::recognize_trailing_or_supplied_duration(
            cursor,
            context.preposed_duration.as_ref(),
        )?);
    }
    Ok(node)
}

/// `fights OBJECT` (CR 701.14) after a recognized permanent subject. The
/// second fighter is read by the same contextual permanent operand grammar.
fn recognize_fight_predicate(
    cursor: &mut OracleTokenCursor<'_>,
    first: PermanentOperandNode,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> Result<FightEffectNode, MachineFailure> {
    cursor.enter("effect.fight.action");
    // Either number of the verb, as the subject wrote it.
    let agreement = if cursor
        .peek()
        .is_some_and(|raw| is_verb_form(raw, VerbLemma::Fight, VerbForm::Base))
    {
        crate::oracle::canonical::automata::VerbAgreement::Base
    } else {
        crate::oracle::canonical::automata::VerbAgreement::ThirdPersonSingular
    };
    crate::oracle::canonical::automata::consume_lemma(cursor, VerbLemma::Fight, agreement)?;
    cursor.enter("effect.fight.second");
    let second = recognize_contextual_permanent_operand(cursor, name_links, name_failure, context)?;
    cursor.require(
        !matches!(second, PermanentOperandNode::Collection { .. }),
        "one permanent fighting the subject, not a collection",
    )?;
    Ok(FightEffectNode { first, second })
}

/// Source references are admitted only by a parent that establishes source
/// context, not by interpreting an instant's name as a battlefield object.
pub(in crate::oracle::canonical) fn subject_context_failure(
    cursor: &OracleTokenCursor<'_>,
    subject: &PermanentOperandNode,
    subject_end: &OracleTokenCursor<'_>,
    context: &EffectRecognitionContext,
) -> Option<MachineFailure> {
    let explicit_activation_source_available = matches!(
        subject,
        PermanentOperandNode::Reference(LocalObjectReference::SourceSelf)
    ) && context
        .activation_source_availability
        .names_battlefield_source();
    if matches!(subject, PermanentOperandNode::Reference(_))
        && context.source.is_none()
        && !explicit_activation_source_available
    {
        return Some(subject_end.fail("a proven permanent-source context for a source subject"));
    }
    if matches!(subject, PermanentOperandNode::Reference(_))
        && cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("this"))
    {
        use crate::oracle::characteristic_vocabulary::{
            AcceptedForms, ObjectDomain, lookup_card_type, lookup_object_domain,
        };
        let nominal = cursor.peek_ahead(1).unwrap_or_default();
        let incompatible = lookup_card_type(nominal, AcceptedForms::SingularOnly)
            .is_some_and(|kind| !kind.may_appear_on_permanent())
            || lookup_object_domain(nominal, AcceptedForms::SingularOnly)
                == Some(ObjectDomain::Spell);
        if incompatible {
            return Some(
                subject_end.fail("a source nominal compatible with the permanent subject domain"),
            );
        }
    }
    None
}

/// Verb coordination (`X gets +1/+1 and becomes a Doctor and gains flying`)
/// shares the grammatical subject of the previous continuous-effect action.
/// The sequence supplies that proven subject; this child never invents one.
pub(in crate::oracle::canonical) fn recognize_verb_chain_action(
    cursor: &mut OracleTokenCursor<'_>,
    subject: PermanentOperandNode,
    agreement: VerbAgreement,
    number: super::TypeChangeNumber,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> PermanentActionAttempt {
    let mut trial = cursor.clone();
    let get_starts = cursor
        .peek()
        .is_some_and(|raw| is_verb_form(raw, VerbLemma::Get, agreement.form()));
    let node = if super::untap_restriction_starts(cursor) {
        // The shared subject's number selects the negation (`doesn't` after
        // a singular subject, `don't` after a plural one).
        let subject_number = match number {
            super::TypeChangeNumber::Plural => super::SubjectNumber::Plural,
            super::TypeChangeNumber::Singular => super::SubjectNumber::Singular,
        };
        super::recognize_untap_restriction(
            &mut trial,
            subject.clone(),
            subject_number,
            name_links,
            name_failure,
        )
        .map(LocalEffectNode::UntapRestriction)
    } else if get_starts {
        // `X becomes TYPES and gets +N/+N until end of turn`: the shared
        // power/toughness modification of the same subject; the sequence
        // scopes the chain with its one trailing duration.
        super::temporary_power_toughness::recognize_temporary_power_toughness_subject(
            &mut trial,
            |_| Ok(subject.clone()),
            context.preposed_duration.as_ref(),
        )
        .map(|fragment| LocalEffectNode::ModifyStats(fragment.node))
    } else if super::combat_clause_starts(cursor) {
        super::recognize_temporary_combat_clause(&mut trial, context.preposed_duration.as_ref())
            .map(|grant| {
                LocalEffectNode::TemporaryKeywordGrant(TemporaryKeywordGrantNode {
                    objects: subject.clone(),
                    keywords: grant.keywords,
                    abilities: grant.abilities,
                    duration: grant.duration,
                })
            })
    } else if super::become_types::possessed_base_power_toughness_starts(cursor) {
        super::become_types::recognize_possessed_base_power_toughness(
            &mut trial,
            subject.clone(),
            context.preposed_duration.as_ref(),
        )
        .map(|fragment| LocalEffectNode::BecomeTypes(fragment.node))
    } else if super::become_types::characteristic_change_verb_starts(cursor, agreement, number) {
        let recognize = || {
            super::become_types::recognize_become_types_subject(
                &mut trial,
                |_| Ok(subject.clone()),
                |cursor| Err(cursor.fail("a copied object read by a subject frame")),
                context.preposed_duration.as_ref(),
                agreement,
                number,
            )
        };
        quote_grantee_scope(&subject, recognize)
            .map(|fragment| LocalEffectNode::BecomeTypes(fragment.node))
    } else {
        super::keyword_grant::recognize_temporary_keyword_grant_subject(
            &mut trial,
            |_| Ok(subject.clone()),
            false,
            context.preposed_duration.as_ref(),
        )
        .map(LocalEffectNode::TemporaryKeywordGrant)
    };
    match node {
        Ok(node) => {
            *cursor = trial;
            PermanentActionAttempt::Parsed(node)
        }
        Err(failure) => PermanentActionAttempt::FailedCommitted(failure),
    }
}

/// `switch POSSESSED power and toughness` / `switch the power and toughness
/// of OBJECTS` (CR 613.4d): the characteristic-change frame of the ability's
/// controller. The objects are the shared permanent operand; the possessed
/// form reads the same references through their genitive.
pub(in crate::oracle::canonical) fn recognize_switch_power_toughness_effect(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> Result<BecomeTypesNode<PermanentOperandNode>, MachineFailure> {
    let mut trial = cursor.clone();
    let fragment = super::become_types::recognize_switch_power_toughness(
        &mut trial,
        |cursor| recognize_possessed_permanent(cursor, context),
        |cursor| recognize_contextual_permanent_operand(cursor, name_links, name_failure, context),
        context.preposed_duration.as_ref(),
    )?;
    *cursor = trial;
    Ok(fragment.node)
}

/// A permanent named in the genitive before a characteristic (`its`, `this
/// creature's`, `target creature's`, `each creature's`): the same source,
/// antecedent, declared target or collection the plain noun phrase names.
/// The possessive nominal is the binding environment's shared reader.
pub(in crate::oracle::canonical) fn recognize_possessed_permanent(
    cursor: &mut OracleTokenCursor<'_>,
    context: &EffectRecognitionContext,
) -> Result<PermanentOperandNode, MachineFailure> {
    cursor.enter("effect.possessed-permanent");
    let head = cursor
        .peek()
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| cursor.fail("a possessed permanent"))?;
    if head == "its" {
        cursor.consume("its")?;
        cursor.enter("effect.possessed-permanent.antecedent");
        let reference = super::permanent_subject::proven_permanent_antecedent(context)
            .ok_or_else(|| cursor.fail("a proven permanent antecedent for `its`"))?;
        return Ok(match reference {
            PermanentEffectReference::Source(source) => PermanentOperandNode::Reference(source),
            other => PermanentOperandNode::BoundReference(other),
        });
    }
    if let Some(end) = super::numeric_object_property::possessive_source_name_end(cursor) {
        // `NAME's` (CR 201.5): the source named by its own printed name in
        // the genitive, the same object `this creature's` names.
        cursor.enter("effect.possessed-permanent.source-name");
        cursor.require(
            context.source.is_some()
                || context
                    .activation_source_availability
                    .names_battlefield_source(),
            "a proven permanent-source context for the source's own name",
        )?;
        cursor.advance_to(end)?;
        return Ok(PermanentOperandNode::Reference(
            LocalObjectReference::SourceSelf,
        ));
    }
    cursor.require(
        matches!(head.as_str(), "this" | "target" | "each"),
        "`its`, `NAME's`, `this NOUN's`, `target NOUN's` or `each NOUN's`",
    )?;
    let determiner = head;
    cursor.consume(&determiner)?;
    cursor.enter("effect.possessed-permanent.nominal");
    let possessive = cursor.consume_type("possessiveTypeWord")?;
    let nominal = super::possessive_nominal(&possessive.raw)
        .ok_or_else(|| cursor.fail("a registered card type or object domain in the possessive"))?;
    cursor.require(
        match nominal {
            super::TargetNominal::CardType(card_type) => card_type.may_appear_on_permanent(),
            super::TargetNominal::Domain(domain) => domain == ObjectKind::Permanent,
        },
        "a permanent nominal in the possessive",
    )?;
    let predicate = nominal.as_predicate();
    Ok(match determiner.as_str() {
        "this" => {
            cursor.require(
                context.source.is_some()
                    || context
                        .activation_source_availability
                        .names_battlefield_source(),
                "a proven permanent-source context for a source subject",
            )?;
            PermanentOperandNode::Reference(LocalObjectReference::SourceSelf)
        }
        "target" => PermanentOperandNode::Targets(TargetListNode {
            slots: vec![TargetSlot {
                selector: TargetSelector::Object(predicate),
                cardinality: TargetCardinality {
                    minimum: 1,
                    maximum: 1,
                },
                exclude_source: false,
                count: None,
                chooser: Default::default(),
                player_restriction: None,
            }],
        }),
        _ => PermanentOperandNode::Collection {
            objects: ObjectQueryNode {
                predicate,
                controller: None,
                exclude_source: false,
            },
            exclude_source: false,
        },
    })
}

/// The verb agreement and grammatical number a characteristic change takes
/// after this subject: a plural subject and a causative `have` take the base
/// verb; only a plural subject takes plural type nouns.
fn characteristic_subject_agreement(
    subject: &PermanentOperandNode,
    distributive_subject: bool,
    bare: bool,
) -> (VerbAgreement, super::TypeChangeNumber) {
    // A distributive `each` collection agrees in the singular with its verb
    // and its type list, although it denotes several permanents.
    let plural = permanent_operand_is_plural(subject)
        && !(distributive_subject && matches!(subject, PermanentOperandNode::Collection { .. }));
    let number = if plural {
        super::TypeChangeNumber::Plural
    } else {
        super::TypeChangeNumber::Singular
    };
    let agreement = if bare || number == super::TypeChangeNumber::Plural {
        VerbAgreement::Base
    } else {
        VerbAgreement::ThirdPersonSingular
    };
    (agreement, number)
}

/// A sentence whose subject is the proven antecedent: `It's TYPES.` (the
/// contracted copula) or `Its base power and toughness are P/T.`. `None`
/// makes no claim.
fn try_recognize_antecedent_characteristic(
    cursor: &mut OracleTokenCursor<'_>,
    context: &EffectRecognitionContext,
) -> Option<PermanentActionAttempt> {
    // `this creature's base power becomes ...`, `NAME's base power and
    // toughness become ...`: the possessor is the shared genitive operand
    // (`recognize_possessed_permanent`), the verb agrees with this clause.
    let agreement = if context.subject_verb_agreement == SubjectVerbAgreement::BareInfinitive {
        VerbAgreement::Base
    } else {
        VerbAgreement::ThirdPersonSingular
    };
    if super::become_types::possessed_base_stats_starts(cursor, agreement) {
        cursor.enter("permanent-action.possessed-base-stats");
        let mut trial = cursor.clone();
        return Some(
            match super::become_types::recognize_possessed_base_stats(
                &mut trial,
                |cursor| recognize_possessed_permanent(cursor, context),
                agreement,
                context.preposed_duration.as_ref(),
            ) {
                Ok(fragment) => {
                    *cursor = trial;
                    PermanentActionAttempt::Parsed(LocalEffectNode::BecomeTypes(fragment.node))
                }
                Err(failure) => PermanentActionAttempt::FailedCommitted(failure),
            },
        );
    }
    let possessed = super::become_types::possessed_base_power_toughness_starts(cursor);
    let contracted = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("it's"))
        && {
            let mut after = cursor.clone();
            after.consume("it's").is_ok()
                && copula_complement_starts(&after, super::TypeChangeNumber::Singular)
        };
    if !possessed && !contracted {
        return None;
    }
    cursor.enter("permanent-action.antecedent-characteristic");
    let Some(reference) = super::permanent_subject::proven_permanent_antecedent(context) else {
        return Some(PermanentActionAttempt::FailedCommitted(
            cursor.fail("a proven permanent antecedent for `it`"),
        ));
    };
    let subject = match reference {
        PermanentEffectReference::Source(source) => PermanentOperandNode::Reference(source),
        other => PermanentOperandNode::BoundReference(other),
    };
    let mut trial = cursor.clone();
    let result = if possessed {
        super::become_types::recognize_possessed_base_power_toughness(
            &mut trial,
            subject,
            context.preposed_duration.as_ref(),
        )
        .map(|fragment| fragment.node)
    } else {
        match trial.consume("it's") {
            Ok(()) => recognize_reference_copula(
                &mut trial,
                subject,
                super::TypeChangeNumber::Singular,
                true,
                context,
            ),
            Err(failure) => Err(failure),
        }
    };
    Some(match result {
        Ok(node) => {
            *cursor = trial;
            PermanentActionAttempt::Parsed(LocalEffectNode::BecomeTypes(node))
        }
        Err(failure) => PermanentActionAttempt::FailedCommitted(failure),
    })
}

/// Whether a copula complement starts at the cursor (after `is`, `are`,
/// `it's` or `they're`): the effect copula's complement (colors, a
/// power/toughness and types, type nouns) or a type change the shared
/// type-change child reads (a supertype, `every basic land type`), which
/// keeps its own explicit diagnostics.
fn copula_complement_starts(
    cursor: &OracleTokenCursor<'_>,
    number: super::TypeChangeNumber,
) -> bool {
    super::become_types::effect_copula_complement_starts(cursor, number)
        || super::type_change_characteristics_start(cursor, number)
}

/// `SUBJECT is|are COMPLEMENT [DURATION]` / `it's|they're COMPLEMENT`: one
/// characteristic change of the subject (CR 205.1, 613.1), read by the
/// effect copula of the shared characteristic-change frame (colors, a
/// power/toughness, types, `with` characteristics, retention, coordinated
/// copulas and `has no abilities`). A supertype or `every basic land type`
/// has no resolved characteristic primitive: the type-change child reads
/// it and the copula fails explicitly.
fn recognize_reference_copula(
    cursor: &mut OracleTokenCursor<'_>,
    subject: PermanentOperandNode,
    number: super::TypeChangeNumber,
    contracted: bool,
    context: &EffectRecognitionContext,
) -> Result<BecomeTypesNode<PermanentOperandNode>, MachineFailure> {
    let mut complement = cursor.clone();
    if !contracted {
        complement.enter("permanent-action.copula.verb");
        complement.consume(match number {
            super::TypeChangeNumber::Singular => "is",
            super::TypeChangeNumber::Plural => "are",
        })?;
    }
    if super::become_types::effect_copula_complement_starts(&complement, number) {
        *cursor = complement;
        return super::become_types::recognize_effect_copula_complement(
            cursor,
            subject,
            number,
            context.preposed_duration.as_ref(),
        );
    }
    let types = super::recognize_copula_type_change(cursor, number, contracted)?;
    cursor.enter("permanent-action.copula.characteristics");
    cursor.require(
        types.supertypes.is_empty()
            && !types.all_basic_land_types
            && !types.all_nonbasic_land_types,
        "card types and subtypes in a resolved copula type change",
    )?;
    let mut node = BecomeTypesNode::empty(subject);
    node.subtypes = types.subtypes;
    node.card_types = types.card_types;
    node.retention = types.retention;
    cursor.enter("permanent-action.copula.duration");
    node.duration = if context.preposed_duration.is_some()
        || cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("until"))
    {
        Some(super::recognize_trailing_or_supplied_duration(
            cursor,
            context.preposed_duration.as_ref(),
        )?)
    } else {
        None
    };
    Ok(node)
}

/// The stative verb of a reference subject's possession in the copula's
/// number: `has` (singular) or `have` (plural).
fn stative_have_word(number: super::TypeChangeNumber) -> &'static str {
    match number {
        super::TypeChangeNumber::Singular => "has",
        super::TypeChangeNumber::Plural => "have",
    }
}

/// `has|have KEYWORDS and is|are COMPLEMENT` at the cursor: a granted list
/// coordinated with a copula complement of the same subject. Lexical
/// lookahead over the shared granted-list and copula-complement readers.
fn stative_have_with_copula_starts(
    cursor: &OracleTokenCursor<'_>,
    number: super::TypeChangeNumber,
) -> bool {
    let copula = match number {
        super::TypeChangeNumber::Singular => "is",
        super::TypeChangeNumber::Plural => "are",
    };
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case(stative_have_word(number)))
        && super::after_effect_owned_granted_list(cursor, 1).is_some_and(|rest| {
            rest.peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("and"))
                && rest
                    .peek_ahead(1)
                    .is_some_and(|raw| raw.eq_ignore_ascii_case(copula))
                && {
                    let mut complement = rest.clone();
                    complement.advance_to(complement.position() + 2).is_ok()
                        && copula_complement_starts(&complement, number)
                }
        })
}

/// Reads `has|have KEYWORDS and is|are COMPLEMENT [DURATION]`: the copula's
/// characteristic change with the granted keywords and quoted abilities
/// among its characteristics.
fn recognize_stative_have_with_copula(
    cursor: &mut OracleTokenCursor<'_>,
    subject: PermanentOperandNode,
    number: super::TypeChangeNumber,
    context: &EffectRecognitionContext,
) -> Result<BecomeTypesNode<PermanentOperandNode>, MachineFailure> {
    cursor.enter("permanent-action.stative-have.verb");
    cursor.consume(stative_have_word(number))?;
    cursor.enter("permanent-action.stative-have.granted");
    let granted = super::recognize_effect_owned_granted_ability_list(
        cursor,
        super::GRANTED_OBJECT_TYPE_LINE,
    )?;
    cursor.enter("permanent-action.stative-have.copula");
    cursor.consume("and")?;
    let mut node = recognize_reference_copula(cursor, subject, number, false, context)?;
    cursor.enter("permanent-action.stative-have.characteristics");
    for keyword in granted.keywords {
        cursor.require(
            !node.characteristics.keywords.contains(&keyword),
            "distinct granted keywords",
        )?;
        node.characteristics.keywords.push(keyword);
    }
    node.characteristics.abilities.extend(granted.abilities);
    Ok(node)
}

/// The contracted plural copula `they're` (either apostrophe) at the cursor.
fn plural_contracted_copula_at(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.replace('\u{2019}', "'").eq_ignore_ascii_case("they're"))
}

/// `They're COMPLEMENT.` (`They're 2/2 Cyberman artifact creatures.`,
/// `They're Zombies in addition to their other types.`): the copula of the
/// plural pronoun, whose antecedent is the object set the preceding action
/// declared or produced. The pronoun is read by the shared permanent operand
/// over a view of the same tokens whose contraction is `they` (same length,
/// indices and spans); without an object-set antecedent its own diagnostic
/// stands. `None` makes no claim (no contraction, or no copula complement).
fn try_recognize_plural_antecedent_copula(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> Option<PermanentActionAttempt> {
    if !plural_contracted_copula_at(cursor) {
        return None;
    }
    let mut after = cursor.clone();
    if after.advance_to(after.position() + 1).is_err()
        || !copula_complement_starts(&after, super::TypeChangeNumber::Plural)
    {
        return None;
    }
    cursor.enter("permanent-action.plural-antecedent-copula");
    let pronoun = cursor.position();
    let mut tokens = cursor.token_slice(0, usize::MAX).to_vec();
    if let Some(class) = crate::oracle::syntax::recognize_entities("they")
        .into_iter()
        .next()
    {
        tokens[pronoun].category = class.category;
        tokens[pronoun].token_type = class.token_type;
    }
    tokens[pronoun].raw = "they".to_string();
    let mut view = cursor.with_tokens(&tokens);
    let subject = match recognize_contextual_permanent_operand(
        &mut view,
        name_links,
        name_failure,
        context,
    ) {
        Ok(subject) => subject,
        Err(failure) => return Some(PermanentActionAttempt::FailedCommitted(failure)),
    };
    if view.position() != pronoun + 1 {
        return Some(PermanentActionAttempt::FailedCommitted(
            view.fail("the pronoun `they` alone as the copula's subject"),
        ));
    }
    let mut trial = cursor.clone();
    if let Err(failure) = trial.advance_to(pronoun + 1) {
        return Some(PermanentActionAttempt::FailedCommitted(failure));
    }
    Some(
        match recognize_reference_copula(
            &mut trial,
            subject,
            super::TypeChangeNumber::Plural,
            true,
            context,
        ) {
            Ok(node) => {
                *cursor = trial;
                PermanentActionAttempt::Parsed(LocalEffectNode::BecomeTypes(node))
            }
            Err(failure) => PermanentActionAttempt::FailedCommitted(failure),
        },
    )
}

#[cfg(test)]
#[path = "permanent_action_tests.rs"]
mod tests;

/// A quote the source itself gains or loses is a rule of its own face
/// (`it loses "enchant ..."` on an Aura, CR 702.5a, 613.1f); any other
/// grantee keeps the default granted-object face.
fn quote_grantee_scope<T>(subject: &PermanentOperandNode, read: impl FnOnce() -> T) -> T {
    if matches!(
        subject,
        PermanentOperandNode::Reference(_)
            | PermanentOperandNode::BoundReference(super::PermanentEffectReference::Source(_))
    ) {
        super::with_source_as_quoted_ability_grantee(read)
    } else {
        read()
    }
}
