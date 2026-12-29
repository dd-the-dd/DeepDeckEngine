use super::super::{MachineResult, OracleTokenCursor};
use super::{
    EventNumericBinding, LocalObjectReference, NumericAtom, NumericExpression, NumericRounding,
    TargetBinding, recognize_numeric_primary_expression, recognize_that_many_event_value,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArithmeticOperator {
    Add,
    Subtract,
    Multiply,
    Divide,
}

/// Recognizes one complete arithmetic expression with conventional
/// precedence and left associativity. The surrounding parent owns any noun or
/// clause following the expression.
pub(in crate::oracle::canonical) fn recognize_arithmetic_expression(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<TargetBinding>,
) -> MachineResult<NumericExpression> {
    recognize_arithmetic_with_event_binding(
        cursor,
        antecedent,
        None,
        NumericExpressionReadContext::ordinary(),
    )
}

/// Reuses the same precedence grammar with a parent-owned event quantity.
/// The binding is never inferred from the words `that many` themselves.
pub(in crate::oracle::canonical) fn recognize_event_bound_numeric_expression(
    cursor: &mut OracleTokenCursor<'_>,
    binding: EventNumericBinding,
) -> MachineResult<NumericExpression> {
    recognize_arithmetic_with_event_binding(
        cursor,
        None,
        Some(binding),
        NumericExpressionReadContext::ordinary(),
    )
}

/// Query consumers opt into source properties using explicit availability proof.
/// Precedence, operators, rounding and separators remain owned by one grammar.
pub(in crate::oracle::canonical) fn recognize_query_numeric_expression(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    recognize_arithmetic_with_event_binding(
        cursor,
        None,
        None,
        NumericExpressionReadContext {
            kind: NumericReadKind::Query,
            subject: None,
        },
    )
}

/// Reads the right-hand side of an object-query comparison (`with power
/// greater than EXPR`). It is the definition grammar (counts, player facts,
/// sacrificed-cost and source properties, devotion, arithmetic) without the
/// possessive families that name an antecedent: inside a candidate filter,
/// `its power` is the candidate under test, never the environment's object,
/// so the comparison parent reads (or refuses) it itself.
pub(in crate::oracle::canonical) fn recognize_comparison_rhs_expression(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    recognize_arithmetic_with_event_binding(
        cursor,
        None,
        None,
        NumericExpressionReadContext {
            kind: NumericReadKind::Comparison,
            subject: None,
        },
    )
}

/// Reads the value of a postposed variable definition (`where X is EXPR`).
/// It is the query grammar plus the `the number of COUNTABLE` quantity; the
/// parent that owns the sentence decides which actions the value binds.
pub(in crate::oracle::canonical) fn recognize_variable_definition_expression(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericExpression> {
    recognize_arithmetic_with_event_binding(
        cursor,
        None,
        None,
        NumericExpressionReadContext {
            kind: NumericReadKind::Definition,
            subject: None,
        },
    )
}

/// Reads the quantity of an `ACTION equal to EXPR` frame (damage, cards
/// drawn, ...). It is the complete definition grammar; the parent action may
/// additionally supply its own subject, the only antecedent of a possessive
/// `its` inside that frame (`it deals damage equal to its power`).
pub(in crate::oracle::canonical) fn recognize_equal_to_amount_expression(
    cursor: &mut OracleTokenCursor<'_>,
    subject: Option<LocalObjectReference>,
) -> MachineResult<NumericExpression> {
    let context = NumericExpressionReadContext {
        kind: NumericReadKind::Definition,
        subject,
    };
    // A parent-supplied subject the environment does not yet hold (a
    // characteristic-defining ability's own object, CR 604.3) is also the
    // antecedent of `it` in the amount (`the number of fade counters on
    // it`): it is registered as the clause subject, never guessed.
    let installed = cursor
        .binding_environment()
        .and_then(|environment| environment.subject);
    match subject {
        Some(reference) if installed.is_none() => super::with_clause_subject(
            cursor,
            Some(super::PermanentEffectReference::Source(reference)),
            |cursor| recognize_arithmetic_with_event_binding(cursor, None, None, context),
        ),
        _ => recognize_arithmetic_with_event_binding(cursor, None, None, context),
    }
}

/// Lexical lookahead for the quantity families an `equal to` amount offers
/// beyond a referenced object's property. Each child still proves itself.
pub(in crate::oracle::canonical) fn equal_to_quantity_family_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    super::sacrificed_cost_object_property_starts(cursor)
        || super::greatest_property_among_starts(cursor)
        // The definition families of the shared primary, each proving
        // itself: a postposed genitive (`the power of that creature`), a
        // collection total, the resolving ability's own record, the amount
        // of the preceding comparison, and the controller's named facts
        // (`your speed`, `your highest commander tax ...`).
        || super::of_genitive_property_starts(cursor)
        || super::property_total_starts(cursor)
        // `their total power`: the total over the plural antecedent.
        || super::plural_possessive_total_starts(cursor)
        || super::ability_history_count_starts(cursor)
        || super::comparison_difference_starts(cursor)
        || super::difference_between_starts(cursor)
        || super::highest_commander_tax_starts(cursor)
        || super::player_numeric_fact_starts(cursor)
        || super::bound_player_life_starts(cursor)
        || super::number_of_count_starts(cursor)
        || super::action_result_quantity_starts(cursor)
        || super::mana_spent_amount_starts(cursor)
        || super::history_life_amount_starts(cursor)
        || super::event_damage_amount_starts(cursor)
        || super::damage_history_amount_starts(cursor)
        // `the damage already dealt to that player this turn` and `the power
        // of target creature`: one recipient's damage history and an object
        // target the operand itself declares.
        || super::damage_received_amount_starts(cursor)
        || super::declared_target_property_starts(cursor)
        || super::excess_damage_result_starts(cursor)
        || super::damage_dealt_result_starts(cursor)
        || super::random_result_starts(cursor)
        || devotion_starts(cursor)
        || cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("half"))
        || cursor.peek().is_some_and(|raw| {
            raw.eq_ignore_ascii_case("twice") || raw.eq_ignore_ascii_case("thrice")
        })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NumericReadKind {
    Ordinary,
    Query,
    Definition,
    /// A comparison right-hand side: the definition families without the
    /// antecedent possessives and without program action results.
    Comparison,
}

impl NumericReadKind {
    /// Whether the definition quantity families (`the number of`, player
    /// facts, sacrificed-cost properties, devotion) are readable.
    fn reads_definition_families(self) -> bool {
        matches!(self, Self::Definition | Self::Comparison)
    }
}

/// Which quantity families a consumer can evaluate, plus the parent-owned
/// subject antecedent. Precedence and operators never depend on it.
#[derive(Clone, Copy)]
struct NumericExpressionReadContext {
    kind: NumericReadKind,
    subject: Option<LocalObjectReference>,
}

impl NumericExpressionReadContext {
    fn ordinary() -> Self {
        Self {
            kind: NumericReadKind::Ordinary,
            subject: None,
        }
    }
}

fn recognize_arithmetic_with_event_binding(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<TargetBinding>,
    event_binding: Option<EventNumericBinding>,
    query_context: NumericExpressionReadContext,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.arithmetic.start");
    let expression = recognize_sum(cursor, antecedent, event_binding, query_context)?;
    // `A or B, whichever is greater` (CR 107.1): the greater operand.
    if super::whichever_is_greater_follows(cursor) {
        cursor.enter("numeric.arithmetic.greatest-of");
        cursor.consume("or")?;
        let right = recognize_sum(cursor, antecedent, event_binding, query_context)?;
        let expression = super::recognize_whichever_is_greater_close(cursor, expression, right)?;
        cursor.enter("numeric.arithmetic.complete");
        return Ok(expression);
    }
    cursor.enter("numeric.arithmetic.complete");
    Ok(expression)
}

fn recognize_sum(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<TargetBinding>,
    event_binding: Option<EventNumericBinding>,
    query_context: NumericExpressionReadContext,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.arithmetic.sum.left");
    // `ACTION equal to its loyalty plus the number of artifacts you
    // control`: an ordinary amount that opens with `equal to` is the amount
    // of an `ACTION equal to EXPR` frame, whose every operand is read by the
    // definition grammar (`recognize_equal_to_amount_expression`), not only
    // the first one.
    let opens_equal_to = query_context.kind == NumericReadKind::Ordinary
        && cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("equal"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("to"));
    let mut expression = recognize_product(cursor, antecedent, event_binding, query_context)?;
    loop {
        cursor.enter("numeric.arithmetic.sum.operator-or-complete");
        let Some(operator @ (ArithmeticOperator::Add | ArithmeticOperator::Subtract)) =
            peek_operator(cursor)?
        else {
            return Ok(expression);
        };
        consume_operator(cursor, operator)?;
        cursor.enter("numeric.arithmetic.sum.right");
        cursor.require(
            cursor.peek().is_some(),
            "a right operand after the additive operator",
        )?;
        // A definition quantity family (`the number of ...`) after the
        // operator of an `equal to` amount; any other operand keeps the
        // caller's context and its antecedent.
        let operand_context = if opens_equal_to && super::equal_to_quantity_family_starts(cursor) {
            NumericExpressionReadContext {
                kind: NumericReadKind::Definition,
                subject: query_context.subject,
            }
        } else {
            query_context
        };
        let right = recognize_product(cursor, antecedent, event_binding, operand_context)?;
        expression = match operator {
            ArithmeticOperator::Add => NumericExpression::add(expression, right),
            ArithmeticOperator::Subtract => NumericExpression::subtract(expression, right),
            ArithmeticOperator::Multiply | ArithmeticOperator::Divide => {
                unreachable!("the sum loop only accepts additive operators")
            }
        };
    }
}

fn recognize_product(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<TargetBinding>,
    event_binding: Option<EventNumericBinding>,
    query_context: NumericExpressionReadContext,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.arithmetic.product.left");
    let mut expression = recognize_primary(cursor, antecedent, event_binding, query_context)?;
    loop {
        cursor.enter("numeric.arithmetic.product.operator-or-complete");
        let Some(operator @ (ArithmeticOperator::Multiply | ArithmeticOperator::Divide)) =
            peek_operator(cursor)?
        else {
            return Ok(expression);
        };
        consume_operator(cursor, operator)?;
        cursor.enter("numeric.arithmetic.product.right");
        cursor.require(
            cursor.peek().is_some(),
            "a right operand after the multiplicative operator",
        )?;
        let right = recognize_primary(cursor, antecedent, event_binding, query_context)?;
        expression = match operator {
            ArithmeticOperator::Multiply => NumericExpression::multiply(expression, right),
            ArithmeticOperator::Divide => {
                cursor.enter("numeric.arithmetic.division.nonzero");
                cursor.require(
                    !matches!(
                        right,
                        NumericExpression::Atom(NumericAtom::Integer(value)) if value <= 0
                    ),
                    "a positive literal divisor",
                )?;
                let rounding = recognize_optional_rounding(cursor)?;
                NumericExpression::divide(expression, right, rounding)
                    .expect("the positive literal divisor was validated before construction")
            }
            ArithmeticOperator::Add | ArithmeticOperator::Subtract => {
                unreachable!("the product loop only accepts multiplicative operators")
            }
        };
    }
}

fn recognize_primary(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<TargetBinding>,
    event_binding: Option<EventNumericBinding>,
    query_context: NumericExpressionReadContext,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.arithmetic.primary");
    // `that NOUN's PROPERTY`: the genitive of a bound object.
    if super::bound_object_property_starts(cursor) {
        let environment = super::installed_binding_environment(cursor);
        return super::recognize_registry_genitive_property(cursor, &environment);
    }
    // `the spell's mana value`, `the artifact's mana value`: the definite
    // genitive names the same antecedent `that NOUN's` does.
    if super::definite_genitive_property_starts(cursor) {
        let environment = super::installed_binding_environment(cursor);
        return super::recognize_definite_genitive_property(cursor, &environment);
    }
    // `the power of target creature you control`, `target creature's
    // toughness`: an object target the operand itself declares for the
    // action reading it (CR 115.1, 601.2c).
    if super::declared_target_property_starts(cursor) {
        return super::recognize_declared_target_property(cursor);
    }
    // `the power of that creature`, `the mana value of the exiled card`:
    // the postposed genitive of the same bound object.
    if super::of_genitive_property_starts(cursor) {
        let environment = super::installed_binding_environment(cursor);
        return super::recognize_of_genitive_property(cursor, &environment);
    }
    // `that player's life total`, `their life`: the life of the player the
    // binding environment names, before `that` reads an event anaphor.
    if query_context.kind != NumericReadKind::Comparison && super::bound_player_life_starts(cursor)
    {
        return super::recognize_bound_player_life(cursor);
    }
    // `that number`: a number the enclosing frame already read, resolved
    // by the binding environment like every other anaphor.
    if super::prior_number_reference_starts(cursor) {
        return super::recognize_prior_number_reference(cursor);
    }
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
    {
        return recognize_that_many_event_value(cursor, event_binding);
    }
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("twice") || raw.eq_ignore_ascii_case("thrice"))
    {
        cursor.enter("numeric.arithmetic.multiplier-prefix");
        let token = cursor.consume_type("numericOperatorWord")?;
        let factor = if token.raw.eq_ignore_ascii_case("twice") {
            2
        } else {
            3
        };
        let operand = recognize_primary(cursor, antecedent, event_binding, query_context)?;
        return Ok(NumericExpression::multiply(
            NumericExpression::from(factor),
            operand,
        ));
    }
    if cursor.peek().is_some_and(|raw| raw == "(") {
        require_separator(cursor, "(")?;
        cursor.enter("numeric.arithmetic.parenthesized.expression");
        let expression = recognize_sum(cursor, antecedent, event_binding, query_context)?;
        cursor.enter("numeric.arithmetic.parenthesized.close");
        require_separator(cursor, ")")?;
        return Ok(expression);
    }
    // `their power` of a distributive member subject (CR 608.2c).
    if super::distributive_member_possessive_starts(cursor) {
        let environment = super::installed_binding_environment(cursor);
        return super::recognize_environment_possessive_property(cursor, &environment);
    }
    if let Some(subject) = query_context.subject
        && super::subject_possessive_property_starts(cursor)
    {
        return super::recognize_subject_possessive_property(cursor, subject);
    }
    // `where X is its power`: without a parent subject, the possessive
    // names what the binding environment binds to `it`.
    if query_context.kind == NumericReadKind::Definition
        && query_context.subject.is_none()
        && super::environment_possessive_property_starts(cursor)
    {
        let environment = super::installed_binding_environment(cursor);
        return super::recognize_environment_possessive_property(cursor, &environment);
    }
    if matches!(
        query_context.kind,
        NumericReadKind::Query | NumericReadKind::Definition | NumericReadKind::Comparison
    ) {
        // `a number from 0 to 6 chosen at random`: a drawn integer, before
        // the literal `a` reads as one.
        if query_context.kind == NumericReadKind::Definition && super::random_integer_starts(cursor)
        {
            return super::recognize_random_integer(cursor);
        }
        // The latest random outcome (`the result`, `the number of coins
        // that came up heads`) before the generic `the number of` count.
        if query_context.kind == NumericReadKind::Definition && super::random_result_starts(cursor)
        {
            return super::recognize_random_result(cursor);
        }
        if query_context.kind.reads_definition_families()
            && super::player_numeric_fact_starts(cursor)
        {
            return super::recognize_player_numeric_fact(cursor);
        }
        if query_context.kind.reads_definition_families()
            && super::sacrificed_cost_object_property_starts(cursor)
        {
            return super::recognize_sacrificed_cost_object_property(cursor);
        }
        if query_context.kind.reads_definition_families()
            && super::greatest_property_among_starts(cursor)
        {
            return super::recognize_greatest_property_among(
                cursor,
                query_context.kind == NumericReadKind::Definition,
            );
        }
        // `your highest commander tax among your commanders` (CR 903.8).
        if query_context.kind.reads_definition_families()
            && super::highest_commander_tax_starts(cursor)
        {
            return super::recognize_highest_commander_tax(cursor);
        }
        // `the chosen number` stored as the source entered (CR 614.12).
        if query_context.kind == NumericReadKind::Comparison
            && super::entry_player_number::entry_chosen_number_starts(cursor)
        {
            return super::entry_player_number::recognize_entry_chosen_number(cursor);
        }
        // `the difference between A and B`: the absolute difference of two
        // operands of this grammar (`comparison_difference.rs`).
        if query_context.kind.reads_definition_families()
            && super::difference_between_starts(cursor)
        {
            return super::recognize_difference_between(cursor, |cursor| {
                recognize_sum(cursor, antecedent, event_binding, query_context)
            });
        }
        // `the difference`: the amount by which the preceding condition's
        // comparison holds (`comparison_difference.rs`).
        if query_context.kind == NumericReadKind::Definition
            && super::comparison_difference_starts(cursor)
        {
            return super::recognize_comparison_difference(cursor);
        }
        // `the number of times this ability has resolved this turn`: the
        // resolving ability's own record, before the collection count.
        if query_context.kind == NumericReadKind::Definition
            && super::ability_history_count_starts(cursor)
        {
            return super::recognize_ability_history_count(cursor);
        }
        // `their total power`: the total over the plural object antecedent.
        if query_context.kind.reads_definition_families()
            && super::plural_possessive_total_starts(cursor)
        {
            return super::recognize_plural_possessive_total(cursor);
        }
        if query_context.kind.reads_definition_families() && super::property_total_starts(cursor) {
            return super::recognize_property_total(
                cursor,
                query_context.kind == NumericReadKind::Definition,
            );
        }
        if query_context.kind.reads_definition_families()
            && super::number_of_count_starts(cursor)
            && !super::source_counter_count_starts(cursor)
        {
            return super::recognize_number_of_count(cursor);
        }
        if super::source_counter_count_starts(cursor) {
            return super::recognize_source_counter_count(cursor);
        }
        if query_context.kind == NumericReadKind::Definition
            && super::action_result_quantity_starts(cursor)
        {
            return super::recognize_action_result_quantity(cursor);
        }
        if query_context.kind.reads_definition_families() && devotion_starts(cursor) {
            return recognize_devotion(cursor);
        }
        // Cast records, turn history and event amounts (CR 601.2h, 119.3,
        // 120.1): definition quantities of one shared reader each.
        // `less than or equal to the amount of mana spent to cast this
        // creature`: a comparison operand too; its consumer admits it only
        // where the cast record has a value (`ComparisonRhsAdmission`).
        if query_context.kind.reads_definition_families() && super::mana_spent_amount_starts(cursor)
        {
            return super::recognize_mana_spent_to_cast_amount(cursor);
        }
        if query_context.kind == NumericReadKind::Definition {
            if super::history_life_amount_starts(cursor) {
                return super::recognize_history_life_amount(cursor);
            }
            if super::event_damage_amount_starts(cursor) {
                return super::recognize_event_damage_amount(cursor);
            }
            // `the damage dealt to you this turn` (CR 120.3): the turn's
            // damage history, not an action result or an event amount.
            if super::damage_history_amount_starts(cursor) {
                return super::recognize_damage_history_amount(cursor);
            }
            // `the damage already dealt to that player this turn`, `the
            // damage dealt to target opponent this turn`: the same history
            // of one recipient named by its identity.
            if super::damage_received_amount_starts(cursor) {
                return super::recognize_damage_received_amount(cursor);
            }
            if super::excess_damage_result_starts(cursor) {
                return super::recognize_excess_damage_result(cursor);
            }
            if super::damage_dealt_result_starts(cursor) {
                return super::recognize_damage_dealt_result(cursor);
            }
        }
    }
    if cursor
        .peek()
        .is_some_and(|word| word.eq_ignore_ascii_case("half"))
    {
        return recognize_half(cursor, antecedent, event_binding, query_context);
    }
    recognize_numeric_primary_expression(cursor, antecedent)
}

