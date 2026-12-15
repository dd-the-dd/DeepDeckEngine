//! Postposed numeric definition `, where X is EXPR` (CR 107.3).
//!
//! The sentence parent owns the scope: it records which of its actions precede
//! the clause and binds the value for all of them. This child owns only the
//! clause itself, and reads `EXPR` with the shared numeric expression grammar.
//! It never chooses an action, never lowers, and never substitutes zero for an
//! expression it cannot represent.
//!
//! ```text
//! WhereX := "," "where" "X" "is" Expression
//! ```
//!
//! The same variable may be bounded by a separate sentence (CR 107.3, 601.2b:
//! the bound applies when X is announced). This module also owns that
//! sentence's reader; the ability parent that declares X applies the bound
//! to its own declaration (`effects/x_value_constraint.rs`).
//!
//! ```text
//! XConstraint := "X" ("can't" | "cannot") "be" ("0" | "greater" "than" Expression) "."
//!              | "X" "is" Expression "."                   (a defined X, CR 107.3)
//!              | "Spend" "only" ManaType "mana" "on" "X" "."  (CR 107.3, 601.2g;
//!                                                    read only where the parent
//!                                                    asks for it: modal bullets)
//! ```
//!
//! A defined X (`X is the number of pin counters on this artifact.`) is a
//! declaration of the ability that announces X: the value is not chosen but
//! determined by the text when X is announced (CR 107.3). Like a bound, it
//! is written onto the announcing ability by its parent; it is never read as
//! a `where X` binding of another ability or another face.
use super::super::{MachineResult, OracleTokenCursor};
use super::{NumericExpression, recognize_variable_definition_expression};

/// Binding of the variable X for the actions `first_effect..end_effect` of an
/// effect sequence. The expression is evaluated once, when the sentence's
/// first bound action resolves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct WhereXBindingNode {
    pub first_effect: usize,
    pub end_effect: usize,
    pub expression: NumericExpression,
}

impl WhereXBindingNode {
    /// The defining sentence or a later one: X keeps the defined value for
    /// the rest of the program (CR 107.3), up to another definition.
    pub(in crate::oracle::canonical) fn reaches(&self, effect_index: usize) -> bool {
        self.first_effect <= effect_index
    }
}

/// True at `, where X is`: the comma, `where`, the variable and the copula.
/// Oracle punctuation writes that comma inside the closing quotation marks
/// of a quoted ability (`with "This token can't block," where X is ...`):
/// it is the same separator (`quoted_separator_precedes`).
pub(in crate::oracle::canonical) fn where_x_definition_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let words = |offset: usize, expected: &[&str]| {
        expected.iter().enumerate().all(|(i, word)| {
            cursor
                .peek_ahead(offset + i)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
    };
    words(0, &[",", "where", "x", "is"])
        || (quoted_separator_precedes(cursor) && words(0, &["where", "x", "is"]))
}

/// Whether the cursor follows a comma that closing quotation marks follow
/// (`... can't block,"`): the enclosing sentence's separator, which
/// American punctuation moves inside the quotation (the quoted ability
/// itself ends before it, CR 113.1). It separates what follows exactly as a
/// bare comma does.
pub(in crate::oracle::canonical) fn quoted_separator_precedes(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let previous = cursor.token_slice(0, cursor.position());
    let closing = previous
        .iter()
        .rev()
        .take_while(|token| matches!(token.raw.as_str(), "\"" | "\u{201D}" | "'" | "\u{2019}"))
        .count();
    closing > 0
        && previous
            .len()
            .checked_sub(closing + 1)
            .is_some_and(|index| previous[index].raw == ",")
}

/// A bound on the announced value of X (CR 107.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum XValueConstraint {
    /// `X can't be 0`: X is at least 1.
    NonZero,
    /// `X can't be greater than EXPR`: X is at most EXPR.
    AtMost(NumericExpression),
    /// `X is EXPR.`: the value of X is EXPR, determined when X is announced
    /// (CR 107.3), not chosen by the player.
    Defined(NumericExpression),
    /// `Spend only TYPE mana on X.`: each X unit of the announcing cost is
    /// paid with that mana type (CR 107.3, 601.2g).
    ManaType(super::ManaTypeNode),
}

fn negated_copula_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    cursor.peek_ahead(offset).is_some_and(|raw| {
        raw.eq_ignore_ascii_case("can't")
            || raw.eq_ignore_ascii_case("can\u{2019}t")
            || raw.eq_ignore_ascii_case("cannot")
    }) && cursor
        .peek_ahead(offset + 1)
        .is_some_and(|raw| raw.eq_ignore_ascii_case("be"))
}

