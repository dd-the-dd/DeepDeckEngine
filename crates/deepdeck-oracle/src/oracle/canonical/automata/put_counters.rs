use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    CounterChangeDirection, EffectRecognitionContext, NumericAtom, NumericExpression,
    PutCountersOnObjectEffectNode, recognize_counter_name, recognize_numeric_atom,
    recognize_source_cast_x_numeric_expression, recognize_that_many_event_value,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PutCountersState {
    Action,
    Count,
    CounterKind,
    CounterNoun,
    Relation,
    Permanent,
    Complete,
}

#[derive(Default)]
struct PutCountersMemory {
    permanent: Option<super::PermanentOperandNode>,
    counter: Option<crate::oracle::counter_name::CounterName>,
    count: Option<NumericExpression>,
    kinds: CounterKindsNode,
    members: Option<super::ObjectControllerScope>,
    /// `a number of KIND counters ... equal to AMOUNT`: the count is the
    /// shared `equal to` amount, written after the noun or the object.
    equal_amount: bool,
}

/// True at a bare plural `KIND counters` with no count of its own (`put
/// +1/+1 counters on it equal to its power`): the elided `a number of`, whose
/// amount is the later `equal to` phrase (the same quantity, CR 122.1).
fn bare_plural_counters_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let mut probe = cursor.clone();
    recognize_counter_name(&mut probe).is_ok()
        && probe
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("counters"))
}

/// One `COUNT KIND counter(s)` placement of a counter action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CounterPlacementNode {
    pub counter: crate::oracle::counter_name::CounterName,
    pub count: NumericExpression,
}

/// The counter kinds one counter action places besides its `counter` /
/// `count` pair (CR 122.1). The object operand is read once and shared.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CounterKindsNode {
    /// Exactly `count` `counter` counters.
    #[default]
    Single,
    /// `a +1/+1 counter and a flying counter on X`: the first pair, then
    /// each listed pair, all placed on the same object(s).
    Listed(Vec<CounterPlacementNode>),
    /// `your choice of a flying counter or a hexproof counter on X`: the
    /// controller chooses one placement among the first pair and these
    /// while the action resolves (CR 608.2d); only that one is placed.
    ChosenAmong(Vec<CounterPlacementNode>),
    /// `each kind of counter on X` (CR 701.10e): every kind present on the
    /// object, each in the number of the recipient-relative count. The
    /// node's own `counter` only spells the quantifier.
    EachPresent,
}

impl CounterKindsNode {
    pub(in crate::oracle::canonical) fn is_single(&self) -> bool {
        matches!(self, Self::Single)
    }
}

/// True at `your choice of`: the head of a choice among counter kinds.
pub(in crate::oracle::canonical) fn counter_kind_choice_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    ["your", "choice", "of"]
        .iter()
        .enumerate()
        .all(|(offset, word)| {
            cursor
                .peek_ahead(offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
}

/// `counter` agrees with a literal one, `counters` with any other count.
fn counter_noun_for(count: &NumericExpression) -> &'static str {
    if matches!(count, NumericExpression::Atom(NumericAtom::Integer(1))) {
        "counter"
    } else {
        "counters"
    }
}

/// `COUNT KIND counter(s)`: one complete placement with its own noun.
fn recognize_counter_placement(
    cursor: &mut OracleTokenCursor<'_>,
    context: &EffectRecognitionContext,
) -> MachineResult<CounterPlacementNode> {
    cursor.enter("effect.put-counters.listed.count");
    let count = recognize_counter_count(cursor, context)?;
    cursor.enter("effect.put-counters.listed.kind");
    let counter = recognize_counter_name(cursor)?;
    cursor.enter("effect.put-counters.listed.noun");
    cursor.consume(counter_noun_for(&count))?;
    Ok(CounterPlacementNode { counter, count })
}

/// `, COUNT KIND counter(s)[,] and COUNT KIND counter(s)` after the first
/// placement: a coordinated list of further placements on the same object.
/// The list ends before `on`; every member has its own count and noun.
fn recognize_listed_counter_placements(
    cursor: &mut OracleTokenCursor<'_>,
    context: &EffectRecognitionContext,
) -> MachineResult<Vec<CounterPlacementNode>> {
    let mut placements = Vec::new();
    loop {
        cursor.enter("effect.put-counters.listed.connector");
        let comma = cursor.peek() == Some(",");
        if comma {
            cursor.consume(",")?;
        }
        let conjunction = cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("and"));
        if conjunction {
            cursor.consume("and")?;
        }
        cursor.require(
            comma || conjunction,
            "`,` or `and` between counter placements",
        )?;
        placements.push(recognize_counter_placement(cursor, context)?);
        if conjunction {
            return Ok(placements);
        }
    }
}

