//! Attractions (CR 701.51, 701.52, 702.159, 718) read through the shared
//! effect and container grammar:
//!
//! ```text
//! VisitAbility := "Visit" "—" ContainerBody                       CR 702.159a
//! PrizeAbility := "Prize" "—" ContainerBody                       CR 702.159b
//! Open         := "open" ("an" "Attraction" | N "Attractions")    CR 701.51a
//! RollToVisit  := "roll" "to" "visit" "your" "Attractions"        CR 701.52a
//! ClaimPrize   := "claim" "the" "prize" ["!" at the ability end]  CR 702.159b
//! ```
//!
//! The labels are structural only on an Attraction face
//! (`card_structure::attraction_face`); the word `Visit` elsewhere keeps its
//! ordinary reading. The open reminder restates CR 701.51a and is owned by
//! the action it restates.
use crate::oracle::model::RecognizedEntity;
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

use super::super::{MachineResult, OracleTokenCursor, parse_number_word};
use super::*;

/// The labeled paragraphs of an Attraction (CR 702.159).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum AttractionLabel {
    /// `Visit — EFFECT` (CR 702.159a): a triggered ability of the
    /// Attraction, triggered when its controller rolls to visit with a
    /// result equal to one of its lit numbers.
    Visit,
    /// `Prize — EFFECT` (CR 702.159b): the actions performed when the
    /// Attraction's visit ability instructs its controller to claim the
    /// prize; part of that visit ability, never an ability of its own.
    Prize,
}

/// The label a token stream opens with: one label word, then the em dash.
pub(in crate::oracle::canonical) fn attraction_label(
    tokens: &[RecognizedEntity],
) -> Option<AttractionLabel> {
    let dash = tokens.get(1)?;
    if dash.raw != "\u{2014}" {
        return None;
    }
    match tokens.first()?.raw.as_str() {
        "Visit" => Some(AttractionLabel::Visit),
        "Prize" => Some(AttractionLabel::Prize),
        _ => None,
    }
}

#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) struct AttractionLabeledNode {
    pub label: AttractionLabel,
    /// The paragraph's body: the shared container body, read exactly like
    /// a triggered ability's body (CR 702.159a).
    pub body: TriggerBodyNode,
}

/// Recognizes `Visit — BODY` or `Prize — BODY`; the body must consume the
/// whole ability.
pub(in crate::oracle::canonical) fn recognize_attraction_labeled_ability(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<AttractionLabeledNode> {
    cursor.enter("attraction.label");
    let label = attraction_label(cursor.token_slice(cursor.position(), usize::MAX))
        .ok_or_else(|| cursor.fail("`Visit` or `Prize` followed by an em dash (CR 702.159)"))?;
    cursor.consume(match label {
        AttractionLabel::Visit => "visit",
        AttractionLabel::Prize => "prize",
    })?;
    cursor.enter("attraction.label-dash");
    cursor.consume("\u{2014}")?;
    cursor.enter("attraction.body");
    let source = EffectRecognitionContext::for_source(LocalObjectReference::SourceSelf);
    let program_context = triggered_body_context(source.clone(), None);
    let modal_context = triggered_modal_body_context(source, &program_context);
    let body = recognize_container_body(
        cursor,
        name_links,
        name_failure,
        &program_context,
        &modal_context,
    )?;
    cursor.enter("attraction.complete");
    cursor.finish()?;
    Ok(AttractionLabeledNode { label, body })
}

/// The Attraction keyword actions (`ControllerKeywordAction::Attraction`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum AttractionKeywordAction {
    /// `open an Attraction` / `open N Attractions` (CR 701.51a): the top N
    /// cards of the acting player's Attraction deck enter the battlefield;
    /// the count is the quantity.
    Open,
    /// `roll to visit your Attractions` (CR 701.52a).
    RollToVisit,
    /// `claim the prize` (CR 702.159b): the source Attraction's Prize
    /// actions, performed as part of the resolving visit ability.
    ClaimPrize,
}

