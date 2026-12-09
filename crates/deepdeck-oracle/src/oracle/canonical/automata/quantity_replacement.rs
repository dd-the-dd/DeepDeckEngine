use super::super::{MachineFailure, MachineResult, OracleTokenCursor};
use super::{
    CounterRecipientKind, EventNumericBinding, NumericAtom, NumericExpression, NumericRounding,
    ObjectControllerScope, QuantityEventDomain, QuantityEventNode, QuantityEventRecognition,
    QuantityEventVoice, ReplacementObjectBinding, VerbAgreement, VerbLemma, consume_lemma,
    recognize_event_bound_numeric_expression, recognize_event_counter_kind, recognize_numeric_atom,
    try_recognize_quantity_event,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct QuantityReplacementNode {
    pub event: QuantityEventNode,
    pub quantity: NumericExpression,
}

fn quantity_expression_has_runtime_binding(expression: &NumericExpression) -> bool {
    match expression {
        NumericExpression::Atom(NumericAtom::Integer(value)) => i32::try_from(*value).is_ok(),
        NumericExpression::EventValue(EventNumericBinding::ReplacementQuantity) => true,
        NumericExpression::Add { left, right }
        | NumericExpression::Subtract { left, right }
        | NumericExpression::Multiply { left, right }
        | NumericExpression::Divide { left, right, .. } => {
            quantity_expression_has_runtime_binding(left)
                && quantity_expression_has_runtime_binding(right)
        }
        _ => false,
    }
}

fn recognize_event_object_reference(
    cursor: &mut OracleTokenCursor<'_>,
    binding: ReplacementObjectBinding,
    recipient: CounterRecipientKind,
) -> MachineResult<ReplacementObjectBinding> {
    cursor.enter("quantity-replacement.object-anaphor");
    if recipient == CounterRecipientKind::PermanentOrPlayer {
        // `that permanent or player`: the one permanent or player the
        // event puts counters on (CR 122.1), named with both its kinds.
        cursor.consume_phrase(&["that", "permanent", "or", "player"])?;
    } else if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("it"))
    {
        cursor.consume("it")?;
    } else {
        // `that permanent` / `that creature`: a nominal anaphor of the one
        // permanent the event puts counters on (CR 122.6).
        cursor.consume("that")?;
        let noun = cursor
            .peek()
            .filter(|raw| {
                [
                    "permanent",
                    "creature",
                    "artifact",
                    "enchantment",
                    "land",
                    "planeswalker",
                    "battle",
                ]
                .iter()
                .any(|noun| raw.eq_ignore_ascii_case(noun))
            })
            .map(str::to_owned)
            .ok_or_else(|| cursor.fail("a permanent noun naming the event's object"))?;
        cursor.consume(&noun)?;
    }
    Ok(binding)
}

fn recognize_preserved_subject(
    cursor: &mut OracleTokenCursor<'_>,
    event: &QuantityEventNode,
) -> MachineResult<()> {
    cursor.enter("quantity-replacement.subject-identity");
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("of"))
    {
        cursor.consume("of")?;
        // `of each of those kinds of counters` (CR 122.6): every kind the
        // event puts, each with its own quantity.
        if cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("each"))
        {
            cursor.enter("quantity-replacement.subject-identity.each-kind");
            cursor.consume_phrase(&["each", "of", "those", "kinds", "of"])?;
        } else {
            cursor.consume("those")?;
        }
        cursor.consume(match event.domain {
            QuantityEventDomain::TokenCreation => "tokens",
            QuantityEventDomain::CounterPlacement => "counters",
            QuantityEventDomain::Mill => "cards",
        })?;
    } else {
        match event.domain {
            QuantityEventDomain::TokenCreation => cursor.consume("tokens")?,
            QuantityEventDomain::Mill => cursor.consume("cards")?,
            QuantityEventDomain::CounterPlacement => {
                let counter = recognize_event_counter_kind(cursor)?;
                cursor.enter("quantity-replacement.counter-identity");
                cursor.require(
                    counter == event.counter,
                    "the same counter identity as the event",
                )?;
            }
        }
    }
    Ok(())
}

