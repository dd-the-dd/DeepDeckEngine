//! Program-level choice procedures that own sentences of their own: a pile
//! separation (CR 700.3) and a villainous choice.
//!
//! Both are procedures of a player over collections or programs the frame
//! reads itself, so each is one frame of the effect program rather than an
//! action of a sentence. The frame recognizes its structural introducer
//! first, then fills typed children:
//!
//! ```text
//! Piles      := PRODUCER ("." SEPARATION | "and" SEPARATION_TAIL) CHOOSER? CONSUMER
//! PRODUCER   := one effect sentence whose observed cards are separated
//!               (`Reveal the top five cards of your library`)
//! SEPARATION := ACTOR "separate(s)" ("those cards" | "them") "into" SHAPE "."
//! SHAPE      := "two piles" | "a face-down pile and a face-up pile"
//! CHOOSER    := "An opponent chooses one of those piles."
//! CONSUMER   := "Put" PILE DESTINATION "and" REST DESTINATION "."
//! PILE       := "that pile" | "the cards in that pile" | "one pile"
//!               | "one of those piles"
//! REST       := "the other [pile]" | "the rest"
//!
//! Villainous := FACING "faces a villainous choice" "\u{2014}" OPTION ", or" OPTION "."
//! FACING     := "each opponent" | "each player" | "target opponent"
//! OPTION     := (they | that player | that opponent) PREDICATE   the facing player's own
//!             | PREDICATE                                        the controller's
//! ```
//!
//! The producer, the options and the destinations are the shared effect
//! sequence and card-destination children; this module adds only the
//! procedure's own words. A pile is never a card-named operation: the
//! lowering composes the shared card choice, the pile choice and ordinary
//! card moves (`effects/choice_procedure_frame.rs`).
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    CardMoveDestinationNode, EffectRecognitionContext, EffectSequenceNode, PlayerPredicate,
    PlayerSetReferenceNode, TargetCardinality, TargetListNode, TargetSelector, VerbAgreement,
    person_shifted_tokens, recognize_card_action_destination,
    recognize_effect_sequence_with_context, recognize_player_set_reference, recognize_target_list,
};
use crate::oracle::model::RecognizedEntity;
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink, recognize_entities};

/// Who performs one step of a pile procedure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PileActor {
    /// The ability's controller.
    Controller,
    /// `an opponent`: one opponent chosen on resolution (CR 608.2d).
    ChosenOpponent,
}

/// How many piles the cards are separated into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PileShape {
    /// `two piles`.
    Two,
    /// `a face-down pile and a face-up pile`: two piles, one of which is
    /// shown to the chooser.
    FaceDownFaceUp,
}

/// `PRODUCER. ACTOR separates those cards into two piles. [CHOOSER chooses
/// one of those piles.] Put PILE DESTINATION and REST DESTINATION.`
#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) struct PileProcedureNode {
    /// The sentence that observes the cards to separate.
    pub producer: EffectSequenceNode,
    /// Who divides the cards (`An opponent separates`, `separate them`).
    pub separator: PileActor,
    pub shape: PileShape,
    /// Who picks the pile: the controller (`Put one pile ...`) or the
    /// opponent a sentence of its own names.
    pub chooser: PileActor,
    /// Where the chosen pile goes.
    pub chosen: CardMoveDestinationNode,
    /// Where the other pile goes.
    pub remainder: CardMoveDestinationNode,
}

/// Who faces a villainous choice.
#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) enum VillainousFacing {
    /// `each opponent`, `each player`: every member faces it in turn order.
    Players(PlayerSetReferenceNode),
    /// `target opponent`: one declared player.
    TargetPlayer(TargetListNode),
}

/// Who performs a villainous option.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum VillainousPerformer {
    /// `They discard three cards`: the facing player's own instruction.
    Facing,
    /// `you may cast a spell`: the controller's.
    Controller,
}

#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) struct VillainousOptionNode {
    pub performer: VillainousPerformer,
    pub body: EffectSequenceNode,
}