impl AttractionKeywordAction {
    /// The lexical row of an imperative verb. `roll to visit` shares the
    /// `roll` lemma with a die roll; the die-roll frame hands it over when
    /// [`roll_to_visit_follows`] holds.
    pub(super) fn from_imperative_verb(raw: &str) -> Option<Self> {
        if raw.eq_ignore_ascii_case("open") {
            Some(Self::Open)
        } else if raw.eq_ignore_ascii_case("claim") {
            Some(Self::ClaimPrize)
        } else {
            None
        }
    }
}

/// After a consumed `roll`: the `to visit` frame of CR 701.52a.
pub(in crate::oracle::canonical) fn roll_to_visit_follows(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("to"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("visit"))
}

/// The argument frame after the consumed verb of one Attraction action.
pub(in crate::oracle::canonical) fn recognize_attraction_action_arguments(
    cursor: &mut OracleTokenCursor<'_>,
    action: AttractionKeywordAction,
) -> MachineResult<ControllerKeywordActionNode> {
    let quantity = match action {
        AttractionKeywordAction::Open => {
            cursor.enter("effect.attraction.open.count");
            let raw = cursor
                .peek()
                .ok_or_else(|| cursor.fail("`an Attraction` or `N Attractions`"))?
                .to_owned();
            let count = if raw.eq_ignore_ascii_case("an") || raw.eq_ignore_ascii_case("a") {
                1
            } else {
                parse_number_word(&raw)
                    .filter(|count| *count > 1)
                    .ok_or_else(|| cursor.fail("`an Attraction` or `N Attractions`"))?
            };
            cursor.consume(&raw)?;
            cursor.enter("effect.attraction.open.noun");
            cursor.consume(if count == 1 {
                "attraction"
            } else {
                "attractions"
            })?;
            Some(NumericExpression::Atom(NumericAtom::Integer(count)))
        }
        AttractionKeywordAction::RollToVisit => {
            cursor.enter("effect.attraction.roll-to-visit");
            cursor.consume_phrase(&["to", "visit", "your", "attractions"])?;
            None
        }
        AttractionKeywordAction::ClaimPrize => {
            cursor.enter("effect.attraction.claim-prize");
            cursor.consume_phrase(&["the", "prize"])?;
            // `claim the prize!` closes its ability with an exclamation
            // mark instead of a period; inside a paragraph the mark has no
            // sentence grammar here and stays unread.
            if cursor.peek() == Some("!") && cursor.peek_ahead(1).is_none() {
                cursor.consume("!")?;
            }
            None
        }
    };
    Ok(ControllerKeywordActionNode {
        action: ControllerKeywordAction::Attraction(action),
        quantity,
        times: None,
    })
}

/// `(Put the top card of your Attraction deck onto the battlefield.)` /
/// `(Put the top N cards of ...)`: the definition of opening (CR 701.51a),
/// restating the opened count.
pub(in crate::oracle::canonical) fn recognize_open_attraction_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    quantity: Option<&NumericExpression>,
) -> MachineResult<()> {
    let count = match quantity {
        Some(NumericExpression::Atom(NumericAtom::Integer(count))) => *count,
        _ => return Err(cursor.fail("an opened Attraction count")),
    };
    cursor.enter("reminder.attraction.open.open");
    cursor.consume("(")?;
    cursor.enter("reminder.attraction.open.cards");
    cursor.consume_phrase(&["put", "the", "top"])?;
    if count == 1 {
        cursor.consume("card")?;
    } else {
        let raw = cursor
            .peek()
            .ok_or_else(|| cursor.fail("the opened Attraction count"))?
            .to_owned();
        cursor.require(
            parse_number_word(&raw) == Some(count),
            "the opened Attraction count restated",
        )?;
        cursor.consume(&raw)?;
        cursor.consume("cards")?;
    }
    cursor.enter("reminder.attraction.open.deck");
    cursor.consume_phrase(&[
        "of",
        "your",
        "attraction",
        "deck",
        "onto",
        "the",
        "battlefield",
        ".",
    ])?;
    cursor.enter("reminder.attraction.open.close");
    cursor.consume(")")
}
