use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

use super::super::{MachineFailure, MachineResult, OracleTokenCursor};
use super::{
    ActivationCostSequenceNode, ActivationTimingAnnotation, EffectRecognitionContext,
    EffectSequenceNode, EffectSequenceParseAttempt, recognize_activation_timing_annotation,
    recognize_effect_sequence, try_recognize_effect_sequence_before_activation_annotation,
    try_recognize_effect_sequence_with_context,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ActivatedEffectSequenceNode {
    pub costs: ActivationCostSequenceNode,
    pub effects: EffectSequenceNode,
    pub timing_annotation: Option<ActivationTimingAnnotation>,
    pub restrictions: super::ActivationRestrictionsNode,
    /// `This ability costs {N} less to activate for each ...`: activation
    /// metadata after the effects, never an effect (CR 601.2f via 602.2b).
    pub reduction: Option<super::ActivationCostReductionNode>,
}

pub(in crate::oracle::canonical) enum ActivatedEffectSequenceParseAttempt {
    Parsed(ActivatedEffectSequenceNode),
    UnsupportedSupportLimit(MachineFailure),
    FailedCommitted(MachineFailure),
}

/// Availability for an explicit current-source permanent subject only. This
/// does not establish an event subject or a grammatical pronoun antecedent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ExplicitActivationSourceAvailability {
    #[default]
    Unproved,
    RetainedBattlefieldPermanent,
    /// A battlefield activation whose cost may move the source: a chosen
    /// sacrifice or return that does not exclude it (`Sacrifice a creature:
    /// This creature gets +2/+2`). A self-reference still names the source
    /// (CR 113.7a, 611.2c); if the source left, it is a new object and the
    /// action does nothing to it (CR 400.7).
    RetainedOrDeparted,
}

impl ExplicitActivationSourceAvailability {
    /// True when an explicit self-reference names the battlefield source,
    /// whether or not it is still there when the ability resolves.
    pub(in crate::oracle::canonical) fn names_battlefield_source(self) -> bool {
        matches!(
            self,
            Self::RetainedBattlefieldPermanent | Self::RetainedOrDeparted
        )
    }