/// `half OPERAND, rounded up|down` (CR 107.1a): half of an operand of this
/// grammar, with the rounding the text states, in every consumer's slot
/// (`You lose half your life, rounded up`). The operand is a player fact
/// (`your life`), a `the number of COUNTABLE` aggregate, or any primary the
/// consumer reads. Without a stated rounding the expression is refused.
fn recognize_half(
    cursor: &mut OracleTokenCursor<'_>,
    antecedent: Option<TargetBinding>,
    event_binding: Option<EventNumericBinding>,
    query_context: NumericExpressionReadContext,
) -> MachineResult<NumericExpression> {
    cursor.enter("numeric.arithmetic.half");
    cursor.consume("half")?;
    cursor.enter("numeric.arithmetic.half.operand");
    // `half the number of cards in your library`: the same `the number of
    // COUNTABLE` aggregate every definition reads, over the zone-holder
    // domain of the shared scoped query.
    let operand = if super::number_of_count_starts(cursor) {
        super::recognize_number_of_count(cursor)?
    } else if super::acting_player_zone_starts(cursor) {
        // `half their library`: the acting player's cards in that zone.
        super::recognize_acting_player_zone(cursor)?
    } else if super::player_numeric_fact_starts(cursor) {
        super::recognize_player_numeric_fact(cursor)?
    } else if super::bound_player_life_starts(cursor) {
        // `half that player's life total`: a bound player's life fact.
        super::recognize_bound_player_life(cursor)?
    } else {
        recognize_primary(cursor, antecedent, event_binding, query_context)?
    };
    cursor.enter("numeric.arithmetic.half.rounding");
    let rounding = recognize_stated_rounding(cursor)?;
    Ok(NumericExpression::Divide {
        left: Box::new(operand),
        right: Box::new(NumericExpression::from(2)),
        rounding,
    })
}

