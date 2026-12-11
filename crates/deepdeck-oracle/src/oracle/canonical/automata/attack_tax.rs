//! A static attack tax (CR 508.1d, 508.1g-h): attacking a protected player
//! (and, when stated, the planeswalkers that player controls) costs the
//! attacking player an amount of generic mana for each such attacker.
//!
//! ```text
//! AttackTax  := ["as" "long" "as" StaticCondition ","]
//!               Attackers "can't" "attack" Protected
//!               "unless" "their" "controller" "pays" Amount PerAttacker
//!               [WhereX] "."
//! Attackers  := shared object query of creatures without a controller
//!               relation (`creatures`, `nonblack creatures`)
//! Protected  := "you" ["or" ObjectQuery]   (the shared object query:
//!               exactly `planeswalkers you control`)
//! Amount     := "{N}" | "{X}"
//! PerAttacker := "for" "each" ("creature" "they" "control" "that's"
//!                "attacking" Protected-player | "of" "those" "creatures")
//! WhereX     := shared `, where X is EXPR` definition (only after `{X}`)
//! ```
//!
//! The attacker predicate, the protected player, the planeswalker
//! extension, the payer relation and the numeric amount are independent
//! typed slots; the amount is the shared numeric expression.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    LocalPlayerReference, NumericAtom, NumericExpression, ObjectCardType, ObjectControllerScope,
    ObjectKind, ObjectPredicate, StaticConditionContext, StaticConditionNode,
    recognize_object_query, recognize_player_reference, recognize_static_condition,
    recognize_where_x_definition, where_x_definition_starts,
};
use crate::oracle::canonical::automata::{VerbForm, VerbLemma, is_verb_form};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum AttackTaxPayerNode {
    AttackingCreatureController,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct AttackTaxModifierNode {
    /// `As long as CONDITION,`: the tax applies while the shared static
    /// condition holds (CR 611.3a).
    pub condition: Option<StaticConditionNode>,
    pub attackers: ObjectCardType,
    /// The attacker predicate beyond the creature domain (`nonblack
    /// creatures`); `None` taxes every attacking creature.
    pub attacker_filter: Option<ObjectPredicate>,
    pub protected_player: LocalPlayerReference,
    /// `you or planeswalkers you control`: attacking a planeswalker the
    /// protected player controls is taxed too.
    pub protects_planeswalkers: bool,
    pub payer: AttackTaxPayerNode,
    pub amount: NumericExpression,
}

/// The amount symbol: a fixed generic amount, or `{X}` defined after the
/// per-attacker clause.
enum AttackTaxAmount {
    Fixed(NumericExpression),
    Variable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AttackTaxState {
    Condition,
    Attackers,
    Prohibition,
    Attack,
    ProtectedPlayer,
    ProtectedPlaneswalkers,
    Exception,
    PayerReference,
    PayerRole,
    PaymentAction,
    Payment,
    PerAttacker,
    AttackerType,
    AttackerReference,
    Control,
    RelativeReference,
    AttackingState,
    RepeatedProtectedPlayer,
    VariableDefinition,
    Terminator,
    Complete,
}

fn word_is(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

fn recognize_generic_mana_amount(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<AttackTaxAmount> {
    cursor.enter("modifier.attack-tax.payment");
    let symbol = cursor
        .peek_token()
        .filter(|token| token.token_type == "manaSymbol")
        .and_then(|token| token.raw.strip_prefix('{'))
        .and_then(|raw| raw.strip_suffix('}'))
        .map(str::to_string);
    if symbol
        .as_deref()
        .is_some_and(|symbol| symbol.eq_ignore_ascii_case("x"))
    {
        cursor.consume_type("manaSymbol")?;
        return Ok(AttackTaxAmount::Variable);
    }
    let amount = symbol
        .and_then(|raw| raw.parse::<i64>().ok())
        .filter(|amount| (0..=i64::from(i32::MAX)).contains(amount));
    cursor.require(
        amount.is_some(),
        "one nonnegative generic mana symbol within the runtime integer range, or {X}",
    )?;
    cursor.consume_type("manaSymbol")?;
    Ok(AttackTaxAmount::Fixed(NumericExpression::Atom(
        NumericAtom::Integer(amount.expect("validated generic amount")),
    )))
}

/// The attacker predicate beyond the creature domain, or `None` for every
/// creature. A query without the creature type, with its own controller
/// relation or `other` is refused.
fn attacker_filter(
    cursor: &OracleTokenCursor<'_>,
    query: super::ObjectQueryNode,
) -> MachineResult<Option<ObjectPredicate>> {
    cursor.require(
        query.controller.is_none() && !query.exclude_source,
        "attacking creatures without their own controller relation or `other`",
    )?;
    let creature = ObjectPredicate::CardType(ObjectCardType::Creature);
    let names_creatures = match &query.predicate {
        predicate if *predicate == creature => return Ok(None),
        ObjectPredicate::Intersection(operands) => operands.contains(&creature),
        _ => false,
    };
    cursor.require(
        names_creatures && query.predicate.supports_domain(ObjectKind::Permanent),
        "a creature predicate valid for attacking permanents",
    )?;
    Ok(Some(query.predicate))
}

/// Recognizes the static restriction
/// `Creatures can't attack you [or planeswalkers you control] unless their
/// controller pays {N} for each creature they control that's attacking you`
/// and its siblings (see the module grammar).
pub(in crate::oracle::canonical) fn recognize_attack_tax_modifier(
    cursor: &mut OracleTokenCursor<'_>,
    condition_context: StaticConditionContext<'_>,
) -> MachineResult<AttackTaxModifierNode> {
    let mut state = AttackTaxState::Condition;
    let mut condition = None;
    let mut filter = None;
    let mut protected_player = None;
    let mut protects_planeswalkers = false;
    let mut amount = None;
    loop {
        state = match state {
            AttackTaxState::Condition => {
                if word_is(cursor, 0, "as")
                    && word_is(cursor, 1, "long")
                    && word_is(cursor, 2, "as")
                {
                    cursor.enter("modifier.attack-tax.condition");
                    cursor.consume_phrase(&["as", "long", "as"])?;
                    condition = Some(recognize_static_condition(cursor, condition_context)?);
                    cursor.enter("modifier.attack-tax.condition.separator");
                    cursor.consume(",")?;
                }
                AttackTaxState::Attackers
            }
            AttackTaxState::Attackers => {
                cursor.enter("modifier.attack-tax.attackers");
                let query = recognize_object_query(cursor)?;
                filter = attacker_filter(cursor, query)?;
                AttackTaxState::Prohibition
            }
            AttackTaxState::Prohibition => {
                cursor.enter("modifier.attack-tax.prohibition");
                let token = cursor.consume_type("logicWord")?;
                cursor.require(
                    token.raw.eq_ignore_ascii_case("can't")
                        || token.raw.eq_ignore_ascii_case("can’t"),
                    "the `can't` attack prohibition",
                )?;
                AttackTaxState::Attack
            }
            AttackTaxState::Attack => {
                cursor.enter("modifier.attack-tax.attack");
                let token = cursor.consume_type("actionWord")?;
                cursor.require(
                    token.raw.eq_ignore_ascii_case("attack"),
                    "the `attack` action",
                )?;
                AttackTaxState::ProtectedPlayer
            }
            AttackTaxState::ProtectedPlayer => {
                cursor.enter("modifier.attack-tax.protected-player");
                cursor.require(
                    cursor
                        .peek()
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("you")),
                    "the ability controller as protected player",
                )?;
                let player = recognize_player_reference(cursor, None)?;
                cursor.require(
                    player == LocalPlayerReference::Controller,
                    "the ability controller as protected player",
                )?;
                protected_player = Some(player);
                AttackTaxState::ProtectedPlaneswalkers
            }
            AttackTaxState::ProtectedPlaneswalkers => {
                if word_is(cursor, 0, "or") {
                    // `or planeswalkers you control`: the shared object query,
                    // which must name exactly the protected player's
                    // planeswalkers (CR 508.1d).
                    cursor.enter("modifier.attack-tax.protected-planeswalkers");
                    cursor.consume("or")?;
                    let query = recognize_object_query(cursor)?;
                    cursor.enter("modifier.attack-tax.protected-planeswalkers");
                    cursor.require(
                        query.predicate == ObjectPredicate::CardType(ObjectCardType::Planeswalker)
                            && query.controller == Some(ObjectControllerScope::AbilityController)
                            && !query.exclude_source,
                        "the planeswalkers the protected player controls",
                    )?;
                    protects_planeswalkers = true;
                }
                AttackTaxState::Exception
            }
            AttackTaxState::Exception => {
                cursor.enter("modifier.attack-tax.exception");
                cursor.consume("unless")?;
                AttackTaxState::PayerReference
            }
            AttackTaxState::PayerReference => {
                cursor.enter("modifier.attack-tax.payer-reference");
                cursor.consume("their")?;
                AttackTaxState::PayerRole
            }
            AttackTaxState::PayerRole => {
                cursor.enter("modifier.attack-tax.payer-role");
                let token = cursor.consume_type("playerRoleWord")?;
                cursor.require(
                    token.raw.eq_ignore_ascii_case("controller"),
                    "the attacking creature's controller",
                )?;
                AttackTaxState::PaymentAction
            }
            AttackTaxState::PaymentAction => {
                cursor.enter("modifier.attack-tax.payment-action");
                let token = cursor.consume_type("costActionWord")?;
                cursor.require(
                    is_verb_form(&token.raw, VerbLemma::Pay, VerbForm::ThirdPersonSingular),
                    "the `pays` action",
                )?;
                AttackTaxState::Payment
            }
            AttackTaxState::Payment => {
                amount = Some(recognize_generic_mana_amount(cursor)?);
                AttackTaxState::PerAttacker
            }
            AttackTaxState::PerAttacker => {
                cursor.enter("modifier.attack-tax.per-attacker");
                cursor.consume_phrase(&["for", "each"])?;
                if word_is(cursor, 0, "of") {
                    // `for each of those creatures`: the attackers the
                    // prohibition names, toward any protected defender.
                    cursor.enter("modifier.attack-tax.per-attacker.anaphor");
                    cursor.consume_phrase(&["of", "those", "creatures"])?;
                    AttackTaxState::VariableDefinition
                } else {
                    AttackTaxState::AttackerType
                }
            }
            AttackTaxState::AttackerType => {
                cursor.enter("modifier.attack-tax.attacker-type");
                let token = cursor.consume_type("typeWord")?;
                cursor.require(
                    token.raw.eq_ignore_ascii_case("creature"),
                    "one attacking creature",
                )?;
                AttackTaxState::AttackerReference
            }
            AttackTaxState::AttackerReference => {
                cursor.enter("modifier.attack-tax.attacker-reference");
                cursor.consume("they")?;
                AttackTaxState::Control
            }
            AttackTaxState::Control => {
                cursor.enter("modifier.attack-tax.control");
                cursor.consume("control")?;
                AttackTaxState::RelativeReference
            }
            AttackTaxState::RelativeReference => {
                cursor.enter("modifier.attack-tax.relative-reference");
                let token = cursor.consume_type("referenceWord")?;
                cursor.require(
                    token.raw.eq_ignore_ascii_case("that's")
                        || token.raw.eq_ignore_ascii_case("that’s"),
                    "the relative attacking-creature reference",
                )?;
                AttackTaxState::AttackingState
            }
            AttackTaxState::AttackingState => {
                cursor.enter("modifier.attack-tax.attacking-state");
                let token = cursor.consume_type("combatStateWord")?;
                cursor.require(
                    token.raw.eq_ignore_ascii_case("attacking"),
                    "the attacking state",
                )?;
                AttackTaxState::RepeatedProtectedPlayer
            }
            AttackTaxState::RepeatedProtectedPlayer => {
                cursor.enter("modifier.attack-tax.repeated-protected-player");
                // `that's attacking you` restates the protected player only;
                // a planeswalker extension is restated by `of those
                // creatures`, never by this clause.
                cursor.require(
                    !protects_planeswalkers,
                    "`for each of those creatures` after a planeswalker extension",
                )?;
                let repeated = recognize_player_reference(cursor, None)?;
                cursor.require(
                    Some(repeated) == protected_player,
                    "the same protected player reference",
                )?;
                AttackTaxState::VariableDefinition
            }
            AttackTaxState::VariableDefinition => {
                if matches!(amount, Some(AttackTaxAmount::Variable)) {
                    cursor.enter("modifier.attack-tax.where-x");
                    cursor.require(
                        where_x_definition_starts(cursor),
                        "`, where X is` defining the {X} tax",
                    )?;
                    amount = Some(AttackTaxAmount::Fixed(recognize_where_x_definition(
                        cursor,
                    )?));
                }
                AttackTaxState::Terminator
            }
            AttackTaxState::Terminator => {
                cursor.enter("modifier.attack-tax.terminator");
                cursor.consume(".")?;
                AttackTaxState::Complete
            }
            AttackTaxState::Complete => {
                cursor.enter("modifier.attack-tax.complete");
                cursor.finish()?;
                let amount = match amount {
                    Some(AttackTaxAmount::Fixed(amount)) => Some(amount),
                    _ => None,
                };
                return Ok(AttackTaxModifierNode {
                    condition,
                    attackers: ObjectCardType::Creature,
                    attacker_filter: filter,
                    protected_player: cursor
                        .require_value(protected_player, "a protected player reference")?,
                    protects_planeswalkers,
                    payer: AttackTaxPayerNode::AttackingCreatureController,
                    amount: cursor.require_value(amount, "a generic mana amount")?,
                });
            }
        };
    }
}

#[cfg(test)]
#[path = "attack_tax_tests.rs"]
mod tests;
