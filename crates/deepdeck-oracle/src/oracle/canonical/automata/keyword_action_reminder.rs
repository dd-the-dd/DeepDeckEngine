//! Typed reminders of keyword actions a program performs (CR 701): each one
//! restates its action's definition and is validated against the action's
//! own operand or quantity, never skipped as text (CR 207.2).
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    LocalObjectReference, NumericAtom, NumericExpression, PermanentOperandNode,
    recognize_numeric_expression,
};

/// `(Create a Clue token. It's an artifact with "{2}, Sacrifice this token:
/// Draw a card.")` (CR 701.16a, 111.10f). Owns both parentheses.
pub(in crate::oracle::canonical) fn recognize_investigate_reminder(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<()> {
    cursor.enter("reminder.investigate.open");
    cursor.consume("(")?;
    cursor.enter("reminder.investigate.create");
    super::consume_lemma(cursor, super::VerbLemma::Create, super::VerbAgreement::Base)?;
    cursor.enter("reminder.investigate.quantity");
    cursor.consume("a")?;
    cursor.enter("reminder.investigate.token-name");
    cursor.consume_phrase(&["clue", "token", "."])?;
    cursor.enter("reminder.investigate.token-definition");
    cursor.consume_phrase(&["it's", "an", "artifact", "with", "\""])?;
    cursor.enter("reminder.investigate.activation-cost");
    cursor.consume_phrase(&["{2}", ","])?;
    super::consume_lemma(
        cursor,
        super::VerbLemma::Sacrifice,
        super::VerbAgreement::Base,
    )?;
    cursor.consume_phrase(&["this", "token", ":"])?;
    cursor.enter("reminder.investigate.activation-effect");
    cursor.consume_phrase(&["draw", "a", "card", ".", "\""])?;
    cursor.enter("reminder.investigate.close");
    cursor.consume(")")
}

/// `(Exile cards from the top of your library until you exile a nonland card
/// with mana value N or less. Cast it without paying its mana cost or put it
/// into your hand. Put the rest on the bottom in a random order.)`
/// (CR 701.57a), with N equal to the action's literal quantity.
pub(in crate::oracle::canonical) fn recognize_discover_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    quantity: Option<&NumericExpression>,
) -> MachineResult<()> {
    cursor.enter("reminder.discover.quantity-source");
    let Some(quantity @ NumericExpression::Atom(NumericAtom::Integer(_))) = quantity else {
        return Err(cursor.fail("a literal discover quantity for reminder validation"));
    };
    cursor.enter("reminder.discover.open");
    cursor.consume("(")?;
    cursor.enter("reminder.discover.exile-until");
    cursor.consume_phrase(&[
        "exile", "cards", "from", "the", "top", "of", "your", "library", "until", "you", "exile",
        "a", "nonland", "card", "with", "mana", "value",
    ])?;
    cursor.enter("reminder.discover.quantity-match");
    let restated = recognize_numeric_expression(cursor, None)?;
    cursor.require(
        restated == *quantity,
        "the same literal quantity as the discover action",
    )?;
    cursor.enter("reminder.discover.cast-or-hand");
    cursor.consume_phrase(&[
        "or", "less", ".", "cast", "it", "without", "paying", "its", "mana", "cost", "or", "put",
        "it", "into", "your", "hand", ".",
    ])?;
    cursor.enter("reminder.discover.rest");
    cursor.consume_phrase(&[
        "put", "the", "rest", "on", "the", "bottom", "in", "a", "random", "order", ".",
    ])?;
    cursor.enter("reminder.discover.close");
    cursor.consume(")")
}