/// `FACING faces a villainous choice \u{2014} OPTION, or OPTION.`
#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) struct VillainousChoiceNode {
    pub facing: VillainousFacing,
    pub options: [VillainousOptionNode; 2],
}

#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) enum ChoiceProcedureNode {
    Piles(PileProcedureNode),
    Villainous(VillainousChoiceNode),
}

impl ChoiceProcedureNode {
    /// The last written sentence group of the frame.
    pub(in crate::oracle::canonical) fn inner_sequence(&self) -> &EffectSequenceNode {
        match self {
            Self::Piles(piles) => &piles.producer,
            Self::Villainous(choice) => &choice.options[1].body,
        }
    }

    /// The number of instructions the frame reads in its own sentences.
    pub(in crate::oracle::canonical) fn action_count(&self) -> usize {
        match self {
            Self::Piles(piles) => piles.producer.effects.len(),
            Self::Villainous(choice) => choice
                .options
                .iter()
                .map(|option| option.body.effects.len())
                .sum(),
        }
    }
}

/// A bounded sentence part ends at its own terminator: the token at `at`
/// (the `,` before `or`, `and` before `separate`) is read as the period
/// that closes the sentence the shared sequence reads.
fn close_sentence_at(tokens: &mut [RecognizedEntity], at: usize) {
    if let Some(class) = recognize_entities(".").into_iter().next() {
        tokens[at].category = class.category;
        tokens[at].token_type = class.token_type;
    }
    tokens[at].raw = ".".to_string();
}

