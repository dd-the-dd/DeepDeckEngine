use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    EffectRecognitionContext, MoveSourceEffectNode, SourceFaceChange, SourceMoveController,
    SourceZone, recognize_contextual_permanent_operand, recognize_source_reference,
    recognize_source_reference_with_antecedent,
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

/// Recognizes one source-object zone move. A caller composes exile and return
/// as two effects, so an intervening zone-change event remains observable.
pub(in crate::oracle::canonical) fn recognize_source_zone_move_effect(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<MoveSourceEffectNode> {
    cursor.enter("effect.move-source.action");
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
                    SourceZone::Graveyard
                }
                _ => return Err(cursor.fail("`hand` or `graveyard` after `from your`")),
            };
            cursor.enter("effect.move-source.put.destination");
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