/// The object a permanent keyword action's reminder names: the source as
/// `this creature`, a target or bound object as `that creature`. A
/// collection has no singular reminder object (CR 701.44d, 701.50c).
fn reminder_object_phrase(operand: &PermanentOperandNode) -> Option<[&'static str; 2]> {
    match operand {
        PermanentOperandNode::Reference(LocalObjectReference::SourceSelf) => {
            Some(["this", "creature"])
        }
        // The granting permanent is restated by its name, not `this`.
        PermanentOperandNode::Reference(LocalObjectReference::GrantingSource) => None,
        PermanentOperandNode::Targets(_) | PermanentOperandNode::BoundReference(_) => {
            Some(["that", "creature"])
        }
        // A collection, or an object chosen on resolution, has no singular
        // reminder object this reader restates.
        PermanentOperandNode::Collection { .. }
        | PermanentOperandNode::Chosen(_)
        | PermanentOperandNode::RestatedResult { .. }
        | PermanentOperandNode::CopiedCardTarget(_)
        | PermanentOperandNode::CopiedCostPaidObject(_) => None,
    }
}

/// `(Reveal the top card of your library. Put that card into your hand if
/// it's a land. Otherwise, put a +1/+1 counter on OBJECT, then put the card
/// back or put it into your graveyard.)` (CR 701.44a).
pub(in crate::oracle::canonical) fn recognize_explore_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    operand: &PermanentOperandNode,
) -> MachineResult<()> {
    cursor.enter("reminder.explore.object");
    let object = reminder_object_phrase(operand)
        .ok_or_else(|| cursor.fail("one exploring creature named by the reminder"))?;
    cursor.enter("reminder.explore.open");
    cursor.consume("(")?;
    cursor.enter("reminder.explore.reveal");
    cursor.consume_phrase(&[
        "reveal", "the", "top", "card", "of", "your", "library", ".", "put", "that", "card",
        "into", "your", "hand", "if", "it's", "a", "land", ".",
    ])?;
    cursor.enter("reminder.explore.counter");
    cursor.consume_phrase(&["otherwise", ",", "put", "a", "+1/+1", "counter", "on"])?;
    cursor.consume_phrase(&object)?;
    cursor.enter("reminder.explore.revealed-card");
    cursor.consume_phrase(&[
        ",",
        "then",
        "put",
        "the",
        "card",
        "back",
        "or",
        "put",
        "it",
        "into",
        "your",
        "graveyard",
        ".",
    ])?;
    cursor.enter("reminder.explore.close");
    cursor.consume(")")
}

/// `(Draw a card, then discard a card. If you discarded a nonland card, put a
/// +1/+1 counter on OBJECT.)` (CR 701.50a), for the unparameterized action.
pub(in crate::oracle::canonical) fn recognize_connive_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    operand: &PermanentOperandNode,
    quantity: Option<&NumericExpression>,
) -> MachineResult<()> {
    cursor.enter("reminder.connive.object");
    let object = reminder_object_phrase(operand)
        .filter(|_| quantity.is_none())
        .ok_or_else(|| cursor.fail("one creature conniving once, named by the reminder"))?;
    cursor.enter("reminder.connive.open");
    cursor.consume("(")?;
    cursor.enter("reminder.connive.loot");
    cursor.consume_phrase(&[
        "draw", "a", "card", ",", "then", "discard", "a", "card", ".",
    ])?;
    cursor.enter("reminder.connive.counter");
    cursor.consume_phrase(&[
        "if",
        "you",
        "discarded",
        "a",
        "nonland",
        "card",
        ",",
        "put",
        "a",
        "+1/+1",
        "counter",
        "on",
    ])?;
    cursor.consume_phrase(&object)?;
    cursor.consume(".")?;
    cursor.enter("reminder.connive.close");
    cursor.consume(")")
}

/// `a COUNTER counter` | `N COUNTER counters` restated by a reminder: the
/// count must equal the action's literal quantity (CR 207.2: the reminder
/// adds nothing, so a different number is not this action's reminder).
fn recognize_restated_counters(
    cursor: &mut OracleTokenCursor<'_>,
    quantity: Option<&NumericExpression>,
    counter: &str,
) -> MachineResult<()> {
    cursor.enter("reminder.counters.quantity");
    let Some(NumericExpression::Atom(NumericAtom::Integer(count))) = quantity else {
        return Err(cursor.fail("a literal keyword-action quantity for reminder validation"));
    };
    if *count == 1 {
        return cursor.consume_phrase(&["a", counter, "counter"]);
    }
    let restated = recognize_numeric_expression(cursor, None)?;
    cursor.require(
        restated == NumericExpression::Atom(NumericAtom::Integer(*count)),
        "the same literal quantity as the keyword action",
    )?;
    cursor.consume_phrase(&[counter, "counters"])
}

