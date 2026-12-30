//! `shuffle ZONES into LIBRARY`: the shuffle keyword action with an object.
//!
//! ```text
//! ShuffleInto := "shuffle" "your" ZoneList "into" "your" "library"
//!              | "shuffle" PermanentTargets LibraryDestination
//!              | "shuffle" ("all" | "each") PermanentQuery LibraryDestination
//! ZoneList    := the shared card zone list (`hand`, `graveyard`, coordinated)
//! PermanentTargets := the shared target list, every slot a permanent
//! ```
//!
//! "Shuffle X into a library" puts X into that library, then shuffles it
//! (CR 701.24a, 701.24b). Every card goes to its owner's library (CR 400.3),
//! so the action composes the ordinary card move of each zone's contents and
//! the ordinary shuffle of the acting player's library; no combined shuffle
//! operation exists. The acting player is the clause's: the imperative names
//! the controller, and a performer subject (`each player shuffles their hand
//! and graveyard into their library`) is read by the performer's person
//! shift, so the same reader serves every player subject.
//!
//! The reader is transactional: it claims only `shuffle your` followed by a
//! hand or graveyard. Shuffling a library alone (`shuffle your library`)
//! stays with the card-action reader. After the claim, every failure is this
//! frame's own explicit diagnostic.
use super::super::{MachineResult, OracleTokenCursor};
use super::*;

/// True when the cursor starts `shuffle your hand|graveyard ...`.
pub(in crate::oracle::canonical) fn shuffle_zones_into_library_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| is_verb_form(raw, VerbLemma::Shuffle, VerbForm::Base))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("your"))
        && cursor.peek_ahead(2).is_some_and(|raw| {
            ["hand", "graveyard"]
                .iter()
                .any(|zone| raw.eq_ignore_ascii_case(zone))
        })
}