    /// Availability proved by an activation's typed costs. `permanent_face`
    /// is the source face's own evidence; a cost that names the source on
    /// the battlefield (`{T}`, `sacrifice this creature`) proves it as well.
    pub(in crate::oracle::canonical) fn from_costs(
        costs: &ActivationCostSequenceNode,
        permanent_face: bool,
    ) -> Self {
        use super::LocalActivationCostNode as Cost;
        let requirements = costs.source_zone_requirements();
        if requirements.hand || requirements.graveyard {
            return Self::Unproved;
        }
        if !(permanent_face || requirements.battlefield) {
            return Self::Unproved;
        }
        let mut possibly_departed = false;
        for cost in &costs.costs {
            match cost {
                Cost::PayMana(_)
                | Cost::TapSelf(_)
                | Cost::PayLife(_)
                | Cost::PayPlayerCounters(_)
                | Cost::TapObjects(_)
                | Cost::TapTotalPower(_)
                | Cost::DiscardCard(_)
                | Cost::RemoveSourceCounters(_)
                | Cost::RemoveControlledCounters(_)
                | Cost::ExileCards(_)
                | Cost::PutSourceCounters(_)
                | Cost::PutChosenCounters(_)
                | Cost::RevealCards(_)
                // Cards put from a hand or graveyard are never the
                // battlefield source.
                | Cost::PutCardsInLibrary(_)
                | Cost::Mill { .. }
                | Cost::ExertSelf
                | Cost::UntapSelf
                | Cost::Blight(_)
                | Cost::KeywordAction(
                    super::KeywordActionPaymentNode::Waterbend { .. }
                    | super::KeywordActionPaymentNode::CollectEvidence { .. }
                    | super::KeywordActionPaymentNode::Behold { .. },
                )
                | Cost::Designated(
                    super::DesignatedActivationCost::DiscardHand
                    | super::DesignatedActivationCost::ExileLibraryTop { .. }
                    | super::DesignatedActivationCost::ExileGraveyardTop { .. }
                    | super::DesignatedActivationCost::TapAttached,
                ) => {}
                // Sacrificing the enchanted permanent puts an Aura source
                // into its owner's graveyard before the ability resolves
                // (CR 704.5m); an Equipment source stays.
                Cost::Designated(super::DesignatedActivationCost::SacrificeAttached) => {
                    possibly_departed = true
                }
                // `Sacrifice X ...` without `another` may choose the source.
                Cost::ChosenX(chosen) => {
                    possibly_departed |= !chosen.exclude_source
                        && matches!(
                            chosen.action,
                            super::ChosenXAction::Sacrifice | super::ChosenXAction::Return
                        )
                }
                // CR 701.61a: forage may sacrifice the source if it is a Food.
                Cost::KeywordAction(super::KeywordActionPaymentNode::Forage) => {
                    possibly_departed = true
                }
                // `Sacrifice another ...` cannot move the source (CR 109.1);
                // without `another` the payer may choose the source itself.
                Cost::SacrificeObject(selected) => possibly_departed |= !selected.exclude_source,
                Cost::ReturnObjects(selected) => possibly_departed |= !selected.exclude_source,
                Cost::ExilePermanents(selected) => possibly_departed |= !selected.exclude_source,
                // The source surely leaves: a source subject reads its last
                // known information through its own event-subject context.
                Cost::ReturnSelf
                | Cost::SacrificeSelf(_)
                | Cost::DiscardSelf(_)
                | Cost::RevealSelf
                | Cost::PutSourceInLibrary(_)
                | Cost::ExileSelf(_) => return Self::Unproved,
            }
        }
        if possibly_departed {
            Self::RetainedOrDeparted
        } else {
            Self::RetainedBattlefieldPermanent
        }
    }
}

fn recognize_activation_prefix(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
) -> MachineResult<(ActivationCostSequenceNode, Option<super::ActivationKeyword>)> {
    // CR 207.2c: an ability word (`Channel —`) labels the ability and has
    // no rules meaning; an activation keyword (`Boast —`) adds the rules of
    // its definition. The costs start after the em dash.
    let keyword = super::recognize_activation_label(cursor)?;
    cursor.enter("activation.effect-sequence.costs");
    let costs = super::recognize_named_activation_cost_sequence(cursor, name_links)?;
    cursor.enter("activation.effect-sequence.separator");
    cursor.consume(":")?;
    Ok((costs, keyword))
}

/// The restrictions a labeling keyword's definition adds (CR 702.142a,
/// 702.177a, 702.57b, 702.193a), recorded with the keyword itself.
fn keyword_restrictions(
    keyword: Option<super::ActivationKeyword>,
) -> super::ActivationRestrictionsNode {
    keyword.map_or_else(super::ActivationRestrictionsNode::default, |keyword| {
        let mut restrictions = keyword.defined_restrictions();
        restrictions.keyword = Some(keyword);
        restrictions
    })
}