/// One option's counter kind inside `your choice of`. A kind written before
/// its own `counter(s)` noun is the lexer's resolved counter name; a kind
/// that shares the list's final noun (`a +1/+1, first strike, or trample
/// counter`) is read by the shared counter-name reader in its shared-noun
/// mode, with the lexer's token-class check.
fn recognize_choice_counter_name(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<crate::oracle::counter_name::CounterName> {
    let boundary = |raw: &str| raw == "," || raw.eq_ignore_ascii_case("or");
    let noun =
        |raw: &str| raw.eq_ignore_ascii_case("counter") || raw.eq_ignore_ascii_case("counters");
    let own_noun = (0..8)
        .map_while(|offset| cursor.peek_ahead(offset))
        .find(|raw| boundary(raw) || noun(raw))
        .is_some_and(noun);
    if own_noun {
        return recognize_counter_name(cursor);
    }
    cursor.enter("effect.put-counters.choice.shared-noun-kind");
    super::recognize_counter_name_sharing_noun(cursor)
}

/// `your choice of OPTION (, OPTION)* [,] or OPTION`: each option is
/// `[COUNT] KIND [counter(s)]`. An option without a count keeps the count
/// before it; an option without its noun shares the noun of the last one
/// (`a +1/+1, first strike, vigilance, or menace counter`), so every option
/// before a nounless one is nounless too. The kinds are distinct.
fn recognize_counter_kind_choice(
    cursor: &mut OracleTokenCursor<'_>,
    context: &EffectRecognitionContext,
) -> MachineResult<Vec<CounterPlacementNode>> {
    cursor.enter("effect.put-counters.choice.head");
    cursor.consume_phrase(&["your", "choice", "of"])?;
    let mut options: Vec<CounterPlacementNode> = Vec::new();
    let mut nouns = Vec::new();
    let mut count: Option<NumericExpression> = None;
    loop {
        cursor.enter("effect.put-counters.choice.option");
        let counted = count.is_none()
            || cursor.peek().is_some_and(|raw| {
                raw.eq_ignore_ascii_case("a")
                    || raw.eq_ignore_ascii_case("an")
                    || raw.eq_ignore_ascii_case("that")
            })
            || recognize_numeric_atom(&mut cursor.clone()).is_ok();
        if counted {
            count = Some(recognize_counter_count(cursor, context)?);
        }
        let option_count = cursor.require_value(count.clone(), "a counter quantity")?;
        cursor.enter("effect.put-counters.choice.kind");
        let counter = recognize_choice_counter_name(cursor)?;
        cursor.require(
            !options.iter().any(|option| option.counter == counter),
            "distinct counter kinds to choose among",
        )?;
        let has_noun = cursor.peek().is_some_and(|raw| {
            raw.eq_ignore_ascii_case("counter") || raw.eq_ignore_ascii_case("counters")
        });
        if has_noun {
            cursor.enter("effect.put-counters.choice.noun");
            cursor.consume(counter_noun_for(&option_count))?;
        }
        nouns.push(has_noun);
        options.push(CounterPlacementNode {
            counter,
            count: option_count,
        });
        cursor.enter("effect.put-counters.choice.connector");
        let comma = cursor.peek() == Some(",");
        if comma {
            cursor.consume(",")?;
        }
        if cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("or"))
        {
            cursor.consume("or")?;
            // The last option, then the list is complete.
            cursor.enter("effect.put-counters.choice.last");
            let counted = cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("a") || raw.eq_ignore_ascii_case("an"))
                || recognize_numeric_atom(&mut cursor.clone()).is_ok();
            if counted {
                count = Some(recognize_counter_count(cursor, context)?);
            }
            let option_count = cursor.require_value(count.clone(), "a counter quantity")?;
            let counter = recognize_counter_name(cursor)?;
            cursor.require(
                !options.iter().any(|option| option.counter == counter),
                "distinct counter kinds to choose among",
            )?;
            cursor.enter("effect.put-counters.choice.noun");
            cursor.consume(counter_noun_for(&option_count))?;
            options.push(CounterPlacementNode {
                counter,
                count: option_count,
            });
            // A shared noun closes the whole list: the options before the
            // last one all lack their own noun, or all have it.
            cursor.require(
                nouns.iter().all(|noun| *noun) || nouns.iter().all(|noun| !*noun),
                "one noun per option or one noun shared by all options",
            )?;
            cursor.require(options.len() >= 2, "at least two counter kinds")?;
            return Ok(options);
        }
        cursor.require(comma, "`,` or `or` between counter kinds")?;
    }
}

/// `your choice of OPTION ... or OPTION` outside an effect program (an entry
/// replacement, CR 614.1c): the same typed choice among counter placements,
/// read with no program context, so every option count is a literal, an
/// article, X or the shared arithmetic of those.
pub(in crate::oracle::canonical) fn recognize_counter_placement_choice(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Vec<CounterPlacementNode>> {
    recognize_counter_kind_choice(cursor, &EffectRecognitionContext::default())
}

/// A structural pre-claim that commits only after `put`, a plausible numeric
/// head, at least one resolved name part, and `counter(s)` have been observed.
/// The owning machine remains responsible for number agreement and the rest
/// of the effect, so malformed committed phrases retain precise diagnostics.
pub(in crate::oracle::canonical) fn claims_put_counters_effect(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let mut probe = cursor.clone();
    if crate::oracle::canonical::automata::consume_lemma(
        &mut probe,
        crate::oracle::canonical::automata::VerbLemma::Put,
        crate::oracle::canonical::automata::VerbAgreement::Base,
    )
    .is_err()
    {
        return false;
    }
    // `put your choice of COUNT KIND ...`: a choice among counter kinds;
    // `put a number of KIND counters ... equal to AMOUNT`.
    if counter_kind_choice_starts(&probe)
        || super::deferred_quantity_starts(&probe)
        || bare_plural_counters_starts(&probe)
    {
        return true;
    }
    if recognize_counter_count(&mut probe, &EffectRecognitionContext::default()).is_err()
        || recognize_counter_name(&mut probe).is_err()
    {
        return false;
    }
    probe.peek().is_some_and(|raw| {
        raw.eq_ignore_ascii_case("counter") || raw.eq_ignore_ascii_case("counters")
    })
}

fn recognize_counter_count(
    cursor: &mut OracleTokenCursor<'_>,
    context: &EffectRecognitionContext,
) -> MachineResult<NumericExpression> {
    if context.source_cast_x
        && cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("x") || raw.eq_ignore_ascii_case("half"))
    {
        return recognize_source_cast_x_numeric_expression(cursor);
    }

    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("that"))
    {
        // `that many`: the quantity bound by the enclosing triggering event.
        return recognize_that_many_event_value(cursor, None);
    }

    // `twice X`, `twice that many`: the shared arithmetic multiplier owns
    // the count; its operand keeps its own producer (CR 107.3).
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("twice") || raw.eq_ignore_ascii_case("thrice"))
    {
        cursor.enter("effect.put-counters.multiplied-count");
        return super::recognize_numeric_expression(cursor, None);
    }

    let atom = if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("a") || raw.eq_ignore_ascii_case("an"))
    {
        let article = cursor
            .peek()
            .ok_or_else(|| cursor.fail("a positive counter quantity"))?
            .to_string();
        cursor.consume(&article)?;
        NumericAtom::Integer(1)
    } else {
        recognize_numeric_atom(cursor)?
    };
    cursor.require(
        !matches!(atom, NumericAtom::Integer(value) if value <= 0),
        "a positive counter quantity",
    )?;
    // `an additional +1/+1 counter`: the placement is an instruction of its
    // own, added to an earlier one; the word changes no quantity.
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("additional"))
    {
        cursor.enter("effect.put-counters.additional");
        cursor.consume("additional")?;
    }
    Ok(NumericExpression::Atom(atom))
}