/// `, rounded up|down` (CR 107.1a): a fraction is rounded as the text
/// says; without a stated rounding the expression is refused.
fn recognize_stated_rounding(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<NumericRounding> {
    // `... loses half their life. Round up each time.` (CR 107.1a): the
    // rounding of every half of the ability is stated once, by a later
    // sentence of the same program, which the sequence consumes.
    let stated_here = (cursor.peek() == Some(",")
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("rounded")))
        || cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("rounded"));
    if !stated_here && let Some(rounding) = deferred_rounding_after(cursor) {
        return Ok(rounding);
    }
    if cursor.peek().is_some_and(|raw| raw == ",") {
        require_separator(cursor, ",")?;
    }
    cursor.consume("rounded")?;
    match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
        Some("up") => {
            cursor.consume("up")?;
            Ok(NumericRounding::Up)
        }
        Some("down") => {
            cursor.consume("down")?;
            Ok(NumericRounding::Down)
        }
        _ => Err(cursor.fail("`rounded up` or `rounded down`")),
    }
}

/// The words of a sentence that states the rounding of every half of its
/// ability (CR 107.1a): `Round up each time.` / `Round down each time.`.
const DEFERRED_ROUNDING_WIDTH: usize = 5;

/// The rounding a `Round up|down each time.` sentence at the start of
/// `tokens` states, if one does.
fn deferred_rounding_at(
    tokens: &[crate::oracle::model::RecognizedEntity],
) -> Option<NumericRounding> {
    let words = tokens.get(..DEFERRED_ROUNDING_WIDTH)?;
    let word = |index: usize, expected: &str| words[index].raw.eq_ignore_ascii_case(expected);
    if !(word(0, "round") && word(2, "each") && word(3, "time") && words[4].raw == ".") {
        return None;
    }
    if word(1, "up") {
        Some(NumericRounding::Up)
    } else if word(1, "down") {
        Some(NumericRounding::Down)
    } else {
        None
    }
}

