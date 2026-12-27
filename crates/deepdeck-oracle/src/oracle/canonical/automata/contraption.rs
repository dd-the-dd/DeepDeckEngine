//! Contraptions (Unstable; CR 701.45a names the keyword action and leaves
//! its rules to the Unstable release notes) read through the shared effect,
//! numeric and player-event grammar:
//!
//! ```text
//! Assemble      := "assemble" ContraptionCount                     (imperative)
//!                | PERMANENT "assembles" ContraptionCount          (permanent subject)
//! ContraptionCount := ("a" | "an") "Contraption" [CountMultiplier]
//!                   | N "Contraptions"                              (shared numeric)
//!                   | "a" "number" "of" "Contraptions" "equal" "to" AMOUNT
//! CountMultiplier  := "for" "each" COUNTABLE                        (shared count)
//! AssembleReminder := "(" ["To" "assemble" "a" "Contraption" ","]
//!                     "put the top card of your Contraption deck face up
//!                      onto one of your sprockets" "." ["Then repeat this process" "."] ")"
//! CrankEvent    := Actor "crank(s)" ("this" "Contraption" | PermanentEventObject)
//! AssembleEvent := Actor "assemble(s)" ("a" | "an") "Contraption"
//! ```
//!
//! The verbs are lexicon rows (`VerbLemma::Assemble`, `VerbLemma::Crank`).
//! The assembled count is the shared numeric expression; the cranked object
//! is the shared permanent event object, restricted to the Contraption
//! subtype (CR 205.3g): only a Contraption is assigned to a sprocket, so a
//! crank of any other object is a typed domain failure, never widened.
//!
//! Rules modelled by the runtime (`engine/contraptions`): each player has a
//! Contraption deck of their own and three sprockets; at the beginning of
//! their precombat main phase their CRANK! counter moves to the next sprocket
//! (1 -> 2 -> 3 -> 1) and they crank any number of the Contraptions they
//! control assigned to it. Assembling puts the top card of the assembling
//! player's Contraption deck onto the battlefield face up, assigned to one of
//! their sprockets.
use super::super::{MachineResult, OracleTokenCursor};
use super::*;

/// The Contraption subtype (CR 205.3g), as the shared object predicate
/// names it.
pub(in crate::oracle::canonical) const CONTRAPTION_SUBTYPE: &str = "Contraption";

/// The Contraption keyword actions (`ControllerKeywordAction::Contraption`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ContraptionKeywordAction {
    /// `assemble a Contraption` / `assemble N Contraptions`: the count is
    /// the quantity.
    Assemble,
}

impl ContraptionKeywordAction {
    /// The lexical row of an imperative verb.
    pub(super) fn from_imperative_verb(raw: &str) -> Option<Self> {
        is_verb_form(raw, VerbLemma::Assemble, VerbForm::Base).then_some(Self::Assemble)
    }
}

fn word(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

/// Whether a composed object predicate guarantees the Contraption subtype:
/// the subtype atom itself, an intersection with it, or a union whose every
/// branch guarantees it.
pub(in crate::oracle::canonical) fn predicate_guarantees_contraption(
    predicate: &ObjectPredicate,
) -> bool {
    match predicate {
        ObjectPredicate::Subtype(subtype) => subtype.eq_ignore_ascii_case(CONTRAPTION_SUBTYPE),
        ObjectPredicate::Intersection(children) => {
            children.iter().any(predicate_guarantees_contraption)
        }
        ObjectPredicate::Union(children) => {
            !children.is_empty() && children.iter().all(predicate_guarantees_contraption)
        }
        _ => false,
    }
}

/// The assembled count after `assemble(s)`:
///
/// - `a Contraption` / `an Contraption` (one), optionally scaled by a shared
///   `for each COUNTABLE` multiplier (`a Contraption for each Contraption
///   you control`);
/// - `N Contraptions` with N the shared numeric expression (`two`, `X`, `X
///   plus one`);
/// - `a number of Contraptions equal to AMOUNT` with the shared `equal to`
///   amount (`the difference between those results`, `the result`).
///
/// A negative literal or a singular noun after a count other than one fails.
pub(in crate::oracle::canonical) fn recognize_contraption_count(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    cursor.enter("effect.contraption.count");
    if word(cursor, 0, "a") && word(cursor, 1, "number") && word(cursor, 2, "of") {
        cursor.consume_phrase(&["a", "number", "of"])?;
        cursor.enter("effect.contraption.count.noun");
        cursor.consume("contraptions")?;
        cursor.enter("effect.contraption.count.equal-to");
        cursor.consume_phrase(&["equal", "to"])?;
        return recognize_equal_to_amount_expression(cursor, None);
    }
    if word(cursor, 0, "a") || word(cursor, 0, "an") {
        let article = cursor.peek().unwrap_or("a").to_owned();
        cursor.consume(&article)?;
        // Only a Contraption is assembled: another noun is a typed failure.
        cursor.enter("effect.contraption.count.noun");
        cursor.consume("contraption")?;
        let one = NumericExpression::from(1);
        if !count_multiplier_starts(cursor) {
            return Ok(one);
        }
        cursor.enter("effect.contraption.count.multiplier");
        let count = recognize_action_count_multiplier(cursor)?;
        return scale_by_for_each_count(&one, count)
            .ok_or_else(|| cursor.fail("a count multiplier of one assembled Contraption"));
    }
    let count = recognize_numeric_expression(cursor, None)?;
    cursor.require(
        !matches!(
            &count,
            NumericExpression::Atom(NumericAtom::Integer(value)) if *value < 0
        ),
        "a nonnegative number of assembled Contraptions",
    )?;
    cursor.enter("effect.contraption.count.noun");
    let singular = matches!(&count, NumericExpression::Atom(NumericAtom::Integer(1)));
    cursor.consume(if singular {
        "contraption"
    } else {
        "contraptions"
    })?;
    Ok(count)
}

/// The argument frame after the consumed verb of one Contraption action.
pub(in crate::oracle::canonical) fn recognize_contraption_action_arguments(
    cursor: &mut OracleTokenCursor<'_>,
    action: ContraptionKeywordAction,
) -> MachineResult<ControllerKeywordActionNode> {
    let quantity = match action {
        ContraptionKeywordAction::Assemble => recognize_contraption_count(cursor)?,
    };
    Ok(ControllerKeywordActionNode {
        action: ControllerKeywordAction::Contraption(action),
        quantity: Some(quantity),
        times: None,
    })
}

/// The definition of assembling restated after the action:
///
/// - `(Put the top card of your Contraption deck face up onto one of your
///   sprockets.)`: one assembled Contraption;
/// - `(Put the top card ... sprockets. Then repeat this process.)`: two;
/// - `(To assemble a Contraption, put the top card ... sprockets.)`: the
///   general definition, any count.
pub(in crate::oracle::canonical) fn recognize_assemble_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    quantity: Option<&NumericExpression>,
) -> MachineResult<()> {
    let literal = match quantity {
        Some(NumericExpression::Atom(NumericAtom::Integer(count))) => Some(*count),
        Some(_) => None,
        None => return Err(cursor.fail("an assembled Contraption count")),
    };
    cursor.enter("reminder.contraption.assemble.open");
    cursor.consume("(")?;
    let general = word(cursor, 0, "to");
    if general {
        cursor.enter("reminder.contraption.assemble.definition");
        cursor.consume_phrase(&["to", "assemble", "a", "contraption", ","])?;
    }
    cursor.enter("reminder.contraption.assemble.card");
    cursor.consume_phrase(&[
        "put",
        "the",
        "top",
        "card",
        "of",
        "your",
        "contraption",
        "deck",
        "face",
        "up",
        "onto",
        "one",
        "of",
        "your",
        "sprockets",
        ".",
    ])?;
    if !general {
        if word(cursor, 0, "then") {
            cursor.enter("reminder.contraption.assemble.repeat");
            cursor.require(
                literal == Some(2),
                "two assembled Contraptions restated by `Then repeat this process`",
            )?;
            cursor.consume_phrase(&["then", "repeat", "this", "process", "."])?;
        } else {
            cursor.enter("reminder.contraption.assemble.single");
            cursor.require(
                literal == Some(1),
                "one assembled Contraption restated by the single-card reminder",
            )?;
        }
    }
    cursor.enter("reminder.contraption.assemble.close");
    cursor.consume(")")
}

