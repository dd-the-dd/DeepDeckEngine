//! Keyword actions read as payment actions (CR 701): `waterbend {N}`,
//! `collect evidence N`, `forage` and `behold a QUALITY`.
//!
//! ```text
//! KeywordActionPayment := CatalogKeywordAction Parameter
//! Parameter            := GenericMana        (waterbend: `{N}` | `{X}`)
//!                       | NumericAtom        (collect evidence: N | X)
//!                       | ε                  (forage)
//!                       | Count ObjectQuery  (behold: `a Dragon`)
//! ```
//!
//! The head is recognized by the ability catalog (`match_catalog_mechanic`),
//! never by a word list here: a catalog row of category `keywordAction`
//! whose base form starts at the cursor names the action. This module only
//! knows each action's parameter kind; an action of the catalog without a
//! payment reading fails at `cost.payment.keyword-action` instead of being
//! read as another verb. The cost parents (activation, additional cost,
//! `unless`) decide which of these actions their engine schema can pay.
//!
//! The printed reminder of each action restates its rules definition with the
//! printed parameter (CR 207.2). `recognize_keyword_action_cost_reminder`
//! validates it against the typed node, token by token.
use crate::oracle::ability_catalog::{AbilityCategory, match_catalog_mechanic};
use crate::oracle::syntax::recognize_oracle_entities;

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    ManaCostNode, NumericAtom, NumericExpression, ObjectPredicate, number_word, positive_literal,
    recognize_mana_cost, recognize_numeric_atom, recognize_object_query,
};

/// One keyword action read as a cost (CR 701.4, 701.59, 701.61, 701.67).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum KeywordActionPaymentNode {
    /// `waterbend {N}` (CR 701.67a): pay N generic mana, tapping untapped
    /// artifacts and creatures for {1} each while paying.
    Waterbend {
        amount: NumericAtom,
        mana: ManaCostNode,
    },
    /// `collect evidence N` (CR 701.59a): exile cards with total mana value
    /// N or greater from your graveyard.
    CollectEvidence { amount: NumericAtom },
    /// `forage` (CR 701.61a): exile three cards from your graveyard or
    /// sacrifice a Food.
    Forage,
    /// `behold a QUALITY` (CR 701.4a): choose a permanent with that quality
    /// you control or reveal a card with that quality from your hand.
    Behold {
        count: i64,
        quality: ObjectPredicate,
        /// The printed quality phrase (`Dragon`), restated by the reminder.
        phrase: Vec<String>,
    },
}

/// The payment parameter each keyword action of the catalog reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeywordActionParameter {
    GenericMana,
    Amount,
    Nothing,
    Quality,
}

/// Keyword actions with a payment reading, keyed by catalog canonical id.
const PAYMENT_KEYWORD_ACTIONS: &[(&str, KeywordActionParameter)] = &[
    ("waterbend", KeywordActionParameter::GenericMana),
    ("collect-evidence", KeywordActionParameter::Amount),
    ("forage", KeywordActionParameter::Nothing),
    ("behold", KeywordActionParameter::Quality),
];

/// The catalog keyword action written in its base form at the cursor: its
/// canonical id and the token after its head. Inflected forms
/// (`waterbends`) are not the imperative of a cost.
fn keyword_action_head(cursor: &OracleTokenCursor<'_>) -> Option<(&'static str, usize)> {
    let tokens = cursor.token_slice(0, usize::MAX);
    let found = match_catalog_mechanic(tokens, cursor.position())?;
    if found.category != AbilityCategory::KeywordAction || found.start_token != cursor.position() {
        return None;
    }
    let written = tokens[found.start_token..found.end_token]
        .iter()
        .map(|token| token.raw.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    (written == found.canonical_id.replace('-', " "))
        .then_some((found.canonical_id, found.end_token))
}

/// Lookahead only: a catalog keyword action with a payment reading, in its
/// base form, starts here. Other keyword actions are not cost heads; the
/// reader still refuses them explicitly when a cost parent reaches one.
pub(in crate::oracle::canonical) fn keyword_action_payment_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    keyword_action_head(cursor).is_some_and(|(canonical_id, _)| {
        PAYMENT_KEYWORD_ACTIONS
            .iter()
            .any(|(id, _)| *id == canonical_id)
    })
}

/// Whether any catalog keyword action in its base form starts here, payable
/// or not: the payment reader owns the explicit refusal of the others.
pub(in crate::oracle::canonical) fn catalog_keyword_action_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    keyword_action_head(cursor).is_some()
}