/// Composes the shared activation-cost and effect-sequence machines around
/// the colon owned by an activated-ability envelope.
pub(in crate::oracle::canonical) fn recognize_activated_effect_sequence(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<ActivatedEffectSequenceNode> {
    let (costs, keyword) = recognize_activation_prefix(cursor, name_links)?;
    cursor.enter("activation.effect-sequence.effects");
    let effects = recognize_effect_sequence(cursor, name_links, name_failure)?;
    cursor.enter("activation.effect-sequence.complete");
    cursor.finish()?;
    Ok(ActivatedEffectSequenceNode {
        costs,
        effects,
        timing_annotation: None,
        restrictions: keyword_restrictions(keyword),
        reduction: None,
    })
}

/// Parse-once migration boundary for activated programs. The parent candidate
/// scanner does not validate costs or effects. Unsupported children restore
/// the entire activation checkpoint; an explicit effect commitment is retained
/// as a typed failure rather than inferred from cursor position or trace text.
pub(in crate::oracle::canonical) fn try_recognize_activated_effect_sequence_with_context(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> ActivatedEffectSequenceParseAttempt {
    try_recognize_activation_program(
        cursor,
        name_links,
        name_failure,
        context,
        false,
        |_, context| context.clone(),
    )
}

pub(in crate::oracle::canonical) fn try_recognize_activated_effect_sequence_with_annotation(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> ActivatedEffectSequenceParseAttempt {
    try_recognize_activation_program(
        cursor,
        name_links,
        name_failure,
        context,
        true,
        |_, context| context.clone(),
    )
}

/// The envelope derives body capabilities from parsed costs, exactly once.
/// Existing callers keep their supplied context through the identity adapter.
pub(in crate::oracle::canonical) fn try_recognize_activated_effect_sequence_with_cost_context(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
    derive_context: impl FnOnce(
        &ActivationCostSequenceNode,
        &EffectRecognitionContext,
    ) -> EffectRecognitionContext,
) -> ActivatedEffectSequenceParseAttempt {
    try_recognize_activation_program(
        cursor,
        name_links,
        name_failure,
        context,
        true,
        derive_context,
    )
}

fn try_recognize_activation_program(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
    allow_annotation: bool,
    derive_context: impl FnOnce(
        &ActivationCostSequenceNode,
        &EffectRecognitionContext,
    ) -> EffectRecognitionContext,
) -> ActivatedEffectSequenceParseAttempt {
    let checkpoint = cursor.checkpoint();
    let (costs, keyword) = match recognize_activation_prefix(cursor, name_links) {
        Ok(prefix) => prefix,
        Err(failure) => {
            cursor.rollback(checkpoint);
            return ActivatedEffectSequenceParseAttempt::UnsupportedSupportLimit(failure);
        }
    };
    let mut context = derive_context(&costs, context);
    // This parent reads `Activate only ...` below and the caller applies it.
    context.ability_restriction_owner = super::AbilityRestrictionOwner::Activated;
    cursor.enter("activation.effect-sequence.effects");
    let effects = match if allow_annotation {
        try_recognize_effect_sequence_before_activation_annotation(
            cursor,
            name_links,
            name_failure,
            &context,
        )
    } else {
        try_recognize_effect_sequence_with_context(cursor, name_links, name_failure, &context)
    } {
        EffectSequenceParseAttempt::Parsed(effects) => effects,
        EffectSequenceParseAttempt::RejectedCandidate(failure) => {
            cursor.rollback(checkpoint);
            return ActivatedEffectSequenceParseAttempt::UnsupportedSupportLimit(failure);
        }
        EffectSequenceParseAttempt::FailedCommitted(failure) => {
            return ActivatedEffectSequenceParseAttempt::FailedCommitted(failure);
        }
    };
    let trailer = match recognize_activation_trailer(
        cursor,
        name_links,
        keyword,
        allow_annotation,
        &effects,
        &costs,
    ) {
        Ok(trailer) => trailer,
        Err(failure) => return ActivatedEffectSequenceParseAttempt::FailedCommitted(failure),
    };
    ActivatedEffectSequenceParseAttempt::Parsed(ActivatedEffectSequenceNode {
        costs,
        effects,
        timing_annotation: trailer.timing_annotation,
        restrictions: trailer.restrictions,
        reduction: trailer.reduction,
    })
}

/// What an activation envelope reads after its body: the ability's
/// restrictions (CR 602.5), its trailing parentheticals and a cost
/// reduction (CR 601.2f via 602.2b). Never an effect.
pub(in crate::oracle::canonical) struct ActivationTrailerNode {
    pub timing_annotation: Option<ActivationTimingAnnotation>,
    pub restrictions: super::ActivationRestrictionsNode,
    pub reduction: Option<super::ActivationCostReductionNode>,
}

/// Reads the trailer after a complete body, through the end of the ability.
/// `effects` is the body's last written sentence group, whose symbols and
/// mechanics own their reminders.
fn recognize_activation_trailer(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    keyword: Option<super::ActivationKeyword>,
    allow_annotation: bool,
    effects: &EffectSequenceNode,
    costs: &ActivationCostSequenceNode,
) -> MachineResult<ActivationTrailerNode> {
    // A keyword action paid as a cost owns its own reminder (CR 207.2).
    let cost_actions = || {
        costs.costs.iter().filter_map(|cost| match cost {
            super::LocalActivationCostNode::KeywordAction(action) => Some(action),
            _ => None,
        })
    };
    let mut restrictions = keyword_restrictions(keyword);
    if super::activation_restriction_starts(cursor) {
        let printed = super::recognize_named_activation_restrictions(cursor, name_links)?;
        restrictions.merge(cursor, printed)?;
    }
    // Trailing parentheticals: the instant-timing annotation, the reminder of
    // the labeling keyword, then reminders owned by a symbol or mechanic the
    // ability uses (CR 207.2). Each is read once; any other one fails.
    let mut timing_annotation = None;
    let mut keyword_reminder_read = false;
    while allow_annotation && cursor.peek() == Some("(") {
        if timing_annotation.is_none() && super::instant_timing_annotation_starts(cursor) {
            timing_annotation = Some(recognize_activation_timing_annotation(cursor)?);
        } else if super::parenthesized_restriction_starts(cursor) {
            match keyword {
                Some(keyword) if !keyword_reminder_read => {
                    keyword_reminder_read = true;
                    super::recognize_activation_keyword_reminder(cursor, keyword)?;
                }
                _ => {
                    cursor.enter("activation.keyword-reminder.owner");
                    return Err(cursor.fail(
                        "a parenthesized restriction only as the reminder of the ability's labeling keyword",
                    ));
                }
            }
        } else if let Some((keyword, sentence)) = keyword
            .filter(|_| !keyword_reminder_read)
            .zip(joined_restriction_sentence(cursor))
        {
            keyword_reminder_read = true;
            recognize_joined_reminders(cursor, effects, keyword, sentence)?;
        } else if super::recognize_keyword_action_cost_reminder(cursor, cost_actions()).is_none() {
            super::recognize_owned_ability_reminder(cursor, effects)?;
        }
    }
    let reduction = if allow_annotation
        && cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("this"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("ability"))
        && cursor
            .peek_ahead(2)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("costs"))
    {
        Some(super::recognize_activation_cost_reduction(cursor)?)
    } else {
        None
    };
    // `{6}{B}: Adapt 4. This ability costs {1} less ... . (If this creature
    // ...)`: a reminder of a mechanic of the body may follow the reduction
    // sentence; the body's effects still own it (CR 207.2).
    if reduction.is_some() {
        while cursor.peek() == Some("(") {
            if super::recognize_keyword_action_cost_reminder(cursor, cost_actions()).is_none() {
                super::recognize_owned_ability_reminder(cursor, effects)?;
            }
        }
        // `This ability costs {1} less to activate for each ... . Activate
        // only as a sorcery.`: restrictions are ability metadata wherever
        // they are written after the body (CR 602.5b); one merge keeps a
        // restriction stated twice an explicit failure.
        if super::activation_restriction_starts(cursor) {
            cursor.enter("activation.effect-sequence.trailing-restriction");
            let printed = super::recognize_named_activation_restrictions(cursor, name_links)?;
            restrictions.merge(cursor, printed)?;
        }
    }
    cursor.enter("activation.effect-sequence.complete");
    cursor.finish()?;
    Ok(ActivationTrailerNode {
        timing_annotation,
        restrictions,
        reduction,
    })
}

/// The tokens of one parenthetical that restates a mechanic of the body and
/// then the restrictions of the labeling keyword (`(Target land you control
/// becomes ... . Activate each exhaust ability only once.)`).
#[derive(Clone, Copy)]
struct JoinedReminders {
    /// The first token of the restriction sentence.
    sentence: usize,
    /// The closing parenthesis.
    close: usize,
}

/// The joined reminders of the parenthetical at the cursor, when its last
/// sentence, and not its first, is `Activate ...`. Lexical lookahead only.
fn joined_restriction_sentence(cursor: &OracleTokenCursor<'_>) -> Option<JoinedReminders> {
    let open = cursor.position();
    let length = (1..).find(|offset| cursor.peek_ahead(*offset).is_none_or(|raw| raw == ")"))?;
    cursor.peek_ahead(length)?;
    let sentence = (2..length).rev().find(|offset| {
        cursor.peek_ahead(offset - 1) == Some(".")
            && cursor
                .peek_ahead(*offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case("activate"))
    })?;
    Some(JoinedReminders {
        sentence: open + sentence,
        close: open + length,
    })
}

/// Whether the parenthetical at the cursor joins the reminder of a mechanic
/// with a final `Activate ...` sentence: only the activation trailer, which
/// knows the labeling keyword, reads both halves. Lexical lookahead only.
pub(in crate::oracle::canonical) fn joined_restriction_reminder_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor.peek() == Some("(") && joined_restriction_sentence(cursor).is_some()
}

/// Reads both halves of joined reminders, each as the parenthetical it is
/// when printed alone (CR 207.2): the mechanic's typed reminder, then the
/// keyword's restated restrictions, which must equal its definition.
fn recognize_joined_reminders(
    cursor: &mut OracleTokenCursor<'_>,
    effects: &EffectSequenceNode,
    keyword: super::ActivationKeyword,
    joined: JoinedReminders,
) -> MachineResult<()> {
    let open = cursor.position();
    let tokens = cursor.token_slice(0, usize::MAX);
    let mut mechanic = tokens[..joined.sentence].to_vec();
    mechanic.push(tokens[joined.close].clone());
    let mut reminder = cursor.with_tokens(&mechanic);
    super::recognize_owned_ability_reminder(&mut reminder, effects)?;
    cursor.enter("activation.joined-reminder.mechanic");
    cursor.require(
        reminder.position() == mechanic.len(),
        "the whole reminder of a mechanic before the keyword's restriction",
    )?;
    let mut restriction = tokens.to_vec();
    restriction[joined.sentence - 1] = tokens[open].clone();
    let mut reminder = cursor.with_tokens(&restriction);
    reminder.advance_to(joined.sentence - 1)?;
    super::recognize_activation_keyword_reminder(&mut reminder, keyword)?;
    cursor.enter("activation.joined-reminder.restriction");
    cursor.require(
        reminder.position() == joined.close + 1,
        "the keyword's restriction as the last sentence of the parenthetical",
    )?;
    cursor.advance_to(joined.close + 1)
}

/// The activation envelope over the shared effect program (CR 608.2c,
/// 603.12): a body with a permission, an outcome block, a reflexive ability
/// or a replacing `instead` sentence. A caller reads it only after the one
/// shared sequence declined the body, which keeps its exact historical IR.
pub(in crate::oracle::canonical) fn recognize_activated_effect_program_with_cost_context(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
    derive_context: impl FnOnce(
        &ActivationCostSequenceNode,
        &EffectRecognitionContext,
    ) -> EffectRecognitionContext,
) -> MachineResult<(
    ActivationCostSequenceNode,
    super::EffectProgramNode,
    ActivationTrailerNode,
)> {
    let (costs, keyword) = recognize_activation_prefix(cursor, name_links)?;
    let mut context = derive_context(&costs, context);
    context.ability_restriction_owner = super::AbilityRestrictionOwner::Activated;
    cursor.enter("activation.effect-program.operator");
    cursor.require(
        super::effect_program_operator_follows(cursor),
        "an activation body that needs the program reader",
    )?;
    cursor.enter("activation.effect-program.effects");
    let program =
        super::recognize_effect_program_with_context(cursor, name_links, name_failure, &context)?;
    let trailer = recognize_activation_trailer(
        cursor,
        name_links,
        keyword,
        true,
        program.inner_sequence(),
        &costs,
    )?;
    Ok((costs, program, trailer))
}

/// A modal activated ability (CR 700.2): the shared activation costs, then
/// the shared modal container, whose modes are chosen as the ability is put
/// on the stack (CR 602.2b, 700.2a). Restrictions written between the header
/// and the first mode (`Choose one. Activate only as a sorcery.`) belong to
/// the ability, exactly like trailing ones (CR 602.5b).
#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) struct ActivatedModalNode {
    pub costs: ActivationCostSequenceNode,
    pub modal: super::EffectSequenceModalNode,
    pub restrictions: super::ActivationRestrictionsNode,
}