/// `shuffle your ZONES into your library`: one card move per zone into its
/// owner's library, then the shuffle of the acting player's library, in
/// that order. `shuffle TARGET-PERMANENTS into its owner's library`: the
/// declared permanents move to their owners' libraries, each then shuffled
/// (CR 701.24b). `Ok(None)` when the frame does not start at the cursor.
pub(in crate::oracle::canonical) fn try_recognize_shuffle_zones_into_library(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<Vec<CardActionNode>>> {
    if let Some(action) = try_recognize_shuffle_permanent_targets(cursor)? {
        return Ok(Some(vec![action]));
    }
    if !shuffle_zones_into_library_starts(cursor) {
        return Ok(None);
    }
    cursor.enter("effect.shuffle-into.verb");
    cursor.consume(verb_entry(VerbLemma::Shuffle).surface(VerbForm::Base))?;
    cursor.enter("effect.shuffle-into.zone-owner");
    cursor.consume("your")?;
    cursor.enter("effect.shuffle-into.zones");
    let zones = recognize_card_zone_list(cursor)?;
    cursor.enter("effect.shuffle-into.zone-kind");
    cursor.require(
        zones
            .iter()
            .all(|zone| matches!(zone, CardZoneName::Hand | CardZoneName::Graveyard)),
        "a hand or graveyard shuffled into a library",
    )?;
    cursor.enter("effect.shuffle-into.destination");
    cursor.consume_phrase(&["into", "your", "library"])?;
    let mut actions = zones
        .into_iter()
        .map(|zone| CardActionNode::Move {
            cards: CardOperandNode::ZoneCollection(CardZoneCollectionNode {
                zone,
                owner: CardZoneOwnerNode::Player(LocalPlayerReference::Controller),
                predicate: None,
                quantity: None,
                additional_zones: Vec::new(),
                drawn_this_turn: false,
                except_end: None,
            }),
            // The library is shuffled next: the placement order is not
            // observable, and each card goes to its owner's library.
            destination: CardMoveDestinationNode {
                zone: CardZoneName::Library,
                owner: CardMoveOwnerNode::EachCardOwner,
                position: Some(LibraryPosition::Bottom),
                order: Some(CollectionOrder::Random),
                tapped: false,
                entering_counters: None,
                face_down: false,
                transformed: false,
                shuffle: false,
                attached_to: None,
                origin_library: false,
                attacking: None,
                origin: None,
                until: None,
                alternatives: Vec::new(),
            },
        })
        .collect::<Vec<_>>();
    actions.push(CardActionNode::Shuffle {
        owner: LocalPlayerReference::Controller,
    });
    cursor.enter("effect.shuffle-into.complete");
    Ok(Some(actions))
}

/// `shuffle TARGETS into its owner's library` (Rishadan Pawnshop's `shuffle
/// target nontoken permanent you control into its owner's library`): the
/// shared target list declares the permanents and the shared shuffle
/// destination owns the library. The frame claims only a target list whose
/// every slot names a permanent (CR 110.1) followed by `into`; target cards
/// in another zone stay with the card-target operand. After the claim, a
/// destination failure is this frame's own diagnostic.
fn try_recognize_shuffle_permanent_targets(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<CardActionNode>> {
    if !cursor
        .peek()
        .is_some_and(|raw| is_verb_form(raw, VerbLemma::Shuffle, VerbForm::Base))
    {
        return Ok(None);
    }
    let mut trial = cursor.clone();
    trial.enter("effect.shuffle-into.verb");
    trial.consume(verb_entry(VerbLemma::Shuffle).surface(VerbForm::Base))?;
    let mut operand = trial.clone();
    operand.enter("effect.shuffle-into.permanent-targets");
    let Ok(targets) = recognize_target_list(&mut operand) else {
        return Ok(None);
    };
    if targets.slots.is_empty()
        || !targets
            .slots
            .iter()
            .all(|slot| selector_guarantees_permanent(&slot.selector))
        || !operand
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("into"))
    {
        return Ok(None);
    }
    trial = operand;
    let destination = recognize_shuffle_library_destination(&mut trial)?;
    trial.enter("effect.shuffle-into.complete");
    *cursor = trial;
    Ok(Some(CardActionNode::Move {
        cards: CardOperandNode::PermanentTargets(targets),
        destination,
    }))
}

/// `shuffle all|each PERMANENT-QUERY into their owners' libraries`
/// (`Each player shuffles all permanents they own into their library`,
/// `they shuffle each nonland permanent they control into its owner's
/// library`): the shared resolution selection of battlefield permanents
/// (`permanent_selection.rs`) and the shared shuffle destination. The
/// distributive `each` selects the same set as `all`; the selection child
/// reads it over a view of the same tokens whose determiner is `all` (equal
/// length, indices and spans). The frame claims only a battlefield query
/// followed by `into`; cards in another zone stay with the card operand.
/// After the claim, a destination failure is this frame's own diagnostic.
///
/// The sequence parent dispatches it as a `LocalEffectNode::SelectedPermanents`
/// before the card-action reader.
pub(in crate::oracle::canonical) fn try_recognize_shuffle_selected_permanents(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<SelectedPermanentsEffectNode>> {
    if !cursor
        .peek()
        .is_some_and(|raw| is_verb_form(raw, VerbLemma::Shuffle, VerbForm::Base))
        || !cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("all") || raw.eq_ignore_ascii_case("each"))
    {
        return Ok(None);
    }
    let determiner = cursor.position() + 1;
    let mut tokens = cursor.token_slice(0, usize::MAX).to_vec();
    super::source_sacrifice::atomic_action::player_subject::reclassify_token(
        &mut tokens[determiner],
        "all",
    );
    let mut view = cursor.with_tokens(&tokens);
    view.enter("effect.shuffle-into.verb");
    view.consume(verb_entry(VerbLemma::Shuffle).surface(VerbForm::Base))?;
    view.enter("effect.shuffle-into.permanent-selection");
    let Ok(operand) = recognize_permanent_selection_operand(&mut view) else {
        return Ok(None);
    };
    if operand.bounds.is_some()
        || !view
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("into"))
    {
        return Ok(None);
    }
    cursor.advance_to(view.position())?;
    recognize_shuffle_library_destination(cursor)?;
    cursor.enter("effect.shuffle-into.complete");
    Ok(Some(SelectedPermanentsEffectNode {
        action: SelectedPermanentAction::ShuffleIntoOwnerLibrary,
        operand,
        until: None,
        airbend: false,
    }))
}