/// `(If OBJECT has no +1/+1 counters on it, put N +1/+1 counters on it.)`
/// (CR 701.46a), with N the adapt quantity.
pub(in crate::oracle::canonical) fn recognize_adapt_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    operand: &PermanentOperandNode,
    quantity: Option<&NumericExpression>,
) -> MachineResult<()> {
    cursor.enter("reminder.adapt.object");
    let object = reminder_object_phrase(operand)
        .ok_or_else(|| cursor.fail("one adapting creature named by the reminder"))?;
    cursor.enter("reminder.adapt.open");
    cursor.consume("(")?;
    cursor.enter("reminder.adapt.condition");
    cursor.consume("if")?;
    cursor.consume_phrase(&object)?;
    cursor.consume_phrase(&["has", "no", "+1/+1", "counters", "on", "it", ",", "put"])?;
    recognize_restated_counters(cursor, quantity, "+1/+1")?;
    cursor.enter("reminder.adapt.recipient");
    cursor.consume_phrase(&["on", "it", "."])?;
    cursor.enter("reminder.adapt.close");
    cursor.consume(")")
}

/// `(If OBJECT isn't monstrous, put N +1/+1 counters on it and it becomes
/// monstrous.)` (CR 701.37a), with N the monstrosity quantity.
pub(in crate::oracle::canonical) fn recognize_monstrosity_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    operand: &PermanentOperandNode,
    quantity: Option<&NumericExpression>,
) -> MachineResult<()> {
    cursor.enter("reminder.monstrosity.object");
    let object = reminder_object_phrase(operand)
        .ok_or_else(|| cursor.fail("one creature becoming monstrous named by the reminder"))?;
    cursor.enter("reminder.monstrosity.open");
    cursor.consume("(")?;
    cursor.enter("reminder.monstrosity.condition");
    cursor.consume("if")?;
    cursor.consume_phrase(&object)?;
    cursor.consume_phrase(&["isn't", "monstrous", ",", "put"])?;
    recognize_restated_counters(cursor, quantity, "+1/+1")?;
    cursor.enter("reminder.monstrosity.designation");
    cursor.consume_phrase(&["on", "it", "and", "it", "becomes", "monstrous", "."])?;
    cursor.enter("reminder.monstrosity.close");
    cursor.consume(")")
}

/// `(Create an Incubator token with N +1/+1 counters on it and "{2}:
/// Transform this token." It transforms into a 0/0 Phyrexian artifact
/// creature.)` (CR 701.53a), with N the incubate quantity.
pub(in crate::oracle::canonical) fn recognize_incubate_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    quantity: Option<&NumericExpression>,
) -> MachineResult<()> {
    cursor.enter("reminder.incubate.open");
    cursor.consume("(")?;
    cursor.enter("reminder.incubate.token");
    cursor.consume_phrase(&["create", "an", "incubator", "token", "with"])?;
    recognize_restated_counters(cursor, quantity, "+1/+1")?;
    cursor.enter("reminder.incubate.ability");
    cursor.consume_phrase(&[
        "on",
        "it",
        "and",
        "\"",
        "{2}",
        ":",
        "transform",
        "this",
        "token",
        ".",
        "\"",
    ])?;
    cursor.enter("reminder.incubate.back-face");
    cursor.consume_phrase(&[
        "it",
        "transforms",
        "into",
        "a",
        "0/0",
        "phyrexian",
        "artifact",
        "creature",
        ".",
    ])?;
    cursor.enter("reminder.incubate.close");
    cursor.consume(")")
}