/// True at `X can't be`: the variable, the negated modal and the copula.
pub(in crate::oracle::canonical) fn x_value_constraint_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("x"))
        && negated_copula_at(cursor, 1)
}

/// True at `X is` followed by a value: a sentence defining X (CR 107.3).
/// `X is` is never a definition at a sentence start otherwise; a
/// conditional (`If X is 5 or more`) starts with its own introducer.
pub(in crate::oracle::canonical) fn x_value_definition_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("x"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("is"))
        && cursor.peek_ahead(2).is_some_and(|raw| raw != ".")
}

/// Reads one complete `X is EXPR.` sentence and stops after its
/// terminator. The value is read with the shared definition grammar; a
/// value it cannot read, or one that mentions X itself, fails explicitly.
pub(in crate::oracle::canonical) fn recognize_x_value_definition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<XValueConstraint> {
    cursor.enter("numeric.x-definition.variable");
    cursor.consume("x")?;
    cursor.enter("numeric.x-definition.copula");
    cursor.consume("is")?;
    cursor.enter("numeric.x-definition.value");
    let value = recognize_variable_definition_expression(cursor)?;
    cursor.require(!value.uses_x(), "a definition of X that does not mention X")?;
    cursor.enter("numeric.x-definition.terminator");
    cursor.consume(".")?;
    Ok(XValueConstraint::Defined(value))
}