/// `put all|each PERMANENT-QUERY on top of|on the bottom of their owners'
/// libraries` (`Put all creatures on the bottom of their owners'
/// libraries.`): the shared resolution selection of battlefield permanents
/// and the owner's library at one end (CR 400.3). The frame claims only a
/// battlefield query followed by `on`; after the claim, a destination
/// failure is its own diagnostic.
pub(in crate::oracle::canonical) fn try_recognize_put_selected_permanents_on_library(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<SelectedPermanentsEffectNode>> {
    if !cursor
        .peek()
        .is_some_and(|raw| is_verb_form(raw, VerbLemma::Put, VerbForm::Base))
        || !cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("all") || raw.eq_ignore_ascii_case("each"))
    {
        return Ok(None);
    }
    let determiner = cursor.position() + 1;
    let mut tokens = cursor.token_slice(0, usize::MAX).to_vec();
    super::source_sacrifice::atomic_action::player_subject::reclassify_token(
        &mut tokens[determiner],
        "all",
    );
    let mut view = cursor.with_tokens(&tokens);
    view.enter("effect.put-on-library.verb");
    view.consume(verb_entry(VerbLemma::Put).surface(VerbForm::Base))?;
    view.enter("effect.put-on-library.permanent-selection");
    let Ok(operand) = recognize_permanent_selection_operand(&mut view) else {
        return Ok(None);
    };
    if operand.bounds.is_some()
        || !view
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("on"))
    {
        return Ok(None);
    }
    cursor.advance_to(view.position())?;
    cursor.enter("effect.put-on-library.position");
    cursor.consume("on")?;
    let bottom = if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("top"))
    {
        cursor.consume_phrase(&["top", "of"])?;
        false
    } else {
        cursor.consume_phrase(&["the", "bottom", "of"])?;
        true
    };
    cursor.enter("effect.put-on-library.owner-library");
    cursor.consume("their")?;
    let owners = cursor
        .peek()
        .filter(|raw| {
            raw.eq_ignore_ascii_case("owners'") || raw.eq_ignore_ascii_case("owners\u{2019}")
        })
        .map(ToOwned::to_owned)
        .ok_or_else(|| cursor.fail("`owners'` libraries"))?;
    cursor.consume(&owners)?;
    cursor.consume("libraries")?;
    cursor.enter("effect.put-on-library.complete");
    Ok(Some(SelectedPermanentsEffectNode {
        action: SelectedPermanentAction::PutOnOwnerLibrary { bottom },
        operand,
        until: None,
        airbend: false,
    }))
}

/// `into its owner's library`, `into their owners' libraries`, `into your
/// library`, `into their library`: the library a shuffled object goes to.
/// Every card goes to its owner's library (CR 400.3) whatever possessive is
/// written, so the destination is always each moved card's owner's library,
/// placed in a random order and then shuffled (CR 701.24b).
pub(in crate::oracle::canonical) fn recognize_shuffle_library_destination(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CardMoveDestinationNode> {
    cursor.enter("effect.shuffle-into.destination");
    let destination = match try_recognize_card_move_destination(cursor) {
        CollectionOperandAttempt::Recognized(fragment) => fragment.node,
        CollectionOperandAttempt::NotClaimed => {
            return Err(cursor.fail("`into` a library after the shuffled object"));
        }
        CollectionOperandAttempt::RejectedCandidate(failure)
        | CollectionOperandAttempt::FailedCommitted(failure) => return Err(failure),
    };
    cursor.enter("effect.shuffle-into.library");
    cursor.require(
        destination.zone == CardZoneName::Library
            && destination.position.is_none()
            && destination.order.is_none(),
        "an unpositioned library: a shuffle leaves no position or order",
    )?;
    Ok(CardMoveDestinationNode {
        zone: CardZoneName::Library,
        owner: CardMoveOwnerNode::EachCardOwner,
        position: Some(LibraryPosition::Bottom),
        order: Some(CollectionOrder::Random),
        tapped: false,
        entering_counters: None,
        face_down: false,
        transformed: false,
        shuffle: true,
        attached_to: None,
        origin_library: false,
        attacking: None,
        origin: None,
        until: None,
        alternatives: Vec::new(),
    })
}

/// True when `shuffle` is followed by an object rather than ending its
/// instruction (`Then shuffle.`, `shuffle, then ...`, `shuffle your library`).
pub(in crate::oracle::canonical) fn shuffle_object_follows(cursor: &OracleTokenCursor<'_>) -> bool {
    match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
        None | Some("." | "," | ";" | ")" | "and" | "then") => false,
        Some("your") => !cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("library")),
        Some(_) => true,
    }
}