/// The object a counter is put on: the shared permanent operand (a target,
/// the source, a bound reference, a collection), or a permanent the acting
/// player chooses while the action resolves (`on a creature you control`,
/// CR 608.2d), which is never a target and cannot make the action fizzle.
fn recognize_counter_recipient(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<super::PermanentOperandNode> {
    if super::chosen_permanent_operand_starts(cursor) {
        cursor.enter("effect.put-counters.permanent.chosen");
        return super::recognize_chosen_permanent_operand(cursor)
            .map(super::PermanentOperandNode::Chosen);
    }
    super::recognize_contextual_permanent_operand(cursor, name_links, name_failure, context)
}

/// `you control` / `you don't control` right after a restated set (`each of
/// those creatures you don't control`): the members the action applies to.
/// Only a bound reference is restated; any other operand owns its controller
/// clause itself.
fn recognize_member_controller(
    cursor: &mut OracleTokenCursor<'_>,
    permanent: Option<&super::PermanentOperandNode>,
) -> MachineResult<Option<super::ObjectControllerScope>> {
    if !matches!(
        permanent,
        Some(super::PermanentOperandNode::BoundReference(_))
    ) {
        return Ok(None);
    }
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.replace('\u{2019}', "'").eq_ignore_ascii_case(expected))
    };
    let (scope, width) = if word(0, "you") && word(1, "don't") && word(2, "control") {
        (super::ObjectControllerScope::NotAbilityController, 3)
    } else if word(0, "you") && word(1, "control") {
        (super::ObjectControllerScope::AbilityController, 2)
    } else {
        return Ok(None);
    };
    cursor.enter("effect.put-counters.member-controller");
    cursor.advance_to(cursor.position() + width)?;
    Ok(Some(scope))
}

