use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    EffectRecognitionContext, LocalObjectReference, MoveSourceEffectNode, SourceFaceChange,
    SourceMoveController, SourceZone, recognize_contextual_permanent_operand,
    recognize_source_reference, recognize_source_reference_with_antecedent,
};

/// Lookahead at `put OBJECT from your hand|graveyard`: the moved object names
/// the card zone it leaves before its destination. Pure.
pub(in crate::oracle::canonical) fn source_card_origin_follows(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    for offset in 1..8 {
        match cursor
            .peek_ahead(offset)
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("from") => {
                return cursor
                    .peek_ahead(offset + 1)
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("your"))
                    && cursor.peek_ahead(offset + 2).is_some_and(|raw| {
                        raw.eq_ignore_ascii_case("hand") || raw.eq_ignore_ascii_case("graveyard")
                    });
            }
            Some("on" | "onto" | "into" | "." | "," | ";") | None => return false,
            Some(_) => {}
        }
    }
    false
}

/// The one card an earlier instruction of this program put into the
/// graveyard, when a bare pronoun moved from there names it (CR 608.2c):
/// `discard a card. If you discard a land card this way, put it from your
/// graveyard onto the battlefield`.
fn pronoun_result_card(
    cursor: &OracleTokenCursor<'_>,
    pronoun: bool,
) -> Option<super::ActionResultReference> {
    let environment = cursor.binding_environment()?;
    environment
        .result_object
        .as_ref()
        .filter(|result| {
            pronoun
                && result.number == super::GrammaticalNumber::Singular
                && !result.reference.permanent
                && result.reference.effect_index < super::PRIOR_STEP_RESULT_OFFSET
                && matches!(
                    result.verb,
                    Some(super::ActionResultVerb::Discarded | super::ActionResultVerb::Milled)
                )
        })
        .map(|result| result.reference)
}

/// A pronoun moved from the graveyard after an instruction or a payment
/// that put one object there names that object, not the source (CR 608.2c).
/// A result this frame cannot bind (`pronoun_result_card`) is refused
/// instead of moving the source.
fn require_bound_pronoun(
    cursor: &OracleTokenCursor<'_>,
    pronoun: bool,
    context: &EffectRecognitionContext,
) -> MachineResult<()> {
    let put_into_graveyard = |result: &super::ActionResultObject| {
        matches!(
            result.verb,
            Some(
                super::ActionResultVerb::Discarded
                    | super::ActionResultVerb::Milled
                    | super::ActionResultVerb::Sacrificed
            )
        )
    };
    let environment = cursor.binding_environment();
    let nearer = [
        context.frame.prior_step_result.as_ref(),
        environment.and_then(|environment| environment.result_object.as_ref()),
        environment.and_then(|environment| environment.frame.prior_step_result.as_ref()),
    ]
    .into_iter()
    .flatten()
    .any(put_into_graveyard);
    cursor.require(
        !(pronoun && nearer) || pronoun_result_card(cursor, pronoun).is_some(),
        "the source card; the pronoun names the card an earlier action put into the graveyard",
    )
}