/// The rounding a later top-level sentence of the same ability states for
/// every half read before it (`Target player draws cards equal to half the
/// number of cards in their library and loses half their life. Round up
/// each time.`). Only a sentence that starts after a period, outside any
/// parenthetical or quoted ability, counts. Pure lookahead.
fn deferred_rounding_after(cursor: &OracleTokenCursor<'_>) -> Option<NumericRounding> {
    let tokens = cursor.token_slice(cursor.position(), usize::MAX);
    let mut depth = 0_usize;
    let mut quoted = false;
    for (index, token) in tokens.iter().enumerate() {
        match token.raw.as_str() {
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            "\"" | "\u{201c}" | "\u{201d}" => quoted = !quoted,
            _ => {}
        }
        if depth == 0
            && !quoted
            && index > 0
            && tokens[index - 1].raw == "."
            && let Some(rounding) = deferred_rounding_at(&tokens[index..])
        {
            return Some(rounding);
        }
    }
    None
}

/// True at a `Round up|down each time.` sentence (CR 107.1a): the
/// sequence consumes it after the sentences whose halves it rounds.
pub(in crate::oracle::canonical) fn deferred_rounding_sentence_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    deferred_rounding_at(cursor.token_slice(cursor.position(), usize::MAX)).is_some()
}