pub(in crate::oracle::canonical) fn recognize_keyword_action_payment(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<KeywordActionPaymentNode> {
    cursor.enter("cost.payment.keyword-action");
    let (canonical_id, head_end) = cursor.require_value(
        keyword_action_head(cursor),
        "a keyword action of the ability catalog",
    )?;
    let parameter = cursor.require_value(
        PAYMENT_KEYWORD_ACTIONS
            .iter()
            .find(|(id, _)| *id == canonical_id)
            .map(|(_, parameter)| *parameter),
        "a keyword action with a payment reading (waterbend, collect evidence, forage, behold)",
    )?;
    cursor.advance_to(head_end)?;
    match parameter {
        KeywordActionParameter::GenericMana => {
            cursor.enter("cost.payment.keyword-action.generic-mana");
            let mana = recognize_mana_cost(cursor)?;
            let amount = match mana.generic_payment_expression() {
                Some(NumericExpression::Atom(NumericAtom::Integer(amount))) if amount > 0 => {
                    NumericAtom::Integer(amount)
                }
                Some(NumericExpression::Atom(NumericAtom::VariableX)) => NumericAtom::VariableX,
                _ => {
                    return Err(cursor.fail("one generic mana symbol `{N}` or `{X}`"));
                }
            };
            Ok(KeywordActionPaymentNode::Waterbend { amount, mana })
        }
        KeywordActionParameter::Amount => {
            cursor.enter("cost.payment.keyword-action.amount");
            let amount = recognize_numeric_atom(cursor)?;
            cursor.require(
                !matches!(amount, NumericAtom::Integer(value) if value <= 0),
                "a positive amount or X",
            )?;
            Ok(KeywordActionPaymentNode::CollectEvidence { amount })
        }
        KeywordActionParameter::Nothing => Ok(KeywordActionPaymentNode::Forage),
        KeywordActionParameter::Quality => {
            cursor.enter("cost.payment.keyword-action.count");
            let count = positive_literal(cursor, "`a`, `an` or a positive number")?;
            cursor.enter("cost.payment.keyword-action.quality");
            let phrase_start = cursor.position();
            let query = recognize_object_query(cursor)?;
            // CR 701.4a: the quality alone; who controls it is the action's.
            cursor.require(
                query.controller.is_none() && !query.exclude_source,
                "a quality without a controller or `other`",
            )?;
            let phrase = cursor
                .token_slice(phrase_start, cursor.position())
                .iter()
                .map(|token| token.raw.clone())
                .collect();
            Ok(KeywordActionPaymentNode::Behold {
                count,
                quality: query.predicate,
                phrase,
            })
        }
    }
}

impl KeywordActionPaymentNode {
    /// The catalog canonical id of the action.
    pub(in crate::oracle::canonical) fn canonical_id(&self) -> &'static str {
        match self {
            Self::Waterbend { .. } => "waterbend",
            Self::CollectEvidence { .. } => "collect-evidence",
            Self::Forage => "forage",
            Self::Behold { .. } => "behold",
        }
    }

    /// The printed reminders of the action (CR 207.2), each the rules
    /// definition restated with the printed parameter. `None` when the
    /// parameter has no printed rendering (an amount without a number).
    fn reminder_renderings(&self) -> Vec<String> {
        match self {
            Self::Waterbend { .. } => vec![
                "(While paying a waterbend cost, you can tap your artifacts and creatures to help. Each one pays for {1}.)".to_string(),
            ],
            Self::CollectEvidence { amount } => {
                let amount = match amount {
                    NumericAtom::Integer(value) => value.to_string(),
                    NumericAtom::VariableX => "X".to_string(),
                };
                vec![
                    format!(
                        "(To collect evidence {amount}, exile cards with total mana value {amount} or greater from your graveyard.)"
                    ),
                    format!(
                        "(Exile cards with total mana value {amount} or greater from your graveyard.)"
                    ),
                ]
            }
            Self::Forage => vec![
                "(To forage, exile three cards from your graveyard or sacrifice a Food.)"
                    .to_string(),
                "(Exile three cards from your graveyard or sacrifice a Food.)".to_string(),
            ],
            Self::Behold { count, phrase, .. } => {
                let Some(article) = (match count {
                    1 => phrase
                        .first()
                        .map(|word| {
                            if word
                                .chars()
                                .next()
                                .is_some_and(|initial| "aeiouAEIOU".contains(initial))
                            {
                                "an".to_string()
                            } else {
                                "a".to_string()
                            }
                        }),
                    count => number_word(*count).map(ToOwned::to_owned),
                }) else {
                    return Vec::new();
                };
                let quality = phrase.join(" ");
                let card = if *count == 1 { "card" } else { "cards" };
                vec![
                    format!(
                        "(To behold {article} {quality}, choose {article} {quality} you control or reveal {article} {quality} {card} from your hand.)"
                    ),
                    format!(
                        "(You may choose {article} {quality} you control or reveal {article} {quality} {card} from your hand.)"
                    ),
                    format!(
                        "(Choose {article} {quality} you control or reveal {article} {quality} {card} from your hand.)"
                    ),
                ]
            }
        }
    }
}

/// Reads the printed reminder of one of `actions` at the cursor (`(`).
/// Returns `None` with the cursor unchanged when no action's reminder is
/// printed there, so the parent can try its other reminder owners.
pub(in crate::oracle::canonical) fn recognize_keyword_action_cost_reminder<'n>(
    cursor: &mut OracleTokenCursor<'_>,
    actions: impl IntoIterator<Item = &'n KeywordActionPaymentNode>,
) -> Option<usize> {
    let start = cursor.position();
    let printed = cursor.token_slice(start, usize::MAX);
    let length = actions.into_iter().find_map(|action| {
        action.reminder_renderings().iter().find_map(|rendering| {
            let expected = recognize_oracle_entities(rendering);
            (!expected.is_empty()
                && expected.len() <= printed.len()
                && expected
                    .iter()
                    .zip(printed)
                    .all(|(expected, token)| same_word(&expected.raw, &token.raw)))
            .then_some(expected.len())
        })
    })?;
    cursor.enter("cost.payment.keyword-action.reminder");
    cursor.advance_to(start + length).ok()?;
    Some(length)
}

/// Case-insensitive word equality that treats typographic and ASCII
/// apostrophes alike.
fn same_word(left: &str, right: &str) -> bool {
    left.replace('\u{2019}', "'")
        .eq_ignore_ascii_case(&right.replace('\u{2019}', "'"))
}