/// `that many -1/-1 counters minus one`: an offset written after the
/// counted noun applies to the event's quantity it follows (CR 614.1a).
fn recognize_postposed_quantity_offset(
    cursor: &mut OracleTokenCursor<'_>,
    quantity: NumericExpression,
) -> MachineResult<NumericExpression> {
    let Some(operator) = cursor
        .peek()
        .filter(|raw| raw.eq_ignore_ascii_case("plus") || raw.eq_ignore_ascii_case("minus"))
        .map(str::to_ascii_lowercase)
    else {
        return Ok(quantity);
    };
    cursor.enter("quantity-replacement.postposed-offset");
    cursor.require(
        quantity == NumericExpression::EventValue(EventNumericBinding::ReplacementQuantity),
        "an offset after the event's own quantity (`that many`)",
    )?;
    cursor.consume(&operator)?;
    let offset = match recognize_numeric_atom(cursor)? {
        NumericAtom::Integer(value) if value > 0 && i32::try_from(value).is_ok() => value,
        _ => return Err(cursor.fail("a positive literal offset")),
    };
    let left = Box::new(quantity);
    let right = Box::new(NumericExpression::Atom(NumericAtom::Integer(offset)));
    Ok(if operator == "plus" {
        NumericExpression::Add { left, right }
    } else {
        NumericExpression::Subtract { left, right }
    })
}

/// Transactional parent for one complete quantity replacement. Arithmetic,
/// object predicates and opaque counter names remain shared child concepts.
pub(in crate::oracle::canonical) fn recognize_quantity_replacement(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<QuantityReplacementNode> {
    match try_recognize_quantity_replacement(cursor) {
        QuantityReplacementRecognition::Parsed(node) => Ok(node),
        QuantityReplacementRecognition::Failed(failure) => Err(failure),
        QuantityReplacementRecognition::NotClaimed => {
            Err(cursor.fail("a quantity replacement event envelope"))
        }
    }
}

pub(in crate::oracle::canonical) enum QuantityReplacementRecognition {
    Parsed(QuantityReplacementNode),
    NotClaimed,
    Failed(MachineFailure),
}

pub(in crate::oracle::canonical) fn try_recognize_quantity_replacement(
    cursor: &mut OracleTokenCursor<'_>,
) -> QuantityReplacementRecognition {
    let checkpoint = cursor.checkpoint();
    cursor.enter("quantity-replacement.envelope");
    if cursor.consume("if").is_err() {
        cursor.rollback(checkpoint);
        return QuantityReplacementRecognition::NotClaimed;
    }
    let event = match try_recognize_quantity_event(cursor) {
        QuantityEventRecognition::Parsed(event) => event,
        QuantityEventRecognition::Failed(failure) => {
            return QuantityReplacementRecognition::Failed(failure);
        }
        QuantityEventRecognition::NotClaimed => {
            cursor.rollback(checkpoint);
            return QuantityReplacementRecognition::NotClaimed;
        }
    };
    match recognize_quantity_replacement_body(cursor, event) {
        Ok(node) => QuantityReplacementRecognition::Parsed(node),
        Err(failure) => QuantityReplacementRecognition::Failed(failure),
    }
}

/// The event's player restated as the subject of the replacing action:
/// `you` (or the imperative) for the controller, `they` or `that player`
/// for an opponent or any player (CR 614.1a: the same player performs the
/// modified event).
fn recognize_restated_player(
    cursor: &mut OracleTokenCursor<'_>,
    player: Option<ObjectControllerScope>,
) -> MachineResult<VerbAgreement> {
    cursor.enter("quantity-replacement.player-subject");
    let controller = player == Some(ObjectControllerScope::AbilityController);
    if controller {
        // `put twice that many ...`: the imperative names the controller.
        if cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("you"))
        {
            cursor.consume("you")?;
        }
        return Ok(VerbAgreement::Base);
    }
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
    {
        cursor.consume_phrase(&["that", "player"])?;
        return Ok(VerbAgreement::ThirdPersonSingular);
    }
    cursor.consume("they")?;
    Ok(VerbAgreement::Base)
}

/// The action a player-performed event names again in its replacement:
/// the event's own verb (CR 614.1a).
fn player_event_action(event: &QuantityEventNode) -> VerbLemma {
    match (event.domain, event.recipient_kind) {
        (QuantityEventDomain::Mill, _) => VerbLemma::Mill,
        (QuantityEventDomain::TokenCreation, _) => VerbLemma::Create,
        (QuantityEventDomain::CounterPlacement, CounterRecipientKind::Player) => VerbLemma::Get,
        (QuantityEventDomain::CounterPlacement, _) => VerbLemma::Put,
    }
}

/// The player who performs a player-voiced event: the performer of a
/// counter placement, whose recipient keeps its own controller; the
/// affected player of a mill, a token creation or counters a player gets.
fn performing_player(event: &QuantityEventNode) -> Option<ObjectControllerScope> {
    match player_event_action(event) {
        VerbLemma::Put => event.performer,
        _ => event.affected_controller,
    }
}

