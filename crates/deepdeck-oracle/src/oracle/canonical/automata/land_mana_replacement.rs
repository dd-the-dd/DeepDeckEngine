//! The replacement of what a land produces when it is tapped for mana
//! (CR 106.8, 614.1a):
//!
//! ```text
//! if TAPPING LANDS for [N or more] mana , it produces PRODUCED instead of
//!     any other type [and amount] .
//! TAPPING  := (a player taps | you tap) LANDS | LANDS is tapped
//! PRODUCED := {SYMBOL} | TYPE mana | [one] mana of a color of your choice
//! ```
//!
//! The lands are the shared object query; the produced type reuses the
//! typed mana of the spending grammar. `instead of any other type` keeps
//! the amount (each mana becomes the named type); `and amount` makes the
//! tap produce exactly one mana: a mana symbol names one mana, a mana word
//! needs the explicit `one`. A preposed
//! lifetime belongs to the created-rule parent; the static form is read
//! without one.

use super::super::{MachineResult, OracleTokenCursor};
use super::verb_lexicon::{VerbForm, VerbLemma, lookup_verb};
use super::*;

/// Who taps the land: any player, or the replacement's controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum LandManaTapperNode {
    /// `a player taps` or the passive `is tapped`.
    AnyPlayer,
    /// `you tap`.
    Controller,
}

/// The mana the tapped land produces instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ReplacementManaNode {
    /// `{B}`, `colorless mana`.
    OfType(ManaTypeNode),
    /// `mana of a color of your choice`: the controller of the mana ability
    /// chooses one color for the whole production (CR 106.1a).
    ChosenColor,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct LandManaReplacementNode {
    pub tapper: LandManaTapperNode,
    pub lands: ObjectQueryNode,
    pub produced: ReplacementManaNode,
    /// `instead of any other type and amount`: exactly one mana.
    pub one_mana: bool,
    /// `tapped for N or more mana`: only a production of at least N mana
    /// (N >= 2) is replaced.
    pub minimum_amount: Option<u32>,
}

/// The width of `N or more` at `offset` (a number word or digit of at least
/// two), with its value.
fn minimum_amount_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<(u32, usize)> {
    let value = cursor
        .peek_ahead(offset)
        .and_then(super::super::parse_number_word)
        .and_then(|value| u32::try_from(value).ok())?;
    (value >= 2 && word_at(cursor, offset + 1, "or") && word_at(cursor, offset + 2, "more"))
        .then_some((value, 3))
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

fn tap_form_at(cursor: &OracleTokenCursor<'_>, offset: usize, form: VerbForm) -> bool {
    cursor
        .peek_ahead(offset)
        .and_then(|raw| lookup_verb(raw, &[VerbLemma::Tap]))
        .is_some_and(|(_, forms)| forms.contains(&form))
}

/// `if ... for mana , it produces` before the sentence's period, `offset`
/// tokens ahead. Pure lookahead.
pub(in crate::oracle::canonical) fn land_mana_replacement_starts_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> bool {
    if !word_at(cursor, offset, "if") {
        return false;
    }
    (offset + 1..)
        .take_while(|index| cursor.peek_ahead(*index).is_some_and(|raw| raw != "."))
        .any(|index| {
            let amount = minimum_amount_at(cursor, index + 1).map_or(0, |(_, width)| width);
            word_at(cursor, index, "for")
                && word_at(cursor, index + 1 + amount, "mana")
                && word_at(cursor, index + 2 + amount, ",")
                && word_at(cursor, index + 3 + amount, "it")
                && word_at(cursor, index + 4 + amount, "produces")
        })
}

fn consume_optional_article(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    if word_at(cursor, 0, "a") || word_at(cursor, 0, "an") {
        let article = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&article)?;
    }
    Ok(())
}