/// Consumes a `Round up|down each time.` sentence and returns its rounding.
pub(in crate::oracle::canonical) fn recognize_deferred_rounding_sentence(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericRounding> {
    cursor.enter("numeric.rounding.deferred-sentence");
    let rounding = deferred_rounding_at(cursor.token_slice(cursor.position(), usize::MAX))
        .ok_or_else(|| cursor.fail("`Round up each time.` or `Round down each time.`"))?;
    cursor.advance_to(cursor.position() + DEFERRED_ROUNDING_WIDTH)?;
    Ok(rounding)
}

pub(in crate::oracle::canonical) fn devotion_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    ["your", "devotion", "to"]
        .iter()
        .enumerate()
        .all(|(offset, word)| {
            cursor
                .peek_ahead(offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
}

/// The colors a devotion count reads (CR 700.5, 700.5a): written colors, or
/// `that color`, the color an enclosing choice binds. Only a parent that
/// owns that choice can accept the second form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum DevotionColors {
    Written(Vec<crate::oracle::characteristic_vocabulary::CardColor>),
    ChosenColor,
}

/// The one reader of the devotion phrase:
///
/// ```text
/// Devotion := "your" "devotion" "to" ("that" "color" | COLOR ("and" COLOR)*)
/// ```
///
/// An `and` that is not followed by a color is left to the enclosing frame.
pub(in crate::oracle::canonical) fn recognize_devotion_colors(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<DevotionColors> {
    use crate::oracle::characteristic_vocabulary::lookup_card_color;
    cursor.enter("numeric.devotion");
    cursor.consume_phrase(&["your", "devotion", "to"])?;
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("color"))
    {
        cursor.enter("numeric.devotion.chosen-color");
        cursor.consume_phrase(&["that", "color"])?;
        return Ok(DevotionColors::ChosenColor);
    }
    let mut colors = Vec::new();
    loop {
        cursor.enter("numeric.devotion.color");
        let color = cursor
            .peek()
            .and_then(lookup_card_color)
            .ok_or_else(|| cursor.fail("a color"))?;
        cursor.require(!colors.contains(&color), "distinct devotion colors")?;
        colors.push(color);
        let raw = cursor.peek().unwrap_or_default().to_string();
        cursor.consume(&raw)?;
        let continues = cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("and"))
            && cursor.peek_ahead(1).and_then(lookup_card_color).is_some();
        if !continues {
            break;
        }
        cursor.consume("and")?;
    }
    Ok(DevotionColors::Written(colors))
}

/// `your devotion to COLOR ("and" COLOR)*` as a numeric expression: one
/// count over a non-empty set of distinct written colors. `that color` has
/// no binding here; the chosen-color production that binds it reads the
/// same phrase through `recognize_devotion_colors`.
fn recognize_devotion(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<NumericExpression> {
    match recognize_devotion_colors(cursor)? {
        DevotionColors::Written(colors) => Ok(NumericExpression::Devotion(colors)),
        DevotionColors::ChosenColor => Err(cursor.fail(
            "a written devotion color, or a production whose own color choice binds `that color`",
        )),
    }
}

fn peek_operator(cursor: &OracleTokenCursor<'_>) -> MachineResult<Option<ArithmeticOperator>> {
    let Some(token) = cursor.peek_token() else {
        return Ok(None);
    };
    let normalized = token.raw.to_ascii_lowercase();
    let operator = match normalized.as_str() {
        "+" | "plus" => ArithmeticOperator::Add,
        "-" | "−" | "minus" => ArithmeticOperator::Subtract,
        "*" | "times" | "multiplied" => ArithmeticOperator::Multiply,
        "/" | "divided" => ArithmeticOperator::Divide,
        _ => return Ok(None),
    };
    let expected_type = if matches!(normalized.as_str(), "+" | "-" | "−" | "*" | "/") {
        "separator"
    } else {
        "numericOperatorWord"
    };
    cursor.require(
        token.token_type == expected_type,
        "a lexically typed arithmetic operator",
    )?;
    Ok(Some(operator))
}

fn consume_operator(
    cursor: &mut OracleTokenCursor<'_>,
    operator: ArithmeticOperator,
) -> MachineResult<()> {
    cursor.enter("numeric.arithmetic.operator");
    match operator {
        ArithmeticOperator::Add => consume_one_of(cursor, &["+", "plus"]),
        ArithmeticOperator::Subtract => consume_one_of(cursor, &["-", "−", "minus"]),
        ArithmeticOperator::Multiply => {
            if cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("multiplied"))
            {
                cursor.consume_phrase(&["multiplied", "by"])
            } else {
                consume_one_of(cursor, &["*", "times"])
            }
        }
        ArithmeticOperator::Divide => {
            if cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("divided"))
            {
                cursor.consume_phrase(&["divided", "by"])
            } else {
                consume_one_of(cursor, &["/"])
            }
        }
    }
}