/// The object-to-zone frame of `put` and `return` over the source card or,
/// for a pronoun, over the one card an earlier instruction put into the
/// graveyard. Both share one frame; only the moved object differs.
pub(in crate::oracle::canonical) fn recognize_card_zone_move_effect(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<super::LocalEffectNode> {
    let result = pronoun_result_card(cursor, pronoun_object_follows_verb(cursor));
    let movement = recognize_source_zone_move_effect(cursor, name_links, name_failure, context)?;
    let Some(result) =
        result.filter(|_| movement.from == SourceZone::Graveyard && !movement.origin_presupposed)
    else {
        return Ok(super::LocalEffectNode::MoveSource(movement));
    };
    cursor.enter("effect.move-result-card.entry-support");
    cursor.require(
        movement.attached_to.is_none(),
        "an entry of the earlier action's card without an attachment",
    )?;
    Ok(super::LocalEffectNode::MoveResultCard(
        super::MoveResultCardNode { result, movement },
    ))
}

/// The object after the verb is written as a bare singular pronoun.
fn pronoun_object_follows_verb(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor.peek_ahead(1).is_some_and(|raw| {
        ["it", "him", "her"]
            .iter()
            .any(|pronoun| raw.eq_ignore_ascii_case(pronoun))
    })
}

/// Recognizes one source-object zone move. A caller composes exile and return
/// as two effects, so an intervening zone-change event remains observable.
pub(in crate::oracle::canonical) fn recognize_source_zone_move_effect(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<MoveSourceEffectNode> {
    cursor.enter("effect.move-source.action");
    let pronoun = pronoun_object_follows_verb(cursor);
    match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
        Some("exile") => {
            crate::oracle::canonical::automata::consume_lemma(
                cursor,
                crate::oracle::canonical::automata::VerbLemma::Exile,
                crate::oracle::canonical::automata::VerbAgreement::Base,
            )?;
            cursor.enter("effect.move-source.exile.source");
            let source = recognize_source_reference(cursor, name_links, name_failure)?;
            // `exile this card from your graveyard`: the explicit origin is
            // the only proof the source card is moved from there.
            cursor.enter("effect.move-source.exile.origin");
            let from = if cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("from"))
            {
                cursor.consume_phrase(&["from", "your", "graveyard"])?;
                SourceZone::Graveyard
            } else {
                SourceZone::Battlefield
            };
            // `Exile NAME with N KIND counters on it` (CR 702.62a): the
            // shared entry-counter reader of every object-to-zone frame;
            // the source is exiled with them.
            let entering_counters = if cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("with"))
            {
                cursor.enter("effect.move-source.exile.counters");
                Some(super::recognize_entering_counters(cursor)?)
            } else {
                None
            };
            cursor.enter("effect.move-source.complete");
            Ok(MoveSourceEffectNode {
                source,
                from,
                to: SourceZone::Exile,
                face_change: SourceFaceChange::Preserve,
                controller: SourceMoveController::Preserve,
                tapped: false,
                attached_to: None,
                entering_counters,
                attacking: None,
                origin_presupposed: false,
            })
        }
        Some("return") => {
            crate::oracle::canonical::automata::consume_lemma(
                cursor,
                crate::oracle::canonical::automata::VerbLemma::Return,
                crate::oracle::canonical::automata::VerbAgreement::Base,
            )?;
            cursor.enter("effect.move-source.return.source");
            let source = recognize_source_reference_with_antecedent(
                cursor,
                name_links,
                name_failure,
                context.source.as_ref(),
            )?;
            // `return SOURCE and OPERAND to DESTINATION`: the destination is
            // written once after the coordinated operands.
            if cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("and"))
            {
                return recognize_coordinated_source_return(cursor, source);
            }
            // An explicit origin is the only proof of where the source is
            // moved from; the bare form keeps its transformed-return meaning.
            cursor.enter("effect.move-source.return.origin");
            let origin = if cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("from"))
            {
                cursor.consume("from")?;
                cursor.consume("your")?;
                cursor.consume("graveyard")?;
                cursor.enter("effect.move-source.return.origin.antecedent");
                require_bound_pronoun(cursor, pronoun, context)?;
                Some(SourceZone::Graveyard)
            } else {
                None
            };
            cursor.enter("effect.move-source.return.destination");
            cursor.consume("to")?;
            if origin == Some(SourceZone::Graveyard)
                && cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("the"))
            {
                // `from your graveyard to the battlefield [tapped]`: the card
                // enters under the control of the player putting it there
                // (CR 110.2), the ability's controller.
                cursor.enter("effect.move-source.return.battlefield");
                cursor.consume_phrase(&["the", "battlefield"])?;
                let tapped = cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("tapped"));
                if tapped {
                    cursor.consume("tapped")?;
                }
                // `tapped and attacking [DEFENDER]` (CR 508.4): the shared
                // attacking-entry reader of every battlefield destination.
                let attacking = if tapped
                    && cursor
                        .peek()
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("and"))
                    && cursor
                        .peek_ahead(1)
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("attacking"))
                {
                    cursor.consume("and")?;
                    Some(super::recognize_entering_attack(cursor)?)
                } else {
                    None
                };
                // `with N COUNTER counter(s) on it`: the shared entry-counter
                // reader of card moves; the source enters with them (CR
                // 122.6), it does not receive them after entering.
                let entering_counters = if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("with"))
                {
                    cursor.enter("effect.move-source.return.entering-counters");
                    Some(super::recognize_entering_counters(cursor)?)
                } else {
                    None
                };
                // `attached to OBJECT`: the shared permanent operand names
                // the permanent the source enters attached to (CR 303.4f).
                let attached_to = if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("attached"))
                {
                    cursor.enter("effect.move-source.return.attached-to");
                    cursor.consume_phrase(&["attached", "to"])?;
                    Some(recognize_contextual_permanent_operand(
                        cursor,
                        name_links,
                        name_failure,
                        context,
                    )?)
                } else {
                    None
                };
                cursor.enter("effect.move-source.complete");
                return Ok(MoveSourceEffectNode {
                    source,
                    from: SourceZone::Graveyard,
                    to: SourceZone::Battlefield,
                    face_change: SourceFaceChange::Preserve,
                    controller: SourceMoveController::Preserve,
                    tapped,
                    attached_to,
                    entering_counters,
                    attacking,
                    origin_presupposed: false,
                });
            }
            // `return this card to your hand` (no written origin): a card,
            // not a permanent (which returns to its owner's hand), that its
            // owner's ability returns from the graveyard it was put into or
            // is checked to be in. The same move as the explicit origin.
            let card_to_hand = origin.is_none()
                && cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("your"))
                && cursor
                    .peek_ahead(1)
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("hand"));
            if origin == Some(SourceZone::Graveyard) || card_to_hand {
                cursor.consume("your")?;
                cursor.consume("hand")?;
                cursor.enter("effect.move-source.complete");
                return Ok(MoveSourceEffectNode {
                    source,
                    from: SourceZone::Graveyard,
                    to: SourceZone::Hand,
                    face_change: SourceFaceChange::Preserve,
                    controller: SourceMoveController::Preserve,
                    tapped: false,
                    attached_to: None,
                    entering_counters: None,
                    attacking: None,
                    origin_presupposed: card_to_hand,
                });
            }
            if origin.is_none()
                && cursor.peek().is_some_and(|raw| {
                    ["its", "his", "her"]
                        .iter()
                        .any(|pronoun| raw.eq_ignore_ascii_case(pronoun))
                })
            {
                // CR 108.3: a permanent returns to its owner's hand, which
                // may differ from its controller's. The possessive is the
                // source's own pronoun (`return him to his owner's hand`).
                cursor.enter("effect.move-source.return.owners-hand");
                let pronoun = cursor.peek().unwrap_or("its").to_owned();
                cursor.consume(&pronoun)?;
                let owner = cursor
                    .peek()
                    .filter(|raw| {
                        raw.eq_ignore_ascii_case("owner's")
                            || raw.eq_ignore_ascii_case("owner\u{2019}s")
                    })
                    .map(str::to_owned)
                    .ok_or_else(|| cursor.fail("owner's"))?;
                cursor.consume(&owner)?;
                cursor.consume("hand")?;
                cursor.enter("effect.move-source.complete");
                return Ok(MoveSourceEffectNode {
                    source,
                    from: SourceZone::Battlefield,
                    to: SourceZone::Hand,
                    face_change: SourceFaceChange::Preserve,
                    controller: SourceMoveController::Owner,
                    tapped: false,
                    attached_to: None,
                    entering_counters: None,
                    attacking: None,
                    origin_presupposed: false,
                });
            }
            // `return NAME to the battlefield [tapped] [transformed] [under
            // POSSESSOR's control] [with COUNTERS]` (no written origin): the
            // source returns from the exile an earlier effect of the same
            // program moved it to; the lowering refuses the move without
            // that exile (CR 400.7). Each modifier is an independent entry
            // attribute read in Oracle order.
            cursor.consume_phrase(&["the", "battlefield"])?;
            cursor.enter("effect.move-source.return.tapped");
            let tapped = cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("tapped"));
            if tapped {
                cursor.consume("tapped")?;
            }
            cursor.enter("effect.move-source.return.face-change");
            let face_change = if cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("transformed"))
            {
                cursor.consume("transformed")?;
                SourceFaceChange::Transform
            } else {
                SourceFaceChange::Preserve
            };
            cursor.enter("effect.move-source.return.controller");
            let controller = if cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("under"))
            {
                recognize_source_return_controller(cursor)?
            } else {
                SourceMoveController::Preserve
            };
            let entering_counters = if cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("with"))
            {
                cursor.enter("effect.move-source.return.entering-counters");
                Some(super::recognize_entering_counters(cursor)?)
            } else {
                None
            };
            // `attached to OBJECT` after a return from exile names a new
            // object (CR 400.7) the attach-on-entry lowering cannot bind:
            // refused explicitly instead of attaching the exiled card.
            cursor.enter("effect.move-source.return.from-exile.attachment");
            cursor.require(
                !cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("attached")),
                "a source return from exile without an attachment",
            )?;
            cursor.enter("effect.move-source.complete");
            Ok(MoveSourceEffectNode {
                source,
                from: SourceZone::Exile,
                to: SourceZone::Battlefield,
                face_change,
                controller,
                tapped,
                attached_to: None,
                entering_counters,
                attacking: None,
                origin_presupposed: false,
            })
        }
        // `put this card from your hand|graveyard|exile onto the battlefield
        // [tapped] [transformed]`: the object-to-zone frame of `put` over the
        // source card, whose explicit origin proves where it is moved from.
        Some(_)
            if crate::oracle::canonical::automata::lemma_at(
                cursor,
                crate::oracle::canonical::automata::VerbLemma::Put,
                crate::oracle::canonical::automata::VerbAgreement::Base,
            ) =>
        {
            crate::oracle::canonical::automata::consume_lemma(
                cursor,
                crate::oracle::canonical::automata::VerbLemma::Put,
                crate::oracle::canonical::automata::VerbAgreement::Base,
            )?;
            cursor.enter("effect.move-source.put.source");
            let source = recognize_source_reference_with_antecedent(
                cursor,
                name_links,
                name_failure,
                context.source.as_ref(),
            )?;
            cursor.enter("effect.move-source.put.origin");
            // The ability is activated where the card is (its activation
            // zone follows the origin): the payer's hand or graveyard.
            cursor.consume_phrase(&["from", "your"])?;
            let from = match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
                Some("hand") => {
                    cursor.consume("hand")?;
                    SourceZone::Hand
                }
                Some("graveyard") => {
                    cursor.consume("graveyard")?;
                    cursor.enter("effect.move-source.put.origin.antecedent");
                    require_bound_pronoun(cursor, pronoun, context)?;
                    SourceZone::Graveyard
                }
                _ => return Err(cursor.fail("`hand` or `graveyard` after `from your`")),
            };
            cursor.enter("effect.move-source.put.destination");
            // `on top of your library`, `into your library second from the
            // top`: the shared card-move destination reads the library and
            // its position; the source is placed there (CR 401.4).
            if cursor.peek().is_some_and(|raw| {
                raw.eq_ignore_ascii_case("on") || raw.eq_ignore_ascii_case("into")
            }) {
                return recognize_source_library_placement(cursor, source, from);
            }
            cursor.consume_phrase(&["onto", "the", "battlefield"])?;
            // The shared entry modifiers of a battlefield destination; the
            // card enters under the control of the player putting it there
            // (CR 110.2), the ability's controller.
            let mut modifiers = super::EntryModifiers::new(super::CardMoveOwnerNode::Player(
                super::LocalPlayerReference::Controller,
            ));
            super::recognize_entry_modifiers(
                cursor,
                super::CardZoneName::Battlefield,
                &mut modifiers,
            )?;
            cursor.enter("effect.move-source.put.entry-support");
            cursor.require(
                !modifiers.face_down
                    && modifiers.attached_to.is_none()
                    && modifiers.attacking.is_none()
                    && modifiers.controller
                        == super::CardMoveOwnerNode::Player(super::LocalPlayerReference::Controller),
                "a source entry tapped, transformed or with counters (face-down, attached, attacking and other-controller entries have no source-move writer)",
            )?;
            cursor.enter("effect.move-source.complete");
            Ok(MoveSourceEffectNode {
                source,
                from,
                to: SourceZone::Battlefield,
                face_change: if modifiers.transformed {
                    SourceFaceChange::Transform
                } else {
                    SourceFaceChange::Preserve
                },
                controller: SourceMoveController::Preserve,
                tapped: modifiers.tapped,
                attached_to: None,
                entering_counters: modifiers.entering_counters,
                attacking: modifiers.attacking,
                origin_presupposed: false,
            })
        }
        _ => Err(cursor.fail("`exile`, `return` or `put` source-zone action")),
    }
}