/// Recognizes one independent `put COUNT COUNTER counters on PERMANENT-OPERAND` effect
/// with exactly one counter kind: the contract of parents whose own lowering
/// reads one `counter`/`count` pair. A listed or chosen kind fails here,
/// explicitly, instead of being dropped by such a parent.
pub(in crate::oracle::canonical) fn recognize_put_counters_effect(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<PutCountersOnObjectEffectNode> {
    let node = recognize_put_counter_placements_effect(cursor, name_links, name_failure, context)?;
    cursor.enter("effect.put-counters.kinds-support");
    cursor.require(
        node.kinds.is_single(),
        "one counter kind for this parent (listed or chosen kinds are read by the effect sequence)",
    )?;
    cursor.require(
        node.members.is_none(),
        "every member of the set for this parent (a member controller is read by the effect sequence)",
    )?;
    Ok(node)
}

/// Recognizes one `put PLACEMENTS on PERMANENT-OPERAND` effect: one
/// placement, a coordinated list of placements (`a +1/+1 counter and a
/// flying counter`) or a choice among kinds (`your choice of a flying
/// counter or a hexproof counter`). Numeric provenance and source anaphora
/// are injected by the ability parent, while this machine owns only counter
/// placement syntax. The effect sequence lowers every `CounterKindsNode`.
pub(in crate::oracle::canonical) fn recognize_put_counter_placements_effect(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<PutCountersOnObjectEffectNode> {
    let mut state = PutCountersState::Action;
    let mut memory = PutCountersMemory::default();
    loop {
        state = match state {
            PutCountersState::Action => {
                cursor.enter("effect.put-counters.action");
                crate::oracle::canonical::automata::consume_lemma(
                    cursor,
                    crate::oracle::canonical::automata::VerbLemma::Put,
                    crate::oracle::canonical::automata::VerbAgreement::Base,
                )?;
                PutCountersState::Count
            }
            PutCountersState::Count => {
                cursor.enter("effect.put-counters.count");
                if counter_kind_choice_starts(cursor) {
                    // `your choice of`: the options are complete placements;
                    // the first is the node's own pair, the rest the choice.
                    let mut options = recognize_counter_kind_choice(cursor, context)?.into_iter();
                    let first = options
                        .next()
                        .ok_or_else(|| cursor.fail("a first counter option"))?;
                    memory.counter = Some(first.counter);
                    memory.count = Some(first.count);
                    memory.kinds = CounterKindsNode::ChosenAmong(options.collect());
                    PutCountersState::Relation
                } else if super::deferred_quantity_starts(cursor) {
                    // `a number of KIND counters`: the shared deferred
                    // quantity; the amount follows after the noun or the
                    // recipient.
                    cursor.enter("quantity-slot.deferred.determiner");
                    cursor.consume_phrase(&["a", "number", "of"])?;
                    memory.equal_amount = true;
                    PutCountersState::CounterKind
                } else if bare_plural_counters_starts(cursor) {
                    // `KIND counters ... equal to AMOUNT`: the elided count.
                    memory.equal_amount = true;
                    PutCountersState::CounterKind
                } else {
                    memory.count = Some(recognize_counter_count(cursor, context)?);
                    PutCountersState::CounterKind
                }
            }
            PutCountersState::CounterKind => {
                cursor.enter("effect.put-counters.kind");
                memory.counter = Some(recognize_counter_name(cursor)?);
                PutCountersState::CounterNoun
            }
            PutCountersState::CounterNoun => {
                cursor.enter("effect.put-counters.noun");
                let noun = if matches!(
                    memory.count.as_ref(),
                    Some(NumericExpression::Atom(NumericAtom::Integer(1)))
                ) {
                    "counter"
                } else {
                    "counters"
                };
                cursor.consume(noun)?;
                if memory.equal_amount
                    && cursor
                        .peek()
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("equal"))
                {
                    // `a number of KIND counters equal to AMOUNT on X`.
                    memory.count = Some(super::recognize_postposed_equal_amount(cursor, None)?);
                }
                PutCountersState::Relation
            }
            PutCountersState::Relation => {
                if memory.kinds.is_single()
                    && (cursor.peek() == Some(",")
                        || cursor
                            .peek()
                            .is_some_and(|raw| raw.eq_ignore_ascii_case("and")))
                {
                    // `a +1/+1 counter and a flying counter on X`: further
                    // placements share the one object operand below.
                    memory.kinds = CounterKindsNode::Listed(recognize_listed_counter_placements(
                        cursor, context,
                    )?);
                }
                cursor.enter("effect.put-counters.relation");
                cursor.consume("on")?;
                PutCountersState::Permanent
            }
            PutCountersState::Permanent => {
                cursor.enter("effect.put-counters.permanent");
                memory.permanent = Some(recognize_counter_recipient(
                    cursor,
                    name_links,
                    name_failure,
                    context,
                )?);
                memory.members = recognize_member_controller(cursor, memory.permanent.as_ref())?;
                if memory.equal_amount && memory.count.is_none() {
                    // `a number of KIND counters on X equal to AMOUNT`.
                    memory.count = Some(super::recognize_postposed_equal_amount(cursor, None)?);
                }
                PutCountersState::Complete
            }
            PutCountersState::Complete => {
                cursor.enter("effect.put-counters.complete");
                return Ok(PutCountersOnObjectEffectNode {
                    permanent: cursor
                        .require_value(memory.permanent, "a typed permanent operand")?,
                    counter: cursor.require_value(memory.counter, "a counter kind")?,
                    count: cursor.require_value(memory.count, "a counter count")?,
                    direction: CounterChangeDirection::Put,
                    kinds: memory.kinds,
                    members: memory.members,
                });
            }
        };
    }
}

/// `each kind of counter` at the cursor, the quantified counter kind of a
/// doubling; consumed whole or not at all.
fn recognize_each_kind_of_counter(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<crate::oracle::counter_name::CounterName>> {
    let quantified = ["each", "kind", "of", "counter"]
        .iter()
        .enumerate()
        .all(|(offset, word)| {
            cursor
                .peek_ahead(offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        });
    if !quantified {
        return Ok(None);
    }
    cursor.consume_phrase(&["each", "kind", "of", "counter"])?;
    Ok(crate::oracle::counter_name::CounterName::from_parts([
        "each", "kind",
    ]))
}

/// `double the number of COUNTER counters on PERMANENT-OPERAND`, `double the
/// number of each kind of counter on PERMANENT-OPERAND` (CR 701.10e):
/// the doubled object is given as many counters of that kind as it already
/// has. The keyword action is a typed expansion into the ordinary
/// counter-placement action whose count is the recipient's own counter count;
/// the permanent operand is the same child `put ... on` reads.
pub(in crate::oracle::canonical) fn recognize_double_counters_effect(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<PutCountersOnObjectEffectNode> {
    cursor.enter("effect.double.action");
    cursor.consume("double")?;
    cursor.enter("effect.double.quantity");
    cursor.require(
        cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("the"))
            && cursor
                .peek_ahead(1)
                .is_some_and(|raw| raw.eq_ignore_ascii_case("number")),
        "`the number of` counters; doubling power, toughness, life or mana needs its own typed expansion",
    )?;
    cursor.consume_phrase(&["the", "number", "of"])?;
    cursor.enter("effect.double.counter-kind");
    let (counter, kinds) = match recognize_each_kind_of_counter(cursor)? {
        Some(quantifier) => (quantifier, CounterKindsNode::EachPresent),
        None => {
            let counter = recognize_counter_name(cursor)?;
            cursor.enter("effect.double.counter-noun");
            cursor.consume("counters")?;
            (counter, CounterKindsNode::Single)
        }
    };
    cursor.enter("effect.double.relation");
    cursor.consume("on")?;
    cursor.enter("effect.double.permanent");
    let permanent =
        super::recognize_contextual_permanent_operand(cursor, name_links, name_failure, context)?;
    Ok(PutCountersOnObjectEffectNode {
        permanent,
        count: NumericExpression::CountersOnRecipient {
            counter: counter.clone(),
        },
        counter,
        direction: CounterChangeDirection::Put,
        kinds,
        members: None,
    })
}

/// True when `move COUNT [KIND] counter(s) from ...` starts here.
pub(in crate::oracle::canonical) fn claims_move_counters_effect(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let mut probe = cursor.clone();
    if crate::oracle::canonical::automata::consume_lemma(
        &mut probe,
        crate::oracle::canonical::automata::VerbLemma::Move,
        crate::oracle::canonical::automata::VerbAgreement::Base,
    )
    .is_err()
    {
        return false;
    }
    (0..4).any(|offset| {
        probe.peek_ahead(offset).is_some_and(|raw| {
            raw.eq_ignore_ascii_case("counter") || raw.eq_ignore_ascii_case("counters")
        })
    })
}

/// `move COUNT KIND counter(s) from PERMANENT-OPERAND onto PERMANENT-OPERAND`
/// (CR 122.5): the removal reads exactly the `remove ... from` children; the
/// destination is the permanent operand `put ... on` reads.
pub(in crate::oracle::canonical) fn recognize_move_counters_effect(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<super::MoveCountersEffectNode> {
    cursor.enter("effect.move-counters.action");
    crate::oracle::canonical::automata::consume_lemma(
        cursor,
        crate::oracle::canonical::automata::VerbLemma::Move,
        crate::oracle::canonical::automata::VerbAgreement::Base,
    )?;
    let removal = recognize_counters_from(cursor, name_links, name_failure, context)?;
    cursor.enter("effect.move-counters.destination-relation");
    cursor.consume("onto")?;
    cursor.enter("effect.move-counters.destination");
    let destination =
        super::recognize_contextual_permanent_operand(cursor, name_links, name_failure, context)?;
    Ok(super::MoveCountersEffectNode {
        removal,
        destination,
    })
}

/// True when `remove COUNT [KIND] counter(s) from ...` starts here: the
/// `remove` lemma of the verb lexicon in its counters-from frame.
pub(in crate::oracle::canonical) fn claims_remove_counters_effect(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let mut probe = cursor.clone();
    if crate::oracle::canonical::automata::consume_lemma(
        &mut probe,
        crate::oracle::canonical::automata::VerbLemma::Remove,
        crate::oracle::canonical::automata::VerbAgreement::Base,
    )
    .is_err()
    {
        return false;
    }
    // `remove them`, `remove all of them`: a restated counter set, claimed
    // so that a missing antecedent fails at the removal's own state.
    counter_set_anaphor_width(&probe, 0).is_some()
        || (0..4).any(|offset| {
            probe.peek_ahead(offset).is_some_and(|raw| {
                raw.eq_ignore_ascii_case("counter") || raw.eq_ignore_ascii_case("counters")
            })
        })
}

/// True at `put its counters`, `put those counters` or `put this NOUN's
/// counters`: the counters of a bound object, with no count of their own.
pub(in crate::oracle::canonical) fn counter_copy_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    if !super::lemma_at(cursor, super::VerbLemma::Put, super::VerbAgreement::Base) {
        return false;
    }
    ((word(1, "its") || word(1, "those")) && word(2, "counters"))
        || (word(1, "this")
            && cursor
                .peek_ahead(2)
                .is_some_and(super::registered_possessive_object)
            && word(3, "counters"))
}

/// `put its|those|this NOUN's counters on PERMANENT-OPERAND`: as many
/// counters of each kind as the possessed object has, or had as it last
/// existed (CR 608.2h), are put on the operand. `its` and `those` name the
/// object the one possessive resolver binds (the clause subject, the
/// program's antecedent, else the event's subject); `this NOUN's` the
/// ability's source. A counter kind is not read: every kind is put.
pub(in crate::oracle::canonical) fn recognize_put_object_counters_effect(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<super::LocalEffectNode> {
    cursor.enter("effect.put-object-counters.action");
    crate::oracle::canonical::automata::consume_lemma(
        cursor,
        crate::oracle::canonical::automata::VerbLemma::Put,
        crate::oracle::canonical::automata::VerbAgreement::Base,
    )?;
    cursor.enter("effect.put-object-counters.source");
    let source = if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("this"))
    {
        let noun = cursor.peek_ahead(1).unwrap_or_default().to_owned();
        cursor.consume("this")?;
        cursor.consume(&noun)?;
        super::PermanentEffectReference::Source(super::LocalObjectReference::SourceSelf)
    } else {
        let pronoun = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&pronoun)?;
        let environment = super::installed_binding_environment(cursor);
        super::resolve_possessive_antecedent(&environment)
            .map_err(|expected| cursor.fail(expected))?
    };
    cursor.enter("effect.put-object-counters.noun");
    cursor.consume("counters")?;
    cursor.enter("effect.put-object-counters.relation");
    cursor.consume("on")?;
    cursor.enter("effect.put-object-counters.recipient");
    let targets =
        super::recognize_contextual_permanent_operand(cursor, name_links, name_failure, context)?;
    Ok(super::LocalEffectNode::PermanentKeywordAction(
        super::PermanentKeywordActionNode {
            action: super::PermanentKeywordAction::PutCountersOf(source),
            targets,
            quantity: None,
        },
    ))
}

/// How many counters of any kinds an unnamed removal takes (CR 122.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum UnnamedCounterRemoval {
    /// `all counters`: every counter of every kind.
    Every,
    /// `up to N counters`: at most N, the action's quantity.
    UpTo,
    /// `any number of counters`.
    AnyNumber,
}

/// The counters of one kind on one permanent that a preposed sentence
/// condition restates (`if there are seven or more time counters on it`,
/// `if it has eight or more night counters on it`, CR 122.1): the
/// antecedent of `those counters`, `them`, `all of them` and `them all` in
/// the actions that condition gates (CR 608.2c). The condition proves the
/// set is nonempty when the gated actions resolve; the actions act on every
/// counter of that kind the holder then has (CR 122.8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct RestatedCounterSet {
    pub holder: super::PermanentEffectReference,
    pub counter: crate::oracle::counter_name::CounterName,
}