fn consume_one_of(cursor: &mut OracleTokenCursor<'_>, expected: &[&str]) -> MachineResult<()> {
    let raw = cursor
        .peek()
        .ok_or_else(|| cursor.fail("an arithmetic operator"))?
        .to_string();
    cursor.require(
        expected
            .iter()
            .any(|candidate| raw.eq_ignore_ascii_case(candidate)),
        "an arithmetic operator accepted at this precedence",
    )?;
    cursor.consume(&raw)
}

fn recognize_optional_rounding(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<NumericRounding> {
    cursor.enter("numeric.arithmetic.division.rounding-or-complete");
    let comma_before_rounding = cursor.peek().is_some_and(|raw| raw == ",")
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("rounded"));
    if comma_before_rounding {
        cursor.consume(",")?;
    }
    if !cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("rounded"))
    {
        // Comprehensive Rules 107.1b rounds integer division down unless the
        // effect explicitly says otherwise. Retain that policy in the typed
        // expression so the canonical IR never emits an implicit rounding
        // contract.
        return Ok(NumericRounding::Down);
    }
    cursor.enter("numeric.arithmetic.division.rounding");
    let rounded = cursor.consume_type("roundingWord")?;
    cursor.require(
        rounded.raw.eq_ignore_ascii_case("rounded"),
        "the `rounded` arithmetic qualifier",
    )?;
    cursor.enter("numeric.arithmetic.division.rounding-direction");
    let direction = cursor
        .peek()
        .ok_or_else(|| cursor.fail("`up` or `down` after `rounded`"))?
        .to_string();
    let policy = if direction.eq_ignore_ascii_case("up") {
        NumericRounding::Up
    } else if direction.eq_ignore_ascii_case("down") {
        NumericRounding::Down
    } else {
        return Err(cursor.fail("`up` or `down` after `rounded`"));
    };
    cursor.consume(&direction)?;
    Ok(policy)
}

fn require_separator(cursor: &mut OracleTokenCursor<'_>, raw: &str) -> MachineResult<()> {
    let token = cursor
        .peek_token()
        .ok_or_else(|| cursor.fail("a parenthesis token"))?;
    cursor.require(
        token.raw == raw && token.token_type == "separator",
        "a lexically typed parenthesis token",
    )?;
    cursor.consume(raw)
}

#[cfg(test)]
#[path = "arithmetic_expression_tests.rs"]
mod tests;