#[cfg(test)]
#[path = "source_zone_move_tests.rs"]
mod tests;

/// `put SOURCE from your graveyard on top of your library` / `into your
/// library second from the top`: the shared card-move destination owns the
/// library and its position (CR 401.4); this reader only admits the
/// controller's own library, as the origin `from your ZONE` names it, and a
/// stated position (the runtime never guesses one).
fn recognize_source_library_placement(
    cursor: &mut OracleTokenCursor<'_>,
    source: LocalObjectReference,
    from: SourceZone,
) -> MachineResult<MoveSourceEffectNode> {
    cursor.enter("effect.move-source.put.library");
    let destination = match super::try_recognize_card_move_destination(cursor) {
        super::CollectionOperandAttempt::Recognized(fragment) => fragment.node,
        super::CollectionOperandAttempt::NotClaimed => {
            return Err(cursor.fail("a library destination after `put`"));
        }
        super::CollectionOperandAttempt::RejectedCandidate(failure)
        | super::CollectionOperandAttempt::FailedCommitted(failure) => return Err(failure),
    };
    cursor.enter("effect.move-source.put.library.destination");
    cursor.require(
        destination.zone == super::CardZoneName::Library
            && destination.owner
                == super::CardMoveOwnerNode::Player(super::LocalPlayerReference::Controller)
            && destination.order.is_none()
            && !destination.shuffle
            && destination.until.is_none(),
        "the ability controller's own library as the destination of a source card",
    )?;
    let position = destination
        .position
        .filter(|position| *position != super::LibraryPosition::ControllerChoiceTopOrBottom)
        .ok_or_else(|| cursor.fail("a stated top, bottom or beneath-the-top library position"))?;
    cursor.enter("effect.move-source.complete");
    Ok(MoveSourceEffectNode {
        source,
        from,
        to: SourceZone::PositionedLibrary(position),
        face_change: SourceFaceChange::Preserve,
        controller: SourceMoveController::Preserve,
        tapped: false,
        attached_to: None,
        entering_counters: None,
        attacking: None,
        origin_presupposed: false,
    })
}