/// `crank(s) OBJECT` and `assemble(s) a Contraption`: the player events of
/// the Contraption sub-game, in the actor's agreement. `None` (nothing
/// consumed) when neither lemma is at the cursor; once the verb is read, an
/// unsupported complement fails explicitly.
///
/// The cranked object is `this Contraption` (the ability's own source) or
/// the shared permanent event object (`a Contraption`, `another
/// Contraption`); either must name a Contraption.
pub(in crate::oracle::canonical) fn recognize_contraption_event_verb(
    cursor: &mut OracleTokenCursor<'_>,
    agreement: VerbAgreement,
) -> MachineResult<Option<(PlayerEventAction, Option<PlayerEventCardObject>)>> {
    let at = |cursor: &OracleTokenCursor<'_>, lemma: VerbLemma| {
        cursor
            .peek()
            .is_some_and(|raw| is_verb_form(raw, lemma, agreement.form()))
    };
    if at(cursor, VerbLemma::Crank) {
        cursor.enter("event.player.crank");
        let verb = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&verb)?;
        let object = recognize_cranked_object(cursor)?;
        return Ok(Some((PlayerEventAction::CrankContraption, Some(object))));
    }
    if at(cursor, VerbLemma::Assemble) {
        cursor.enter("event.player.assemble");
        let verb = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&verb)?;
        cursor.enter("event.player.assemble.object");
        let article = if word(cursor, 0, "an") { "an" } else { "a" };
        cursor.consume_phrase(&[article, "contraption"])?;
        return Ok(Some((PlayerEventAction::AssembleContraption, None)));
    }
    Ok(None)
}

/// The Contraption a player cranks: `this Contraption`, or one permanent
/// read by the shared permanent event object whose predicate guarantees the
/// Contraption subtype.
fn recognize_cranked_object(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<PlayerEventCardObject> {
    let contraption = || ObjectQueryNode {
        predicate: ObjectPredicate::Subtype(CONTRAPTION_SUBTYPE.to_string()),
        controller: None,
        exclude_source: false,
    };
    if word(cursor, 0, "this") {
        cursor.enter("event.player.crank.source-domain");
        cursor.require(
            word(cursor, 1, "contraption"),
            "`this Contraption`: only a Contraption is assigned to a sprocket and cranked",
        )?;
        cursor.consume_phrase(&["this", "contraption"])?;
        return Ok(PlayerEventCardObject {
            zone: None,
            query: contraption(),
            exclude_source: false,
            selection: PlayerEventCardSelection::Source,
            cause: None,
        });
    }
    let (query, exclude_source) = recognize_permanent_event_object(
        cursor,
        "event.player.crank.object-head",
        "event.player.crank.object-domain",
        "event.player.crank.object-controller",
    )?;
    cursor.enter("event.player.crank.contraption-domain");
    cursor.require(
        predicate_guarantees_contraption(&query.predicate),
        "a Contraption: only a Contraption is assigned to a sprocket and cranked",
    )?;
    Ok(PlayerEventCardObject {
        zone: None,
        query,
        exclude_source,
        selection: PlayerEventCardSelection::One,
        cause: None,
    })
}