/// The library that operands coordinated after `shuffle` share, written once
/// after the last of them (`into their owners' libraries`). Read on a copy:
/// the last operand consumes the same words. Every shuffled object goes to
/// its own owner's library (CR 400.3), so a shared destination and a
/// restated one are the same.
fn recognize_coordinated_library_destination(cursor: &OracleTokenCursor<'_>) -> MachineResult<()> {
    let mut destination = cursor.clone();
    destination.enter("effect.shuffle-source.coordinated-destination");
    let into = (0..)
        .map_while(|offset| cursor.peek_ahead(offset).map(|raw| (offset, raw)))
        .take_while(|(_, raw)| !matches!(*raw, "." | ";" | ":" | ","))
        .filter(|(_, raw)| raw.eq_ignore_ascii_case("into"))
        .last()
        .map(|(offset, _)| offset)
        .ok_or_else(|| destination.fail("`into` a library after the coordinated operands"))?;
    destination.advance_to(cursor.position() + into)?;
    destination.enter("effect.shuffle-source.coordinated-owner");
    destination.require(
        destination
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("their")),
        "the coordinated operands' own libraries",
    )?;
    recognize_shuffle_library_destination(&mut destination).map(|_| ())
}

/// `shuffle SOURCE into its owner's library`: the source object (a name
/// linked to the current card or face, or `this OBJECT`) moves to its
/// owner's library, which is then shuffled (CR 701.24b). `Ok(None)` when no
/// source reference follows the verb (the card-action reader owns `it`,
/// targets and collections); once the source is read, any other
/// destination fails here.
pub(in crate::oracle::canonical) fn try_recognize_shuffle_source_into_library(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[crate::oracle::syntax::ResolvedNameLink],
    name_failure: Option<&crate::oracle::syntax::NameResolutionFailure>,
) -> MachineResult<Option<MoveSourceEffectNode>> {
    if !cursor
        .peek()
        .is_some_and(|raw| is_verb_form(raw, VerbLemma::Shuffle, VerbForm::Base))
    {
        return Ok(None);
    }
    let mut trial = cursor.clone();
    trial.enter("effect.shuffle-source.verb");
    trial.consume(verb_entry(VerbLemma::Shuffle).surface(VerbForm::Base))?;
    let starts_source = trial
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("this"))
        || name_links.iter().any(|link| {
            link.token_start == trial.position()
                && matches!(
                    link.kind,
                    crate::oracle::syntax::NameLinkKind::CurrentCard
                        | crate::oracle::syntax::NameLinkKind::CurrentFace
                )
        });
    if !starts_source {
        return Ok(None);
    }
    trial.enter("effect.shuffle-source.source");
    let source = recognize_source_reference(&mut trial, name_links, name_failure)?;
    if trial
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("and"))
    {
        // `shuffle SOURCE and OPERAND into their owners' libraries`: the
        // cursor stays at the coordinator; the enclosing sequence reads the
        // operand as a gapped conjunct of `shuffle` with the same
        // destination.
        recognize_coordinated_library_destination(&trial)?;
    } else {
        recognize_shuffle_library_destination(&mut trial)?;
    }
    trial.enter("effect.shuffle-source.complete");
    *cursor = trial;
    // The source moves from wherever it is (a permanent, a card in a
    // graveyard, or the resolving spell); no origin is written.
    Ok(Some(MoveSourceEffectNode {
        source,
        from: SourceZone::Battlefield,
        to: SourceZone::Library,
        face_change: SourceFaceChange::Preserve,
        controller: SourceMoveController::Owner,
        tapped: false,
        attached_to: None,
        entering_counters: None,
        attacking: None,
        origin_presupposed: false,
    }))
}

#[cfg(test)]
#[path = "shuffle_into_tests.rs"]
mod tests;