fn is_owner_possessive(raw: &str) -> bool {
    ["owner's", "owner\u{2019}s", "owners'", "owners\u{2019}"]
        .iter()
        .any(|form| raw.eq_ignore_ascii_case(form))
}

/// The index of the last `to` of the clause that starts `offset` tokens
/// ahead of the cursor, with the clause's tokens up to it. The clause ends
/// at its sentence punctuation; `up to N` inside an operand is never the
/// last `to` of a clause that has a destination.
fn last_destination_offset(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let mut last = None;
    for offset in 0.. {
        let Some(raw) = cursor.peek_ahead(offset) else {
            break;
        };
        if matches!(raw, "." | ";" | ":" | ",") {
            break;
        }
        if raw.eq_ignore_ascii_case("to") {
            last = Some(offset);
        }
    }
    last
}

/// `return SOURCE and OPERAND to DESTINATION` (CR 608.2c): the coordinated
/// operands share one destination written after the last of them. The
/// source is read here with the move that destination states for it; the
/// cursor stays at the coordinator, so the enclosing sequence reads the
/// remaining operand as a gapped conjunct of the same verb, whose own
/// destination restates the shared one (`distribute_shared_owner_destination`).
///
/// ```text
/// Shared := "to" ("their"|"its") OWNER-POSSESSIVE ("hand"|"hands")
///         | "from" "your" "graveyard" "to" ("the" "battlefield" ["tapped"] | "your" "hand")
/// ```
fn recognize_coordinated_source_return(
    cursor: &mut OracleTokenCursor<'_>,
    source: LocalObjectReference,
) -> MachineResult<MoveSourceEffectNode> {
    cursor.enter("effect.move-source.return.coordinated-destination");
    let to = last_destination_offset(cursor)
        .ok_or_else(|| cursor.fail("a destination written after the coordinated operands"))?;
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(to + offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    let ends_at = |offset: usize| cursor.peek_ahead(to + offset).is_none_or(|raw| raw == ".");
    let owner_hand = (word(1, "their") || word(1, "its"))
        && cursor.peek_ahead(to + 2).is_some_and(is_owner_possessive)
        && (word(3, "hand") || word(3, "hands"))
        && ends_at(4);
    if owner_hand {
        cursor.enter("effect.move-source.complete");
        return Ok(MoveSourceEffectNode {
            source,
            from: SourceZone::Battlefield,
            to: SourceZone::Hand,
            face_change: SourceFaceChange::Preserve,
            controller: SourceMoveController::Owner,
            tapped: false,
            attached_to: None,
            entering_counters: None,
            attacking: None,
            origin_presupposed: false,
        });
    }
    // The graveyard origin the last operand writes before `to` is the
    // origin of every coordinated card (`this card and up to one other
    // target creature card from your graveyard`).
    let shared_graveyard_origin = to >= 3
        && [(3, "from"), (2, "your"), (1, "graveyard")]
            .iter()
            .all(|(back, expected)| {
                cursor
                    .peek_ahead(to - back)
                    .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
            });
    let battlefield = word(1, "the") && word(2, "battlefield");
    let tapped = battlefield && word(3, "tapped");
    let to_battlefield = battlefield && if tapped { ends_at(4) } else { ends_at(3) };
    let to_hand = word(1, "your") && word(2, "hand") && ends_at(3);
    cursor.require(
        shared_graveyard_origin && (to_battlefield || to_hand),
        "a destination the coordinated operands share (`to their owner's hand`, or `from your graveyard` to `the battlefield` or `your hand`)",
    )?;
    cursor.enter("effect.move-source.complete");
    Ok(MoveSourceEffectNode {
        source,
        from: SourceZone::Graveyard,
        to: if to_battlefield {
            SourceZone::Battlefield
        } else {
            SourceZone::Hand
        },
        face_change: SourceFaceChange::Preserve,
        controller: SourceMoveController::Preserve,
        tapped,
        attached_to: None,
        entering_counters: None,
        attacking: None,
        origin_presupposed: false,
    })
}

/// The gapped conjunct of a coordinated source return reads the shared
/// destination for itself: `their owner's hand` / `their owners' hands`
/// distribute over the coordinated operands, so each operand's own return
/// goes to `its owner's hand` (CR 108.3). Rewrites the last destination of
/// the conjunct that starts at `from`; any other destination is untouched.
pub(in crate::oracle::canonical) fn distribute_shared_owner_destination(
    tokens: &mut [crate::oracle::model::RecognizedEntity],
    from: usize,
) {
    let mut to = None;
    for (index, token) in tokens.iter().enumerate().skip(from) {
        if matches!(token.raw.as_str(), "." | ";" | ":" | ",") {
            break;
        }
        if token.raw.eq_ignore_ascii_case("to") {
            to = Some(index);
        }
    }
    let Some(to) = to else {
        return;
    };
    let raw = |index: usize| tokens.get(index).map(|token| token.raw.as_str());
    let distributes = raw(to + 1).is_some_and(|word| word.eq_ignore_ascii_case("their"))
        && raw(to + 2).is_some_and(is_owner_possessive)
        && raw(to + 3).is_some_and(|word| {
            word.eq_ignore_ascii_case("hand") || word.eq_ignore_ascii_case("hands")
        })
        && raw(to + 4).is_none_or(|word| word == ".");
    if !distributes {
        return;
    }
    for (index, word) in [(to + 1, "its"), (to + 2, "owner's"), (to + 3, "hand")] {
        if let Some(class) = crate::oracle::syntax::recognize_entities(word)
            .into_iter()
            .next()
        {
            tokens[index].category = class.category;
            tokens[index].token_type = class.token_type;
        }
        tokens[index].raw = word.to_string();
    }
}

/// `under its|his|her|their owner's control` (the source's owner, CR 108.3)
/// or `under your control` (the instruction's controller, CR 110.2). Any
/// other controller is refused: no source-move controller represents it.
fn recognize_source_return_controller(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<SourceMoveController> {
    cursor.consume("under")?;
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("your"))
    {
        cursor.consume_phrase(&["your", "control"])?;
        return Ok(SourceMoveController::Preserve);
    }
    let possessor = cursor.consume_type("referenceWord")?;
    cursor.require(
        possessor.raw.eq_ignore_ascii_case("her")
            || possessor.raw.eq_ignore_ascii_case("his")
            || possessor.raw.eq_ignore_ascii_case("its")
            || possessor.raw.eq_ignore_ascii_case("their"),
        "a possessive source anaphor",
    )?;
    let owner = cursor.consume_type("possessivePlayerRoleWord")?;
    cursor.require(
        owner.raw.eq_ignore_ascii_case("owner's")
            || owner.raw.eq_ignore_ascii_case("owner\u{2019}s"),
        "the source owner's control",
    )?;
    cursor.consume("control")?;
    Ok(SourceMoveController::Owner)
}