/// Reads one complete `Spend only TYPE mana on X.` sentence with the shared
/// X payment-restriction reader and stops after its terminator.
pub(in crate::oracle::canonical) fn recognize_x_mana_type_declaration(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<XValueConstraint> {
    let mana = super::recognize_x_mana_restriction(cursor)?;
    cursor.enter("numeric.x-mana-type.terminator");
    cursor.consume(".")?;
    Ok(XValueConstraint::ManaType(mana))
}

/// Reads one complete `X can't be BOUND.` sentence and stops after its
/// terminator. A bound the numeric grammar cannot read, or one that mentions
/// X itself, fails explicitly; the sentence is never dropped.
pub(in crate::oracle::canonical) fn recognize_x_value_constraint(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<XValueConstraint> {
    cursor.enter("numeric.x-constraint.variable");
    cursor.consume("x")?;
    cursor.enter("numeric.x-constraint.negated-copula");
    cursor.require(negated_copula_at(cursor, 0), "`can't be` after X")?;
    let modal = cursor.peek().unwrap_or_default().to_string();
    cursor.consume(&modal)?;
    cursor.consume("be")?;
    cursor.enter("numeric.x-constraint.bound");
    let constraint = if cursor.peek() == Some("0") {
        cursor.consume("0")?;
        XValueConstraint::NonZero
    } else {
        cursor.consume_phrase(&["greater", "than"])?;
        cursor.enter("numeric.x-constraint.maximum");
        let maximum = recognize_variable_definition_expression(cursor)?;
        cursor.require(!maximum.uses_x(), "a bound of X that does not mention X")?;
        XValueConstraint::AtMost(maximum)
    };
    cursor.enter("numeric.x-constraint.terminator");
    cursor.consume(".")?;
    Ok(constraint)
}

/// Reads the optional parenthesized reminder that restates the rule of a
/// defined amount, after the sentence terminator. Only a reminder that
/// restates the amount actually read is accepted: `(Each {B} in the mana
/// costs of permanents you control counts toward your devotion to black.)`
/// after `your devotion to black` (CR 700.5). Any other parenthesis fails;
/// a reminder never changes the amount.
pub(in crate::oracle::canonical) fn recognize_optional_amount_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    amount: &NumericExpression,
) -> MachineResult<()> {
    if cursor.peek() != Some("(") {
        return Ok(());
    }
    cursor.enter("reminder.amount.kind");
    // An amount with no reminder of its own leaves the parenthesis to the
    // enclosing program: it may restate an earlier keyword of the ability
    // (`Adapt 4. This ability costs {1} less ... . (If this creature ...)`),
    // whose owner reads or refuses it.
    if matches!(
        amount,
        NumericExpression::PlayerFact {
            fact: super::PlayerNumericFact::PartySize,
            ..
        }
    ) {
        cursor.enter("reminder.party");
        return cursor.consume_phrase(super::PARTY_REMINDER);
    }
    let NumericExpression::Devotion(colors) = amount else {
        return Ok(());
    };
    // Only the one-color reminder is read; a multicolor devotion reminder
    // (CR 700.5a) fails here rather than being approximated.
    let [color] = colors.as_slice() else {
        return Err(cursor.fail("a single-color devotion reminder"));
    };
    cursor.enter("reminder.devotion.open");
    cursor.consume_phrase(&["(", "each"])?;
    cursor.enter("reminder.devotion.symbol");
    let symbol = format!("{{{}}}", color.ir_symbol());
    cursor.require(
        cursor.peek_token().is_some_and(|token| {
            token.token_type == "manaSymbol" && token.raw.eq_ignore_ascii_case(&symbol)
        }),
        "the mana symbol of the devotion color",
    )?;
    cursor.consume_type("manaSymbol")?;
    cursor.enter("reminder.devotion.body");
    cursor.consume_phrase(&[
        "in",
        "the",
        "mana",
        "costs",
        "of",
        "permanents",
        "you",
        "control",
        "counts",
        "toward",
        "your",
        "devotion",
        "to",
    ])?;
    cursor.enter("reminder.devotion.color");
    cursor.consume(color.oracle_name())?;
    cursor.enter("reminder.devotion.close");
    cursor.consume_phrase(&[".", ")"])
}

/// The announcement qualifiers of a definition of X: the moment the spell
/// is cast or the ability is activated (CR 601.2, 602.2).
const ANNOUNCEMENT_MOMENTS: [&[&str]; 2] = [
    &["as", "you", "cast", "this", "spell"],
    &["as", "you", "activate", "this", "ability"],
];

/// The announcement qualifier at the cursor, if any.
fn announcement_moment(cursor: &OracleTokenCursor<'_>) -> Option<&'static [&'static str]> {
    ANNOUNCEMENT_MOMENTS.into_iter().find(|moment| {
        moment.iter().enumerate().all(|(offset, word)| {
            cursor
                .peek_ahead(offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WhereXState {
    Separator,
    Where,
    Variable,
    Copula,
    Value,
    Complete,
}

/// Reads `, where X is EXPR` and returns EXPR. A definition that mentions X
/// itself is circular and fails explicitly.
pub(in crate::oracle::canonical) fn recognize_where_x_definition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    let mut state = WhereXState::Separator;
    let mut expression = None;
    loop {
        state = match state {
            WhereXState::Separator => {
                cursor.enter("numeric.where-x.separator");
                if cursor.peek() == Some(",") {
                    cursor.consume(",")?;
                } else {
                    cursor.require(
                        quoted_separator_precedes(cursor),
                        "a comma before `where X is`, bare or inside closing quotation marks",
                    )?;
                }
                WhereXState::Where
            }
            WhereXState::Where => {
                cursor.enter("numeric.where-x.where");
                cursor.consume("where")?;
                WhereXState::Variable
            }
            WhereXState::Variable => {
                cursor.enter("numeric.where-x.variable");
                cursor.consume("x")?;
                WhereXState::Copula
            }
            WhereXState::Copula => {
                cursor.enter("numeric.where-x.copula");
                cursor.consume("is")?;
                WhereXState::Value
            }
            WhereXState::Value => {
                cursor.enter("numeric.where-x.value");
                expression = Some(recognize_variable_definition_expression(cursor)?);
                // `as this ability resolves` restates when the definition is
                // evaluated: the binding is computed as the ability's first
                // bound action resolves (CR 608.2h), never earlier.
                if ["as", "this", "ability", "resolves"]
                    .iter()
                    .enumerate()
                    .all(|(offset, word)| {
                        cursor
                            .peek_ahead(offset)
                            .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
                    })
                {
                    cursor.enter("numeric.where-x.resolution-moment");
                    cursor.consume_phrase(&["as", "this", "ability", "resolves"])?;
                } else if let Some(moment) = announcement_moment(cursor) {
                    // `as you cast this spell` / `as you activate this
                    // ability` locks the value at announcement (CR 601.2b-d,
                    // 602.2b): only the declarations announced with it read
                    // it, which the program lowering proves.
                    cursor.enter("numeric.where-x.announcement-moment");
                    cursor.consume_phrase(moment)?;
                    let value =
                        cursor.require_value(expression.take(), "a populated definition of X")?;
                    expression = Some(NumericExpression::Quantity(Box::new(
                        super::NumericQuantity::Announced(value),
                    )));
                }
                WhereXState::Complete
            }
            WhereXState::Complete => {
                cursor.enter("numeric.where-x.complete");
                let expression = cursor.require_value(expression, "a populated definition of X")?;
                cursor.require(
                    !expression.uses_x(),
                    "a definition of X that does not mention X",
                )?;
                return Ok(expression);
            }
        };
    }
}