pub(in crate::oracle::canonical) enum ActivatedModalParseAttempt {
    /// No activation envelope, or its body is not a modal container; the
    /// cursor is restored for the ordinary activated program.
    NotClaimed,
    Parsed(ActivatedModalNode),
    /// The costs and the modal markers committed this parent; the header or
    /// a mode failed in its own state.
    FailedCommitted(MachineFailure),
}

/// Claims `COSTS: Choose N — • MODE • MODE ...` once the costs and colon are
/// read and the body carries the modal container's markers (`choose` and a
/// mode bullet). The body is the shared modal container read with the
/// activation's own body context, so a mode's `this creature` or `equipped
/// creature` names the source exactly as an ordinary activated body does.
pub(in crate::oracle::canonical) fn try_recognize_activated_modal_with_cost_context(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
    derive_context: impl FnOnce(
        &ActivationCostSequenceNode,
        &EffectRecognitionContext,
    ) -> EffectRecognitionContext,
) -> ActivatedModalParseAttempt {
    // The claim is decided on a trial cursor, so an unclaimed body leaves
    // the caller's cursor and trace exactly as they were.
    let mut trial = cursor.clone();
    let Ok((costs, keyword)) = recognize_activation_prefix(&mut trial, name_links) else {
        return ActivatedModalParseAttempt::NotClaimed;
    };
    if !super::modal_body_starts(&trial) {
        return ActivatedModalParseAttempt::NotClaimed;
    }
    *cursor = trial;
    let context = derive_context(&costs, context);
    cursor.enter("activation.modal.body");
    let mut printed = None;
    let modal = super::recognize_effect_sequence_modal_with_header_sentence(
        cursor,
        name_links,
        name_failure,
        &context,
        &mut |cursor| {
            if !super::activation_restriction_starts(cursor) {
                return Ok(false);
            }
            cursor.enter("activation.modal.header-restriction");
            printed = Some(super::recognize_named_activation_restrictions(
                cursor, name_links,
            )?);
            Ok(true)
        },
    );
    let modal = match modal {
        Ok(modal) => modal,
        Err(failure) => return ActivatedModalParseAttempt::FailedCommitted(failure),
    };
    let mut restrictions = keyword_restrictions(keyword);
    if let Some(printed) = printed
        && let Err(failure) = restrictions.merge(cursor, printed)
    {
        return ActivatedModalParseAttempt::FailedCommitted(failure);
    }
    ActivatedModalParseAttempt::Parsed(ActivatedModalNode {
        costs,
        modal,
        restrictions,
    })
}

#[cfg(test)]
#[path = "activated_effect_sequence_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "activated_modal_tests.rs"]
mod modal_tests;