fn recognize_lands(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<ObjectQueryNode> {
    cursor.enter("land-mana.lands");
    consume_optional_article(cursor)?;
    let lands = recognize_object_query(cursor)?;
    cursor.enter("land-mana.lands.domain");
    cursor.require(
        lands.denotes_battlefield_permanents(),
        "a land collection on the battlefield",
    )?;
    Ok(lands)
}

fn recognize_tapping(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(LandManaTapperNode, ObjectQueryNode)> {
    cursor.enter("land-mana.tapper");
    if word_at(cursor, 0, "you") && tap_form_at(cursor, 1, VerbForm::Base) {
        cursor.advance_to(cursor.position() + 2)?;
        return Ok((LandManaTapperNode::Controller, recognize_lands(cursor)?));
    }
    if word_at(cursor, 0, "a")
        && word_at(cursor, 1, "player")
        && tap_form_at(cursor, 2, VerbForm::ThirdPersonSingular)
    {
        cursor.advance_to(cursor.position() + 3)?;
        return Ok((LandManaTapperNode::AnyPlayer, recognize_lands(cursor)?));
    }
    let lands = recognize_lands(cursor)?;
    cursor.enter("land-mana.passive");
    cursor.consume("is")?;
    cursor.require(
        tap_form_at(cursor, 0, VerbForm::PastParticiple),
        "`is tapped` after the lands",
    )?;
    cursor.advance_to(cursor.position() + 1)?;
    Ok((LandManaTapperNode::AnyPlayer, lands))
}

/// Whether the event is followed by `it produces twice|N times as much`,
/// `offset` tokens into the sentence's production. Pure lookahead.
fn production_factor_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<(u32, usize)> {
    if word_at(cursor, offset, "twice") {
        return Some((2, 1));
    }
    let factor = cursor
        .peek_ahead(offset)
        .and_then(super::super::parse_number_word)
        .and_then(|value| u32::try_from(value).ok())?;
    (factor >= 2 && word_at(cursor, offset + 1, "times")).then_some((factor, 2))
}

/// Reads `if you tap a permanent for mana, it produces twice|N times as
/// much of that mana instead.` (CR 106.12b, 614.1a): the factor by which
/// every mana ability of the controller that taps its permanent multiplies
/// its production. `None` when the produced mana is not a multiple. The
/// runtime multiplies whatever permanent was tapped, so a narrower
/// collection fails explicitly.
pub(in crate::oracle::canonical) fn try_recognize_mana_multiplication(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<u32>> {
    let multiplied = (0..)
        .take_while(|index| cursor.peek_ahead(*index).is_some_and(|raw| raw != "."))
        .any(|index| {
            word_at(cursor, index, "produces") && production_factor_at(cursor, index + 1).is_some()
        });
    if !multiplied {
        return Ok(None);
    }
    cursor.enter("mana-multiplication.envelope");
    cursor.consume("if")?;
    let (tapper, permanents) = recognize_tapping(cursor)?;
    cursor.enter("mana-multiplication.permanents");
    cursor.require(
        tapper == LandManaTapperNode::Controller
            && permanents.predicate == ObjectPredicate::ObjectKind(ObjectKind::Permanent)
            && permanents.controller.is_none()
            && !permanents.exclude_source,
        "`you tap a permanent`",
    )?;
    cursor.enter("mana-multiplication.event");
    cursor.consume_phrase(&["for", "mana", ",", "it", "produces"])?;
    cursor.enter("mana-multiplication.factor");
    let factor = production_factor_at(cursor, 0);
    let (factor, width) = cursor.require_value(factor, "`twice` or `N times`")?;
    cursor.advance_to(cursor.position() + width)?;
    cursor.consume_phrase(&["as", "much", "of", "that", "mana", "instead"])?;
    cursor.enter("mana-multiplication.terminator");
    cursor.consume(".")?;
    Ok(Some(factor))
}

/// `{B}` | `TYPE mana` | `mana of a color of your choice`, after an
/// optional `one`. The count is `None` for a mana symbol, which names one
/// mana by itself.
fn recognize_produced(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(ReplacementManaNode, Option<bool>)> {
    cursor.enter("land-mana.produced");
    let one = word_at(cursor, 0, "one");
    if one {
        cursor.consume("one")?;
    }
    if let Some(mana_type) = cursor.peek().and_then(ManaTypeNode::from_symbol) {
        cursor.require(!one, "a mana symbol without a preceding `one`")?;
        cursor.consume_type("manaSymbol")?;
        return Ok((ReplacementManaNode::OfType(mana_type), None));
    }
    if word_at(cursor, 0, "mana") {
        cursor.consume_phrase(&["mana", "of", "a", "color", "of", "your", "choice"])?;
        return Ok((ReplacementManaNode::ChosenColor, Some(one)));
    }
    let mana_type = recognize_typed_mana(cursor)?;
    Ok((ReplacementManaNode::OfType(mana_type), Some(one)))
}

/// Reads the replacement sentence through its period.
pub(in crate::oracle::canonical) fn recognize_land_mana_replacement(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<LandManaReplacementNode> {
    cursor.enter("land-mana.envelope");
    cursor.consume("if")?;
    let (tapper, lands) = recognize_tapping(cursor)?;
    cursor.enter("land-mana.event");
    cursor.consume("for")?;
    let minimum_amount = minimum_amount_at(cursor, 0);
    if let Some((_, width)) = minimum_amount {
        cursor.enter("land-mana.event.minimum-amount");
        cursor.advance_to(cursor.position() + width)?;
    }
    cursor.consume_phrase(&["mana", ",", "it", "produces"])?;
    let (produced, one) = recognize_produced(cursor)?;
    cursor.enter("land-mana.instead");
    cursor.consume_phrase(&["instead", "of", "any", "other", "type"])?;
    let one_mana = word_at(cursor, 0, "and");
    if one_mana {
        cursor.consume_phrase(&["and", "amount"])?;
    }
    cursor.enter("land-mana.amount");
    cursor.require(
        one.is_none_or(|one| one == one_mana),
        "`one` mana exactly when the amount is replaced (`and amount`)",
    )?;
    cursor.enter("land-mana.terminator");
    cursor.consume(".")?;
    Ok(LandManaReplacementNode {
        tapper,
        lands,
        produced,
        one_mana,
        minimum_amount: minimum_amount.map(|(value, _)| value),
    })
}