fn is(raw: Option<&str>, expected: &str) -> bool {
    raw.is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

/// The word at the absolute token index `absolute`, which must not precede
/// the cursor.
fn word_abs<'a>(cursor: &'a OracleTokenCursor<'_>, absolute: usize) -> Option<&'a str> {
    absolute
        .checked_sub(cursor.position())
        .and_then(|offset| cursor.peek_ahead(offset))
}

fn window_abs(cursor: &OracleTokenCursor<'_>, absolute: usize, words: &[&str]) -> bool {
    words
        .iter()
        .enumerate()
        .all(|(offset, word)| is(word_abs(cursor, absolute + offset), word))
}

/// The top-level sentences from the cursor: absolute `(start, end)` token
/// ranges, `end` after the period. Quotations and parentheses never end one.
fn sentence_spans(cursor: &OracleTokenCursor<'_>) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut start = cursor.position();
    let mut depth = 0usize;
    let mut quoted = false;
    let mut offset = 0;
    while let Some(raw) = cursor.peek_ahead(offset) {
        match raw {
            "\"" | "\u{201c}" | "\u{201d}" => quoted = !quoted,
            _ if quoted => {}
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            "." if depth == 0 => {
                let end = cursor.position() + offset + 1;
                spans.push((start, end));
                start = end;
            }
            _ => {}
        }
        offset += 1;
    }
    let end = cursor.position() + offset;
    if start < end {
        spans.push((start, end));
    }
    spans
}

/// The absolute index of the first top-level token of `[start, end)` that
/// `test` accepts, outside quotations and parentheses.
fn top_level_find(
    cursor: &OracleTokenCursor<'_>,
    start: usize,
    end: usize,
    test: impl Fn(&OracleTokenCursor<'_>, usize) -> bool,
) -> Option<usize> {
    let mut depth = 0usize;
    let mut quoted = false;
    for absolute in start..end {
        match word_abs(cursor, absolute)? {
            "\"" | "\u{201c}" | "\u{201d}" => quoted = !quoted,
            _ if quoted => {}
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            _ if depth == 0 && test(cursor, absolute) => return Some(absolute),
            _ => {}
        }
    }
    None
}

/// `faces a villainous choice` in `[start, end)`.
fn villainous_marker(cursor: &OracleTokenCursor<'_>, start: usize, end: usize) -> Option<usize> {
    top_level_find(cursor, start, end, |cursor, absolute| {
        window_abs(cursor, absolute, &["faces", "a", "villainous", "choice"])
    })
}

/// Where a pile separation sits in its sentence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PileSeparation {
    /// `PRODUCER and separate them into piles`: the same sentence.
    SameSentence { verb: usize },
    /// `ACTOR separates those cards into piles`: a sentence of its own, the
    /// previous sentence being the producer.
    OwnSentence { verb: usize },
}

/// The `separate(s) ... piles` of `[start, end)`, when one starts there.
///
/// The verb is tied to its frame, not found anywhere in the sentence: either
/// the producer's own coordinated `and separate them` (same sentence), or the
/// sentence opens with a pile actor (`An opponent` / `You`) whose verb is
/// `separates` / `separate` followed by `those cards` (own sentence). Any
/// other `separate` (a separation of permanents, a quoted or subordinate
/// `separate`) is not a pile procedure.
fn pile_separation(
    cursor: &OracleTokenCursor<'_>,
    start: usize,
    end: usize,
) -> Option<PileSeparation> {
    let verb = top_level_find(cursor, start, end, |cursor, absolute| {
        let raw = word_abs(cursor, absolute);
        let separate = is(raw, "separate") || is(raw, "separates");
        let same_sentence = absolute > start
            && is(word_abs(cursor, absolute - 1), "and")
            && is(raw, "separate")
            && is(word_abs(cursor, absolute + 1), "them");
        let own_sentence = ((absolute == start + 2
            && window_abs(cursor, start, &["an", "opponent"])
            && is(raw, "separates"))
            || (absolute == start + 1
                && window_abs(cursor, start, &["you"])
                && is(raw, "separate")))
            && window_abs(cursor, absolute + 1, &["those", "cards"]);
        separate && (same_sentence || own_sentence)
    })?;
    let piles = (verb + 1..end).any(|absolute| {
        let raw = word_abs(cursor, absolute);
        is(raw, "pile") || is(raw, "piles")
    });
    if !piles {
        return None;
    }
    Some(if is(word_abs(cursor, verb - 1), "and") {
        PileSeparation::SameSentence { verb }
    } else {
        PileSeparation::OwnSentence { verb }
    })
}

/// Lexical lookahead: the absolute index of the first token of the earliest
/// sentence at which a choice-procedure frame starts, for the program parent
/// to split any leading sentences off. The frame's children prove it.
pub(in crate::oracle::canonical) fn choice_procedure_frame_start(
    cursor: &OracleTokenCursor<'_>,
) -> Option<usize> {
    let spans = sentence_spans(cursor);
    for (index, &(start, end)) in spans.iter().enumerate() {
        if villainous_marker(cursor, start, end).is_some() {
            return Some(start);
        }
        match pile_separation(cursor, start, end) {
            Some(PileSeparation::SameSentence { .. }) => return Some(start),
            // The producer is the previous sentence.
            Some(PileSeparation::OwnSentence { .. }) => {
                return Some(match index.checked_sub(1) {
                    Some(previous) => spans[previous].0,
                    None => start,
                });
            }
            None => {}
        }
    }
    None
}

/// Reads the frame that starts at the cursor (`choice_procedure_frame_start`
/// returned the cursor's position).
pub(in crate::oracle::canonical) fn recognize_choice_procedure_frame(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<ChoiceProcedureNode> {
    cursor.enter("program.choice-procedure");
    let spans = sentence_spans(cursor);
    let (first_start, first_end) = *spans
        .first()
        .ok_or_else(|| cursor.fail("a choice procedure sentence"))?;
    if villainous_marker(cursor, first_start, first_end).is_some() {
        return recognize_villainous_choice(cursor, first_end, name_links, name_failure, context)
            .map(ChoiceProcedureNode::Villainous);
    }
    recognize_pile_procedure(cursor, &spans, name_links, name_failure, context)
        .map(ChoiceProcedureNode::Piles)
}

// ---------------------------------------------------------------------------
// Villainous choice
// ---------------------------------------------------------------------------

/// The first top-level `, or` of `[start, end)`: the boundary of the two
/// options. A later serial comma belongs to the second option's own list.
fn option_boundary(cursor: &OracleTokenCursor<'_>, start: usize, end: usize) -> Option<usize> {
    top_level_find(cursor, start, end, |cursor, absolute| {
        is(word_abs(cursor, absolute), ",") && is(word_abs(cursor, absolute + 1), "or")
    })
}

/// The facing player of a villainous choice: a population or one declared
/// opponent.
fn recognize_villainous_facing(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<VillainousFacing> {
    cursor.enter("program.villainous.facing");
    if is(cursor.peek(), "target") {
        let targets = recognize_target_list(cursor)?;
        cursor.require(
            targets.slots.len() == 1
                && targets.slots[0].cardinality == TargetCardinality::EXACTLY_ONE
                && matches!(
                    targets.slots[0].selector,
                    TargetSelector::Player(PlayerPredicate::Opponent | PlayerPredicate::Any)
                ),
            "one targeted player facing the villainous choice",
        )?;
        return Ok(VillainousFacing::TargetPlayer(targets));
    }
    cursor.require(
        is(cursor.peek(), "each"),
        "`each opponent`, `each player` or `target opponent` before `faces`",
    )?;
    Ok(VillainousFacing::Players(recognize_player_set_reference(
        cursor,
    )?))
}

/// One option of a villainous choice, ending before the absolute index
/// `end`. An option whose subject is the facing player is that player's own
/// instruction and is read in the performer's person (the shared
/// person-shifted reading); any other option is the controller's.
fn recognize_villainous_option(
    cursor: &mut OracleTokenCursor<'_>,
    end: usize,
    closes_at_boundary: bool,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<VillainousOptionNode> {
    cursor.enter("program.villainous.option");
    let (performer, subject_width, agreement) = if is(cursor.peek(), "they") {
        (VillainousPerformer::Facing, 1, VerbAgreement::Base)
    } else if is(cursor.peek(), "that")
        && (is(cursor.peek_ahead(1), "player") || is(cursor.peek_ahead(1), "opponent"))
    {
        (
            VillainousPerformer::Facing,
            2,
            VerbAgreement::ThirdPersonSingular,
        )
    } else {
        (VillainousPerformer::Controller, 0, VerbAgreement::Base)
    };
    if performer == VillainousPerformer::Controller {
        if !closes_at_boundary {
            let body = cursor.bounded(end, |body| {
                recognize_effect_sequence_with_context(body, name_links, name_failure, context)
            })?;
            return Ok(VillainousOptionNode { performer, body });
        }
        let mut tokens = cursor.token_slice(0, usize::MAX).to_vec();
        close_sentence_at(&mut tokens, end);
        let mut view = cursor.with_tokens(&tokens);
        view.enter("program.villainous.option.instruction");
        let body = view.bounded(end + 1, |body| {
            recognize_effect_sequence_with_context(body, name_links, name_failure, context)
        })?;
        cursor.advance_to(end)?;
        return Ok(VillainousOptionNode { performer, body });
    }
    cursor.enter("program.villainous.option.facing");
    cursor.advance_to(cursor.position() + subject_width)?;
    // The facing player's own program names no other player: a `you` inside
    // would be shifted onto the performer instead of the controller.
    for absolute in cursor.position()..end {
        let raw = word_abs(cursor, absolute);
        if is(raw, "you") || is(raw, "your") || is(raw, "yours") {
            return Err(cursor
                .fail("a facing player's own program that names no reference to the controller"));
        }
    }
    let mut tokens = person_shifted_tokens(cursor, agreement, "the player facing the choice")?;
    if closes_at_boundary {
        close_sentence_at(&mut tokens, end);
    }
    let mut shifted = cursor.with_tokens(&tokens);
    shifted.enter("program.villainous.option.instruction");
    let body = shifted.bounded(end + usize::from(closes_at_boundary), |body| {
        recognize_effect_sequence_with_context(body, name_links, name_failure, context)
    })?;
    cursor.advance_to(end)?;
    Ok(VillainousOptionNode { performer, body })
}

fn recognize_villainous_choice(
    cursor: &mut OracleTokenCursor<'_>,
    end: usize,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<VillainousChoiceNode> {
    cursor.enter("program.villainous.introducer");
    if is(cursor.peek(), "then") {
        cursor.consume("then")?;
    }
    let facing = recognize_villainous_facing(cursor)?;
    cursor.enter("program.villainous.verb");
    cursor.consume_phrase(&["faces", "a", "villainous", "choice"])?;
    cursor.enter("program.villainous.dash");
    cursor.consume("\u{2014}")?;
    cursor.enter("program.villainous.options");
    let boundary = option_boundary(cursor, cursor.position(), end)
        .ok_or_else(|| cursor.fail("two options separated by `, or` after a villainous choice"))?;
    let first =
        recognize_villainous_option(cursor, boundary, true, name_links, name_failure, context)?;
    cursor.enter("program.villainous.separator");
    cursor.consume_phrase(&[",", "or"])?;
    let second =
        recognize_villainous_option(cursor, end, false, name_links, name_failure, context)?;
    cursor.enter("program.villainous.complete");
    Ok(VillainousChoiceNode {
        facing,
        options: [first, second],
    })
}

// ---------------------------------------------------------------------------
// Pile separation
// ---------------------------------------------------------------------------

/// `face-down` / `face-up`, written as one hyphenated word or as two.
fn consume_face_word(cursor: &mut OracleTokenCursor<'_>, side: &str) -> MachineResult<()> {
    let joined = format!("face-{side}");
    if is(cursor.peek(), &joined) {
        return cursor.consume(&joined);
    }
    cursor.consume_phrase(&["face", side])
}

/// `two piles` or `a face-down pile and a face-up pile`. Three piles are a
/// different procedure and fail explicitly.
fn recognize_pile_shape(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<PileShape> {
    cursor.enter("program.piles.shape");
    if is(cursor.peek(), "two") {
        cursor.consume_phrase(&["two", "piles"])?;
        return Ok(PileShape::Two);
    }
    cursor.require(
        is(cursor.peek(), "a"),
        "`two piles` or `a face-down pile and a face-up pile` (three piles are not read)",
    )?;
    cursor.consume("a")?;
    consume_face_word(cursor, "down")?;
    cursor.consume_phrase(&["pile", "and", "a"])?;
    consume_face_word(cursor, "up")?;
    cursor.consume("pile")?;
    Ok(PileShape::FaceDownFaceUp)
}

/// `an opponent` or `you`, the actor of a pile step.
fn recognize_pile_actor(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<PileActor> {
    cursor.enter("program.piles.actor");
    if is(cursor.peek(), "an") {
        cursor.consume_phrase(&["an", "opponent"])?;
        return Ok(PileActor::ChosenOpponent);
    }
    cursor.consume("you")?;
    Ok(PileActor::Controller)
}

/// Which pile a consumer names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PileReference {
    /// `that pile`, `the cards in that pile`: the pile an earlier sentence
    /// chose.
    Chosen,
    /// `one pile`, `one of those piles`: the controller picks as it moves.
    OneOfThem,
}

fn recognize_pile_reference(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<PileReference> {
    cursor.enter("program.piles.reference");
    if is(cursor.peek(), "that") {
        cursor.consume_phrase(&["that", "pile"])?;
        return Ok(PileReference::Chosen);
    }
    if is(cursor.peek(), "the") {
        cursor.consume_phrase(&["the", "cards", "in", "that", "pile"])?;
        return Ok(PileReference::Chosen);
    }
    cursor.consume("one")?;
    if is(cursor.peek(), "pile") {
        cursor.consume("pile")?;
    } else {
        cursor.consume_phrase(&["of", "those", "piles"])?;
    }
    Ok(PileReference::OneOfThem)
}

/// `the other [pile]` / `the rest`.
fn recognize_remainder_reference(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("program.piles.remainder");
    cursor.consume("the")?;
    if is(cursor.peek(), "rest") {
        return cursor.consume("rest");
    }
    cursor.consume("other")?;
    if is(cursor.peek(), "pile") {
        cursor.consume("pile")?;
    }
    Ok(())
}

fn recognize_pile_procedure(
    cursor: &mut OracleTokenCursor<'_>,
    spans: &[(usize, usize)],
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<PileProcedureNode> {
    cursor.enter("program.piles.separation");
    let (index, separation) = spans
        .iter()
        .enumerate()
        .find_map(|(index, &(start, end))| {
            pile_separation(cursor, start, end).map(|separation| (index, separation))
        })
        .ok_or_else(|| cursor.fail("a separation of cards into piles"))?;
    let producer;
    let separator;
    match separation {
        PileSeparation::SameSentence { verb } => {
            cursor.require(
                index == 0,
                "the pile separation in the sentence that produces its cards",
            )?;
            // `PRODUCER[,] and separate them into two piles`.
            let producer_end = if is(word_abs(cursor, verb - 2), ",") {
                verb - 2
            } else {
                verb - 1
            };
            let mut tokens = cursor.token_slice(0, usize::MAX).to_vec();
            close_sentence_at(&mut tokens, producer_end);
            let mut view = cursor.with_tokens(&tokens);
            producer = view.bounded(producer_end + 1, |body| {
                recognize_effect_sequence_with_context(body, name_links, name_failure, context)
            })?;
            cursor.advance_to(producer_end)?;
            if is(cursor.peek(), ",") {
                cursor.consume(",")?;
            }
            cursor.enter("program.piles.separation.verb");
            cursor.consume_phrase(&["and", "separate", "them"])?;
            separator = PileActor::Controller;
        }
        PileSeparation::OwnSentence { .. } => {
            cursor.require(
                index == 1,
                "one producing sentence directly before the pile separation (a separation of permanents is not read)",
            )?;
            producer = cursor.bounded(spans[0].1, |body| {
                recognize_effect_sequence_with_context(body, name_links, name_failure, context)
            })?;
            separator = recognize_pile_actor(cursor)?;
            cursor.enter("program.piles.separation.verb");
            cursor.require(
                is(cursor.peek(), "separates") || is(cursor.peek(), "separate"),
                "`separates` after the actor of the separation",
            )?;
            cursor.advance_to(cursor.position() + 1)?;
            cursor.consume_phrase(&["those", "cards"])?;
        }
    }
    cursor.enter("program.piles.separation.into");
    cursor.consume("into")?;
    let shape = recognize_pile_shape(cursor)?;
    cursor.enter("program.piles.separation.end");
    cursor.consume(".")?;
    // `An opponent chooses one of those piles.`
    cursor.enter("program.piles.chooser");
    let explicit_chooser = if is(cursor.peek(), "an") {
        let actor = recognize_pile_actor(cursor)?;
        cursor.consume_phrase(&["chooses", "one", "of"])?;
        // `one of those piles` / `one of the piles`: the two piles just made.
        if is(cursor.peek(), "the") {
            cursor.consume("the")?;
        } else {
            cursor.consume("those")?;
        }
        cursor.consume_phrase(&["piles", "."])?;
        Some(actor)
    } else {
        None
    };
    cursor.enter("program.piles.consumer");
    cursor.consume("put")?;
    let reference = recognize_pile_reference(cursor)?;
    cursor.require(
        (reference == PileReference::Chosen) == explicit_chooser.is_some(),
        "`that pile` after a sentence naming who chooses, or `one pile` when the mover chooses",
    )?;
    let chosen = recognize_card_action_destination(cursor, "put")?;
    cursor.enter("program.piles.consumer.connector");
    cursor.consume("and")?;
    recognize_remainder_reference(cursor)?;
    let remainder = recognize_card_action_destination(cursor, "put")?;
    cursor.enter("program.piles.consumer.end");
    cursor.consume(".")?;
    Ok(PileProcedureNode {
        producer,
        separator,
        shape,
        chooser: explicit_chooser.unwrap_or(PileActor::Controller),
        chosen,
        remainder,
    })
}