/// The one counter set a preposed sentence condition restates: exactly one
/// positive atom of the condition tests that a referenced permanent has at
/// least one counter of a named kind. A negated or disjunctive test proves
/// no set; two such atoms compete and publish none, so a later `those
/// counters` fails at its own state instead of choosing one.
pub(in crate::oracle::canonical) fn restated_counter_set(
    condition: &super::ConditionNode,
) -> Option<RestatedCounterSet> {
    fn collect(condition: &super::ConditionNode, found: &mut Vec<RestatedCounterSet>) {
        match condition {
            super::BooleanConditionNode::Atom(super::ConditionAtom::ObjectSatisfies(node)) => {
                let super::ConditionObjectReference::Permanent(holder) = node.object else {
                    return;
                };
                if let super::ObjectPredicate::HasCounter(super::CounterPresence {
                    counter: Some(counter),
                    minimum,
                    ..
                }) = &node.predicate
                    && *minimum >= 1
                {
                    found.push(RestatedCounterSet {
                        holder,
                        counter: counter.clone(),
                    });
                }
            }
            super::BooleanConditionNode::And(operands) => {
                operands.iter().for_each(|operand| collect(operand, found));
            }
            // A negation or an alternative proves no counter on the holder.
            super::BooleanConditionNode::Atom(_)
            | super::BooleanConditionNode::Or(_)
            | super::BooleanConditionNode::Not(_) => {}
        }
    }
    let mut found = Vec::new();
    collect(condition, &mut found);
    match found.as_slice() {
        [set] => Some(set.clone()),
        _ => None,
    }
}