/// `, rounded up|down` closing a `half that many ... instead` replacement
/// (CR 107.1a): the rounding of the halved quantity is written after the
/// replacing clause.
fn recognize_postposed_half_rounding(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericRounding> {
    cursor.enter("quantity-replacement.half-rounding");
    cursor.consume_phrase(&[",", "rounded"])?;
    match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
        Some("down") => {
            cursor.consume("down")?;
            Ok(NumericRounding::Down)
        }
        Some("up") => {
            cursor.consume("up")?;
            Ok(NumericRounding::Up)
        }
        _ => Err(cursor.fail("`rounded up` or `rounded down` after a halved quantity")),
    }
}

/// `(To mill a card, a player puts the top card of their library into their
/// graveyard.)`: the reminder restates CR 701.17a and adds no semantics.
fn recognize_mill_reminder(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("quantity-replacement.mill-reminder");
    cursor.consume_phrase(&[
        "(",
        "to",
        "mill",
        "a",
        "card",
        ",",
        "a",
        "player",
        "puts",
        "the",
        "top",
        "card",
        "of",
        "their",
        "library",
        "into",
        "their",
        "graveyard",
        ".",
        ")",
    ])
}

fn recognize_quantity_replacement_body(
    cursor: &mut OracleTokenCursor<'_>,
    event: QuantityEventNode,
) -> MachineResult<QuantityReplacementNode> {
    cursor.enter("quantity-replacement.separator");
    cursor.consume(",")?;
    if event.voice == QuantityEventVoice::ActiveEffect {
        cursor.enter("quantity-replacement.active-subject");
        cursor.consume("it")?;
        cursor.consume(match event.domain {
            QuantityEventDomain::TokenCreation => "creates",
            QuantityEventDomain::CounterPlacement | QuantityEventDomain::Mill => "puts",
        })?;
    }
    if event.voice == QuantityEventVoice::Player {
        // The same player performs the replacing action.
        let agreement = recognize_restated_player(cursor, performing_player(&event))?;
        cursor.enter("quantity-replacement.player-action");
        consume_lemma(cursor, player_event_action(&event), agreement)?;
    }
    // `half that many ..., rounded down`: the halved event quantity, whose
    // rounding closes the replacing clause.
    let halved = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("half"));
    if halved {
        cursor.enter("quantity-replacement.half");
        cursor.consume("half")?;
    }
    let quantity = recognize_event_bound_numeric_expression(cursor, event.quantity_binding)?;
    cursor.enter("quantity-replacement.numeric-binding");
    cursor.require(quantity_expression_has_runtime_binding(&quantity), "an i32 arithmetic expression over this replacement event's quantity, without external variables")?;
    cursor.require(
        !halved
            || quantity == NumericExpression::EventValue(EventNumericBinding::ReplacementQuantity),
        "`half` of the event's own quantity (`half that many`)",
    )?;
    recognize_preserved_subject(cursor, &event)?;
    let quantity = recognize_postposed_quantity_offset(cursor, quantity)?;
    if event.domain == QuantityEventDomain::TokenCreation
        && event.voice == QuantityEventVoice::Passive
    {
        // `twice that many of those tokens are created instead`.
        cursor.enter("quantity-replacement.passive-tokens");
        cursor.consume_phrase(&["are", "created"])?;
    }
    if event.domain == QuantityEventDomain::CounterPlacement
        && event.recipient_kind != CounterRecipientKind::Player
    {
        if event.voice == QuantityEventVoice::Passive {
            cursor.consume_phrase(&["are", "put"])?;
        }
        cursor.consume("on")?;
        let object =
            recognize_event_object_reference(cursor, event.object_binding, event.recipient_kind)?;
        cursor.require(object == event.object_binding, "the same event object")?;
    }
    cursor.enter("quantity-replacement.instead");
    cursor.consume("instead")?;
    let quantity = if halved {
        let rounding = recognize_postposed_half_rounding(cursor)?;
        NumericExpression::Divide {
            left: Box::new(quantity),
            right: Box::new(NumericExpression::from(2)),
            rounding,
        }
    } else {
        quantity
    };
    cursor.enter("quantity-replacement.instead");
    cursor.consume(".")?;
    if event.domain == QuantityEventDomain::Mill && cursor.peek().is_some_and(|raw| raw == "(") {
        recognize_mill_reminder(cursor)?;
    }
    cursor.enter("quantity-replacement.full-consumption");
    cursor.finish()?;
    Ok(QuantityReplacementNode { event, quantity })
}

#[cfg(test)]
#[path = "quantity_replacement_tests.rs"]
mod tests;