/// A keyword action whose reminder restates its fixed definition, with no
/// operand or quantity to validate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum FixedKeywordActionReminder {
    /// CR 701.34a.
    Proliferate,
    /// CR 723.1.
    EndTurn,
    /// CR 701.40a, one manifested card.
    Manifest,
    /// CR 701.17a, in the acting player's second person.
    Mill,
    /// CR 702.188 (prepare): only a creature with a prepare spell becomes
    /// prepared.
    BecomePrepared,
    /// CR 509.1h: an attacking creature that can't be blocked still becomes
    /// blocked.
    BecomeBlocked,
    /// CR 724.4-724.5: what controlling a player means.
    ControlPlayer,
}

impl FixedKeywordActionReminder {
    fn state(self) -> &'static str {
        match self {
            Self::Proliferate => "reminder.proliferate.definition",
            Self::EndTurn => "reminder.end-turn.definition",
            Self::Manifest => "reminder.manifest.definition",
            Self::Mill => "reminder.mill.definition",
            Self::BecomePrepared => "reminder.prepared.definition",
            Self::BecomeBlocked => "reminder.blocked.definition",
            Self::ControlPlayer => "reminder.player-control.definition",
        }
    }

    fn phrase(self) -> &'static [&'static str] {
        match self {
            Self::Proliferate => &[
                "choose",
                "any",
                "number",
                "of",
                "permanents",
                "and/or",
                "players",
                ",",
                "then",
                "give",
                "each",
                "another",
                "counter",
                "of",
                "each",
                "kind",
                "already",
                "there",
                ".",
            ],
            Self::EndTurn => &[
                "exile",
                "all",
                "spells",
                "and",
                "abilities",
                "from",
                "the",
                "stack",
                ".",
                "discard",
                "down",
                "to",
                "your",
                "maximum",
                "hand",
                "size",
                ".",
                "damage",
                "wears",
                "off",
                ",",
                "and",
                "\"",
                "this",
                "turn",
                "\"",
                "and",
                "\"",
                "until",
                "end",
                "of",
                "turn",
                "\"",
                "effects",
                "end",
                ".",
            ],
            Self::Manifest => &[
                "to",
                "manifest",
                "a",
                "card",
                ",",
                "put",
                "it",
                "onto",
                "the",
                "battlefield",
                "face",
                "down",
                "as",
                "a",
                "2/2",
                "creature",
                ".",
                "turn",
                "it",
                "face",
                "up",
                "any",
                "time",
                "for",
                "its",
                "mana",
                "cost",
                "if",
                "it's",
                "a",
                "creature",
                "card",
                ".",
            ],
            Self::Mill => &[
                "to",
                "mill",
                "a",
                "card",
                ",",
                "put",
                "the",
                "top",
                "card",
                "of",
                "your",
                "library",
                "into",
                "your",
                "graveyard",
                ".",
            ],
            Self::BecomePrepared => &[
                "only",
                "creatures",
                "with",
                "prepare",
                "spells",
                "can",
                "become",
                "prepared",
                ".",
            ],
            Self::BecomeBlocked => &[
                "this",
                "ability",
                "works",
                "on",
                "creatures",
                "that",
                "can't",
                "be",
                "blocked",
                ".",
            ],
            Self::ControlPlayer => &[
                "you",
                "see",
                "all",
                "cards",
                "that",
                "player",
                "could",
                "see",
                "and",
                "make",
                "all",
                "decisions",
                "for",
                "them",
                ".",
            ],
        }
    }
}

/// The parenthesized definition of a keyword action the program performs.
/// Owns both parentheses.
pub(in crate::oracle::canonical) fn recognize_fixed_keyword_action_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    reminder: FixedKeywordActionReminder,
) -> MachineResult<()> {
    cursor.enter("reminder.keyword-action.open");
    cursor.consume("(")?;
    cursor.enter(reminder.state());
    cursor.consume_phrase(reminder.phrase())?;
    cursor.enter("reminder.keyword-action.close");
    cursor.consume(")")
}