/// The width of a counter-set anaphor at `offset`: `those counters`, `them
/// all`, `all of them` or `them`, closed by a clause boundary. Lexical
/// lookahead only.
fn counter_set_anaphor_width(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<usize> {
    let word = |at: usize, expected: &str| {
        cursor
            .peek_ahead(offset + at)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    let width = if word(0, "those") && word(1, "counters") {
        2
    } else if word(0, "all") && word(1, "of") && word(2, "them") {
        3
    } else if word(0, "them") && word(1, "all") {
        2
    } else if word(0, "them") {
        1
    } else {
        return None;
    };
    // The anaphor is the whole operand: `remove them from combat` names
    // objects, not counters, and is never claimed here.
    let closes = cursor.peek_ahead(offset + width).is_none_or(|raw| {
        [",", ".", ";", "and", "then"]
            .iter()
            .any(|boundary| raw.eq_ignore_ascii_case(boundary))
    });
    closes.then_some(width)
}

/// True at `remove those counters|them|all of them|them all`: the shared
/// `remove` verb whose operand restates a counter set.
fn restated_counter_removal_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let mut probe = cursor.clone();
    crate::oracle::canonical::automata::consume_lemma(
        &mut probe,
        crate::oracle::canonical::automata::VerbLemma::Remove,
        crate::oracle::canonical::automata::VerbAgreement::Base,
    )
    .is_ok()
        && counter_set_anaphor_width(&probe, 0).is_some()
}

/// `remove those counters|them|all of them|them all` (CR 122.8): every
/// counter of the restated kind its holder has is removed, the same removal
/// as `remove all KIND counters from HOLDER`. The antecedent is the counter
/// set the enclosing program published from the preposed condition of the
/// gated sentence (`EffectRecognitionContext::restated_counter_set`);
/// without it the anaphor fails here, never guessing a kind or a holder.
fn recognize_restated_counter_removal(
    cursor: &mut OracleTokenCursor<'_>,
    context: &EffectRecognitionContext,
) -> MachineResult<PutCountersOnObjectEffectNode> {
    cursor.enter("effect.remove-counters.restated-set.action");
    crate::oracle::canonical::automata::consume_lemma(
        cursor,
        crate::oracle::canonical::automata::VerbLemma::Remove,
        crate::oracle::canonical::automata::VerbAgreement::Base,
    )?;
    cursor.enter("effect.remove-counters.restated-set");
    let set = cursor.require_value(
        context.restated_counter_set.clone(),
        "a counter set a preposed condition restates (`if there are N or more KIND counters on it`)",
    )?;
    let width = counter_set_anaphor_width(cursor, 0)
        .ok_or_else(|| cursor.fail("`those counters`, `them`, `all of them` or `them all`"))?;
    cursor.advance_to(cursor.position() + width)?;
    let permanent = match set.holder {
        super::PermanentEffectReference::Source(source) => {
            super::PermanentOperandNode::Reference(source)
        }
        holder => super::PermanentOperandNode::BoundReference(holder),
    };
    Ok(PutCountersOnObjectEffectNode {
        permanent,
        count: NumericExpression::CountersOnRecipient {
            counter: set.counter.clone(),
        },
        counter: set.counter,
        direction: CounterChangeDirection::Remove,
        kinds: CounterKindsNode::Single,
        members: None,
    })
}

/// The unnamed quantity after `remove` (`all counters`, `up to N counters`,
/// `any number of counters`) when no counter kind follows it. Pure.
fn unnamed_counter_removal_at(cursor: &OracleTokenCursor<'_>) -> Option<UnnamedCounterRemoval> {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    if word(1, "all") && word(2, "counters") {
        return Some(UnnamedCounterRemoval::Every);
    }
    if word(1, "any") && word(2, "number") && word(3, "of") && word(4, "counters") {
        return Some(UnnamedCounterRemoval::AnyNumber);
    }
    if word(1, "up") && word(2, "to") && (word(4, "counters") || word(4, "counter")) {
        return Some(UnnamedCounterRemoval::UpTo);
    }
    None
}

/// `remove COUNT [KIND] counter(s) from PERMANENT-OPERAND` in an effect: the
/// named-kind removal (a counter action in the removal direction) or, when
/// no kind is named after an unnamed quantity, a removal of counters of any
/// kinds the remover chooses (CR 122.8). `remove a counter from X` keeps the
/// named-kind reader and its diagnostic.
pub(in crate::oracle::canonical) fn recognize_remove_counters_frame(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<super::LocalEffectNode> {
    // `remove those counters`, `remove them`: the restated counter set.
    if restated_counter_removal_starts(cursor) {
        return recognize_restated_counter_removal(cursor, context)
            .map(super::LocalEffectNode::PutCounters);
    }
    let Some(removal) = unnamed_counter_removal_at(cursor) else {
        return recognize_remove_counters_effect(cursor, name_links, name_failure, context)
            .map(super::LocalEffectNode::PutCounters);
    };
    cursor.enter("effect.remove-counters.unnamed.action");
    crate::oracle::canonical::automata::consume_lemma(
        cursor,
        crate::oracle::canonical::automata::VerbLemma::Remove,
        crate::oracle::canonical::automata::VerbAgreement::Base,
    )?;
    cursor.enter("effect.remove-counters.unnamed.quantity");
    let quantity = match removal {
        UnnamedCounterRemoval::Every => {
            cursor.consume("all")?;
            None
        }
        UnnamedCounterRemoval::AnyNumber => {
            cursor.consume_phrase(&["any", "number", "of"])?;
            None
        }
        UnnamedCounterRemoval::UpTo => {
            cursor.consume_phrase(&["up", "to"])?;
            let NumericAtom::Integer(maximum) = recognize_numeric_atom(cursor)? else {
                return Err(cursor.fail("a literal maximum number of removed counters"));
            };
            cursor.require(maximum > 0, "a positive maximum number of removed counters")?;
            Some(NumericExpression::from(maximum))
        }
    };
    cursor.enter("effect.remove-counters.unnamed.noun");
    let singular = quantity == Some(NumericExpression::from(1));
    cursor.consume(if singular { "counter" } else { "counters" })?;
    cursor.enter("effect.remove-counters.unnamed.relation");
    cursor.consume("from")?;
    cursor.enter("effect.remove-counters.unnamed.permanent");
    let targets =
        super::recognize_contextual_permanent_operand(cursor, name_links, name_failure, context)?;
    Ok(super::LocalEffectNode::PermanentKeywordAction(
        super::PermanentKeywordActionNode {
            action: super::PermanentKeywordAction::RemoveUnnamedCounters(removal),
            targets,
            quantity,
        },
    ))
}

/// `remove COUNT KIND counter(s) from PERMANENT-OPERAND` (CR 122.8): the
/// counter action of `put … on`, read with the same count, counter-name and
/// permanent-operand children, in the removal direction.
pub(in crate::oracle::canonical) fn recognize_remove_counters_effect(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<PutCountersOnObjectEffectNode> {
    cursor.enter("effect.remove-counters.action");
    crate::oracle::canonical::automata::consume_lemma(
        cursor,
        crate::oracle::canonical::automata::VerbLemma::Remove,
        crate::oracle::canonical::automata::VerbAgreement::Base,
    )?;
    recognize_counters_from(cursor, name_links, name_failure, context)
}

/// `COUNT KIND counter(s) from PERMANENT-OPERAND`: the arguments shared by
/// `remove` and `move`, in the removal direction.
fn recognize_counters_from(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<PutCountersOnObjectEffectNode> {
    cursor.enter("effect.remove-counters.count");
    // `all KIND counters` (universal determiner): every counter of that kind
    // the operand has, i.e. the recipient's own count of that kind, the
    // count `double the number of` reads (CR 122.8).
    let universal = cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("all"));
    let count = if universal {
        cursor.consume("all")?;
        None
    } else {
        Some(recognize_counter_count(cursor, context)?)
    };
    cursor.enter("effect.remove-counters.kind");
    if universal
        && cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("counters"))
    {
        // `all counters`: every kind at once has no one counter name.
        return Err(
            cursor.fail("a counter kind after `all` (counters of every kind are not one removal)")
        );
    }
    let counter = recognize_counter_name(cursor)?;
    let count = count.unwrap_or_else(|| NumericExpression::CountersOnRecipient {
        counter: counter.clone(),
    });
    cursor.enter("effect.remove-counters.noun");
    let singular = matches!(count, NumericExpression::Atom(NumericAtom::Integer(1)));
    cursor.consume(if singular { "counter" } else { "counters" })?;
    cursor.enter("effect.remove-counters.relation");
    cursor.consume("from")?;
    cursor.enter("effect.remove-counters.permanent");
    let permanent =
        super::recognize_contextual_permanent_operand(cursor, name_links, name_failure, context)?;
    Ok(PutCountersOnObjectEffectNode {
        permanent,
        counter,
        count,
        direction: CounterChangeDirection::Remove,
        kinds: CounterKindsNode::Single,
        members: None,
    })
}

/// True when `distribute COUNT KIND counters among ...` starts here: the
/// `distribute` lemma with its counter noun before `among`.
pub(in crate::oracle::canonical) fn claims_distribute_counters_effect(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let mut probe = cursor.clone();
    if crate::oracle::canonical::automata::consume_lemma(
        &mut probe,
        crate::oracle::canonical::automata::VerbLemma::Distribute,
        crate::oracle::canonical::automata::VerbAgreement::Base,
    )
    .is_err()
    {
        return false;
    }
    let mut counter_seen = false;
    for raw in (0..).map_while(|offset| probe.peek_ahead(offset)) {
        if matches!(raw, "." | "," | ";" | ":") {
            return false;
        }
        if raw.eq_ignore_ascii_case("among") {
            return counter_seen;
        }
        counter_seen |= raw.eq_ignore_ascii_case("counters");
    }
    false
}

/// `distribute COUNT KIND counters among TARGETS` (CR 601.2d): the counters
/// are divided among the declared targets as the spell or ability is put on
/// the stack, each target receiving at least one. The count, counter name
/// and target list are the shared children of `put ... on`; only the
/// division (`CounterChangeDirection::Divided`) is this frame's.
///
/// ```text
/// Targets := Cardinals? TargetList          -- `one, two, or three target creatures`
/// Cardinals := N ("," N)* "," "or"          -- consecutive literals, a range
/// ```
pub(in crate::oracle::canonical) fn recognize_distribute_counters_effect(
    cursor: &mut OracleTokenCursor<'_>,
    context: &EffectRecognitionContext,
) -> MachineResult<PutCountersOnObjectEffectNode> {
    cursor.enter("effect.distribute-counters.action");
    crate::oracle::canonical::automata::consume_lemma(
        cursor,
        crate::oracle::canonical::automata::VerbLemma::Distribute,
        crate::oracle::canonical::automata::VerbAgreement::Base,
    )?;
    cursor.enter("effect.distribute-counters.count");
    // `distribute a number of KIND counters equal to AMOUNT among ...`: the
    // shared deferred quantity, closed after the counter noun (CR 107.1).
    let deferred = super::recognize_deferred_quantity(cursor)?;
    let count = if deferred.is_some() {
        None
    } else {
        let count = recognize_counter_count(cursor, context)?;
        cursor.require(
            !matches!(count, NumericExpression::Atom(NumericAtom::Integer(1))),
            "several counters to distribute",
        )?;
        Some(count)
    };
    cursor.enter("effect.distribute-counters.kind");
    let counter = recognize_counter_name(cursor)?;
    cursor.enter("effect.distribute-counters.noun");
    cursor.consume("counters")?;
    let count = match (count, deferred) {
        (Some(count), _) => count,
        (None, Some(opened)) => opened.close(cursor, None)?,
        (None, None) => unreachable!("a distributed counter count is read above"),
    };
    cursor.enter("effect.distribute-counters.among");
    cursor.consume("among")?;
    cursor.enter("effect.distribute-counters.cardinals");
    let enumerated_minimum = recognize_cardinal_enumeration(cursor)?;
    cursor.enter("effect.distribute-counters.targets");
    let mut targets =
        super::recognize_target_list_with_counts(cursor, super::TargetCountSupport::Expressed)?;
    cursor.enter("effect.distribute-counters.target-slot");
    let [slot] = targets.slots.as_mut_slice() else {
        return Err(cursor.fail("one target declaration that receives the divided counters"));
    };
    cursor.require(
        super::selector_guarantees_permanent(&slot.selector),
        "target permanents for the divided counters",
    )?;
    let literal_count = match &count {
        NumericExpression::Atom(NumericAtom::Integer(value)) => u32::try_from(*value).ok(),
        _ => None,
    };
    if let Some(declared) = slot.count.take() {
        // `any number of target creatures`: each chosen target receives at
        // least one counter, so at most COUNT targets can be chosen.
        match (declared.literal(), declared.maximum, literal_count) {
            (Some(cardinality), _, _) => slot.cardinality = cardinality,
            (None, super::TargetCountBound::Unbounded, Some(count)) => {
                slot.cardinality = super::TargetCardinality {
                    minimum: 0,
                    maximum: count,
                };
            }
            _ => {
                return Err(cursor.fail(
                    "a literal number of targets, or a literal number of counters for `any number of` targets",
                ));
            }
        }
    }
    if let Some(minimum) = enumerated_minimum {
        cursor.require(
            minimum < slot.cardinality.minimum
                && slot.cardinality.minimum == slot.cardinality.maximum,
            "an increasing enumeration of target counts (`one, two, or three`)",
        )?;
        slot.cardinality.minimum = minimum;
    }
    if let Some(count) = literal_count {
        cursor.require(
            slot.cardinality.minimum <= count,
            "no more required targets than counters to divide",
        )?;
    }
    Ok(PutCountersOnObjectEffectNode {
        permanent: super::PermanentOperandNode::Targets(targets),
        counter,
        count,
        direction: CounterChangeDirection::Divided,
        kinds: CounterKindsNode::Single,
        members: None,
    })
}

/// `N, N+1, ..., or` before the last count of a target list: consecutive
/// positive literals naming a range of target counts (`one, two, or three
/// target creatures`). Returns the first literal; the target list reads the
/// last one. `None` (nothing consumed) when no enumeration starts here.
pub(in crate::oracle::canonical) fn recognize_cardinal_enumeration(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<u32>> {
    let literal_at = |cursor: &OracleTokenCursor<'_>| {
        let mut probe = cursor.clone();
        match recognize_numeric_atom(&mut probe) {
            Ok(NumericAtom::Integer(value)) => u32::try_from(value).ok().filter(|value| *value > 0),
            _ => None,
        }
    };
    if literal_at(cursor).is_none() || cursor.peek_ahead(1) != Some(",") {
        return Ok(None);
    }
    let first = literal_at(cursor).expect("checked literal");
    let mut previous = first;
    recognize_numeric_atom(cursor)?;
    cursor.consume(",")?;
    loop {
        if cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("or"))
        {
            cursor.consume("or")?;
            let last = literal_at(cursor)
                .ok_or_else(|| cursor.fail("the last target count of the enumeration"))?;
            cursor.require(last == previous + 1, "consecutive target counts")?;
            return Ok(Some(first));
        }
        let next =
            literal_at(cursor).ok_or_else(|| cursor.fail("a target count of the enumeration"))?;
        cursor.require(next == previous + 1, "consecutive target counts")?;
        previous = next;
        recognize_numeric_atom(cursor)?;
        cursor.consume(",")?;
    }
}

#[cfg(test)]
#[path = "keyword_action_verb_tests.rs"]
mod keyword_action_verb_tests;
