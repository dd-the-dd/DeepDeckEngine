//! Entry replacement `SOURCE enters with COUNT KIND counter(s) on it` (CR 614.1c).
//!
//! The counters are placed as the permanent enters, so the result is a
//! replacement over the source's own entry rather than a trigger. Subject,
//! counter kind and quantity are independent children: the subject is the
//! shared source reference, the kind is the shared counter-name child, and
//! the quantity is the shared numeric atom optionally scaled by the shared
//! `for each` count. An `if CONDITION` (CR 614.1c with a condition checked
//! as the permanent enters) reuses the shared static condition, written
//! after the modification or before it (`If CONDITION, SOURCE enters with
//! ...`, CR 702.54a); one condition slot, never both. `You may have SOURCE
//! enter with ...` (CR 614.1c, 702.98a) is the same replacement, applied by
//! its controller's choice; `an additional` counter is the same placement
//! (the counters are added to those it would otherwise enter with).
//! `your choice of a flying counter or a hexproof counter` is the shared
//! choice among counter placements (`put_counters.rs`): its controller
//! chooses one placement as the permanent enters (CR 614.1c, 614.12).
//! `SOURCE escapes with ...` (CR 702.138c) means `If SOURCE escaped, it
//! enters with ...`: the same replacement, conditioned on the source's own
//! escape cast record (the shared `CastChoice::Escaped` atom). Whether the
//! face can produce that record is checked after card composition.
//! `SOURCE enters with A on it. It escapes with B on it instead.` is one
//! replacement with two placements: B when the source escaped, A otherwise.
//! The sentences after the modification are the shared entry continuations
//! (`entry_frame::recognize_entry_continuations`): `If X is 2 or less, it
//! enters tapped.` is another entering state of the same replacement,
//! applied when its condition holds as the permanent enters (CR 614.1c).
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    LocalObjectReference, NumericAtom, NumericExpression, StaticConditionContext,
    StaticConditionNode, for_each_count_starts, recognize_count_multiplier, recognize_counter_name,
    recognize_numeric_atom, recognize_source_reference, recognize_static_condition,
    scale_by_for_each_count,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct SourceEntryCountersNode {
    pub source: LocalObjectReference,
    pub counter: crate::oracle::counter_name::CounterName,
    pub count: NumericExpression,
    /// Checked once, as the source enters (CR 614.1c).
    pub condition: Option<StaticConditionNode>,
    /// `You may have ...`: the controller chooses whether it applies.
    pub optional: bool,
    /// `your choice of A or B`: the placements besides `counter`/`count`
    /// among which the controller chooses one as the source enters; empty
    /// for a single placement.
    pub alternatives: Vec<super::CounterPlacementNode>,
    /// `It escapes with B on it instead.`: the placement that replaces
    /// `counter`/`count` when the source escaped (CR 702.138c).
    pub escaped_instead: Option<super::CounterPlacementNode>,
    /// The sentences after the modification (CR 614.1c, 603.12).
    pub continuations: Vec<super::EntryContinuationNode>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    LeadingCondition,
    Permission,
    Source,
    Event,
    Relation,
    Quantity,
    CounterKind,
    CounterNoun,
    Recipient,
    Scale,
    Condition,
    Terminator,
    Complete,
}

/// Recognizes the entry-counter replacement for the current source. The
/// quantity is a literal, an article, `X`, a multiplier, or the shared
/// deferred `a number of ... on it equal to AMOUNT`; any other quantity and
/// any unsupported trailing condition fail at their own state.
pub(in crate::oracle::canonical) fn recognize_source_entry_counters(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<SourceEntryCountersNode> {
    let mut state = State::LeadingCondition;
    let mut source = None;
    let mut counter = None;
    let mut count = None;
    let mut condition = None;
    let mut optional = false;
    let mut alternatives = Vec::new();
    let mut escapes = false;
    let mut escaped_instead = None;
    let mut continuations = Vec::new();
    // `a number of KIND counters on it equal to AMOUNT`: the shared deferred
    // quantity, closed after the recipient (CR 107.1).
    let mut deferred = None;
    loop {
        state = match state {
            State::LeadingCondition => {
                cursor.enter("replacement.entry-counters.leading-condition");
                if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("if"))
                {
                    cursor.consume("if")?;
                    condition = Some(recognize_static_condition(
                        cursor,
                        StaticConditionContext {
                            source_subject: false,
                            name_links,
                            name_failure,
                        },
                    )?);
                    cursor.enter("replacement.entry-counters.leading-condition.separator");
                    cursor.consume(",")?;
                }
                State::Permission
            }
            State::Permission => {
                cursor.enter("replacement.entry-counters.permission");
                if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("you"))
                {
                    cursor.consume_phrase(&["you", "may", "have"])?;
                    optional = true;
                }
                State::Source
            }
            State::Source => {
                cursor.enter("replacement.entry-counters.source");
                source = Some(recognize_source_reference(
                    cursor,
                    name_links,
                    name_failure,
                )?);
                State::Event
            }
            State::Event => {
                cursor.enter("replacement.entry-counters.event");
                if !optional
                    && cursor
                        .peek()
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("escapes"))
                {
                    // CR 702.138c: `escapes with` is the entry of a source
                    // that escaped.
                    cursor.enter("replacement.entry-counters.escape");
                    cursor.require(
                        matches!(source, Some(LocalObjectReference::SourceSelf)),
                        "the ability's own source, whose cast record keeps whether it escaped",
                    )?;
                    cursor.consume("escapes")?;
                    escapes = true;
                    State::Relation
                } else {
                    // The causative `have SOURCE enter` takes the bare verb.
                    let event = cursor.consume_type("eventWord")?;
                    cursor.require(
                        event
                            .raw
                            .eq_ignore_ascii_case(if optional { "enter" } else { "enters" }),
                        if optional {
                            "the bare `enter` after `you may have`"
                        } else {
                            "the `enters` event"
                        },
                    )?;
                    State::Relation
                }
            }
            State::Relation => {
                cursor.enter("replacement.entry-counters.relation");
                cursor.consume("with")?;
                State::Quantity
            }
            State::Quantity => {
                cursor.enter("replacement.entry-counters.quantity");
                if super::counter_kind_choice_starts(cursor) {
                    // `your choice of A or B`: complete placements, each with
                    // its own kind and noun; the first is the node's pair.
                    let mut options =
                        super::recognize_counter_placement_choice(cursor)?.into_iter();
                    let first = options
                        .next()
                        .ok_or_else(|| cursor.fail("a first counter option"))?;
                    alternatives = options.collect();
                    cursor.enter("replacement.entry-counters.choice.quantity");
                    cursor.require(
                        std::iter::once(&first.count)
                            .chain(alternatives.iter().map(|option| &option.count))
                            .all(|count| {
                                !matches!(
                                    count,
                                    NumericExpression::Atom(NumericAtom::Integer(value))
                                        if *value <= 0
                                )
                            }),
                        "a positive counter quantity for every option",
                    )?;
                    counter = Some(first.counter);
                    count = Some(first.count);
                    State::Recipient
                } else if let Some(opened) = super::recognize_deferred_quantity(cursor)? {
                    deferred = Some(opened);
                    // `a number of additional +1/+1 counters`: the same
                    // placement as a written count's (CR 122.6).
                    if cursor
                        .peek()
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("additional"))
                    {
                        cursor.consume("additional")?;
                    }
                    State::CounterKind
                } else if cursor.peek().is_some_and(|raw| {
                    raw.eq_ignore_ascii_case("twice") || raw.eq_ignore_ascii_case("thrice")
                }) {
                    // `twice X +1/+1 counters`: the shared arithmetic
                    // multiplier owns the count (CR 107.3).
                    count = Some(super::recognize_numeric_expression(cursor, None)?);
                    State::CounterKind
                } else {
                    let atom = recognize_numeric_atom(cursor)?;
                    cursor.require(
                        !matches!(atom, NumericAtom::Integer(value) if value <= 0),
                        "a positive counter quantity",
                    )?;
                    count = Some(NumericExpression::Atom(atom));
                    if cursor
                        .peek()
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("additional"))
                    {
                        cursor.consume("additional")?;
                    }
                    State::CounterKind
                }
            }
            State::CounterKind => {
                cursor.enter("replacement.entry-counters.kind");
                counter = Some(recognize_counter_name(cursor)?);
                State::CounterNoun
            }
            State::CounterNoun => {
                cursor.enter("replacement.entry-counters.noun");
                let singular = matches!(
                    count.as_ref(),
                    Some(NumericExpression::Atom(NumericAtom::Integer(1)))
                );
                cursor.consume(if singular { "counter" } else { "counters" })?;
                State::Recipient
            }
            State::Recipient => {
                cursor.enter("replacement.entry-counters.recipient");
                cursor.consume("on")?;
                let pronoun = cursor
                    .peek()
                    .filter(|raw| {
                        ["it", "him", "her"]
                            .iter()
                            .any(|candidate| raw.eq_ignore_ascii_case(candidate))
                    })
                    .map(str::to_string);
                let pronoun = cursor
                    .require_value(pronoun, "the entering source pronoun `it`, `him` or `her`")?;
                cursor.consume(&pronoun)?;
                State::Scale
            }
            State::Scale => {
                if let Some(opened) = deferred.take() {
                    // `... on it equal to AMOUNT`: the entering source is the
                    // antecedent of `it` in the amount (`the amount of mana
                    // spent to cast it`).
                    count = Some(opened.close(cursor, Some(LocalObjectReference::SourceSelf))?);
                    cursor.enter("replacement.entry-counters.deferred-scale");
                    cursor.require(
                        !for_each_count_starts(cursor),
                        "one stated amount, not also scaled by `for each`",
                    )?;
                }
                cursor.enter("replacement.entry-counters.scale");
                if !alternatives.is_empty() && for_each_count_starts(cursor) {
                    // One count would scale only the first option.
                    return Err(cursor.fail(
                        "one counter placement scaled by `for each` (not a choice among kinds)",
                    ));
                }
                if for_each_count_starts(cursor) {
                    let base = cursor.require_value(count.take(), "a counter quantity")?;
                    // The entering source is the clause subject a pronoun
                    // in the count names (`spent to cast it`).
                    let counted = super::with_clause_subject(
                        cursor,
                        Some(super::PermanentEffectReference::Source(
                            super::LocalObjectReference::SourceSelf,
                        )),
                        recognize_count_multiplier,
                    )?;
                    count = Some(cursor.require_value(
                        scale_by_for_each_count(&base, counted),
                        "a literal counter quantity multiplied by `for each`",
                    )?);
                }
                // `plus an additional KIND counter on it for each NOUN`
                // (CR 122.6): one placement whose amount is the sum.
                if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("plus"))
                {
                    cursor.enter("replacement.entry-counters.addend");
                    cursor.require(
                        alternatives.is_empty(),
                        "one counter kind before `plus an additional` counter",
                    )?;
                    cursor.consume("plus")?;
                    // The shared placement reader starts at its own `with`.
                    let atom = recognize_numeric_atom(cursor)?;
                    cursor.consume("additional")?;
                    let kind = recognize_counter_name(cursor)?;
                    cursor.require(
                        Some(&kind) == counter.as_ref(),
                        "the counter kind of the placement it adds to",
                    )?;
                    let singular = matches!(atom, NumericAtom::Integer(1));
                    cursor.consume(if singular { "counter" } else { "counters" })?;
                    cursor.consume_phrase(&["on", "it"])?;
                    cursor.enter("replacement.entry-counters.addend.scale");
                    let mut addend = NumericExpression::Atom(atom);
                    if for_each_count_starts(cursor) {
                        let counted = super::with_clause_subject(
                            cursor,
                            Some(super::PermanentEffectReference::Source(
                                super::LocalObjectReference::SourceSelf,
                            )),
                            recognize_count_multiplier,
                        )?;
                        addend = cursor.require_value(
                            scale_by_for_each_count(&addend, counted),
                            "a literal counter quantity multiplied by `for each`",
                        )?;
                    }
                    let base = cursor.require_value(count.take(), "a counter quantity")?;
                    count = Some(NumericExpression::Add {
                        left: Box::new(base),
                        right: Box::new(addend),
                    });
                }
                // `with X +1/+1 counters on it, where X is EXPR` (CR 107.3):
                // the shared postposed definition replaces the X it defines.
                if count.as_ref().is_some_and(NumericExpression::uses_x)
                    && super::where_x_definition_starts(cursor)
                {
                    cursor.require(
                        alternatives.is_empty(),
                        "one counter placement whose X the definition replaces",
                    )?;
                    let definition = super::recognize_where_x_definition(cursor)?;
                    let base = cursor.require_value(count.take(), "a counter quantity")?;
                    count = Some(cursor.require_value(
                        base.substitute_x(&definition),
                        "a counter quantity whose X the definition replaces",
                    )?);
                }
                State::Condition
            }
            State::Condition => {
                cursor.enter("replacement.entry-counters.condition");
                if cursor
                    .peek()
                    .is_some_and(|raw| raw.eq_ignore_ascii_case("if"))
                {
                    cursor.require(
                        condition.is_none(),
                        "one entry condition, before or after the modification",
                    )?;
                    cursor.consume("if")?;
                    condition = Some(recognize_static_condition(
                        cursor,
                        StaticConditionContext {
                            source_subject: true,
                            name_links,
                            name_failure,
                        },
                    )?);
                }
                State::Terminator
            }
            State::Terminator => {
                cursor.enter("replacement.entry-counters.terminator");
                cursor.consume(".")?;
                // A keyword counter grants its keyword (CR 122.1b): a
                // reminder of a keyword one of the placements grants.
                let keywords = counter
                    .iter()
                    .chain(alternatives.iter().map(|placement| &placement.counter))
                    .filter_map(keyword_of_counter)
                    .collect::<Vec<_>>();
                if cursor.peek() == Some("(") && !keywords.is_empty() {
                    cursor.enter("replacement.entry-counters.keyword-reminder");
                    super::recognize_granted_keyword_reminder(cursor, &keywords, false)?;
                }
                // A stun counter's reminder restates its own rule (CR 122.1d).
                if cursor.peek() == Some("(") {
                    super::recognize_intrinsic_counter_reminder(
                        cursor,
                        counter
                            .iter()
                            .chain(alternatives.iter().map(|placement| &placement.counter)),
                    )?;
                }
                if escape_alternative_starts(cursor) {
                    cursor.enter("replacement.entry-counters.escape-instead.base");
                    // The sentence replaces one unconditional placement; a
                    // choice or a condition would leave open which entries
                    // it changes.
                    cursor.require(
                        condition.is_none() && !escapes && !optional && alternatives.is_empty(),
                        "one unconditioned counter placement before `It escapes with`",
                    )?;
                    escaped_instead = Some(recognize_escape_alternative(cursor)?);
                }
                continuations = super::recognize_entry_continuations(
                    cursor,
                    super::EntryContinuationFrame {
                        optional,
                        copies_graveyard_card: false,
                    },
                    name_links,
                    name_failure,
                )?;
                if !continuations.is_empty() {
                    cursor.enter("replacement.entry-counters.continuation.applicability");
                    // The modification's own condition gates its whole
                    // replacement; a following sentence is applied
                    // independently of it.
                    cursor.require(
                        condition.is_none() && !escapes && alternatives.is_empty(),
                        "one unconditioned counter placement before a continuation",
                    )?;
                    if cursor.peek() == Some("(") {
                        super::recognize_intrinsic_counter_reminder(
                            cursor,
                            counter.iter().chain(
                                continuations
                                    .iter()
                                    .flat_map(super::continuation_counters)
                                    .map(|placement| &placement.counter),
                            ),
                        )?;
                    }
                }
                State::Complete
            }
            State::Complete => {
                cursor.enter("replacement.entry-counters.complete");
                cursor.finish()?;
                if escapes {
                    let escaped = super::BooleanConditionNode::Atom(
                        super::ConditionAtom::CastChoice(super::CastChoiceNode {
                            choice: super::CastChoice::Escaped,
                            negated: false,
                        }),
                    );
                    condition = Some(match condition.take() {
                        None => escaped,
                        Some(other) => super::BooleanConditionNode::And(vec![escaped, other]),
                    });
                }
                return Ok(SourceEntryCountersNode {
                    source: cursor.require_value(source, "the entering source")?,
                    counter: cursor.require_value(counter, "a counter name")?,
                    count: cursor.require_value(count, "a counter quantity")?,
                    condition,
                    optional,
                    alternatives,
                    escaped_instead,
                    continuations,
                });
            }
        };
    }
}

/// Lexical lookahead for `It escapes with`.
fn escape_alternative_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    ["it", "escapes", "with"]
        .iter()
        .enumerate()
        .all(|(offset, word)| {
            cursor
                .peek_ahead(offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
}

/// `It escapes with COUNT KIND counter(s) on it instead.` The count is a
/// written positive number: any other quantity stays unread.
fn recognize_escape_alternative(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<super::CounterPlacementNode> {
    cursor.enter("replacement.entry-counters.escape-instead");
    cursor.consume_phrase(&["it", "escapes", "with"])?;
    cursor.enter("replacement.entry-counters.escape-instead.quantity");
    let atom = recognize_numeric_atom(cursor)?;
    let singular = matches!(atom, NumericAtom::Integer(1));
    cursor.require(
        matches!(atom, NumericAtom::Integer(value) if value > 0),
        "a positive written counter quantity",
    )?;
    cursor.enter("replacement.entry-counters.escape-instead.kind");
    let counter = recognize_counter_name(cursor)?;
    cursor.consume(if singular { "counter" } else { "counters" })?;
    cursor.enter("replacement.entry-counters.escape-instead.instead");
    cursor.consume_phrase(&["on", "it", "instead"])?;
    cursor.consume(".")?;
    Ok(super::CounterPlacementNode {
        counter,
        count: NumericExpression::Atom(atom),
    })
}

/// The keyword a keyword counter grants its permanent (CR 122.1b).
fn keyword_of_counter(
    counter: &crate::oracle::counter_name::CounterName,
) -> Option<super::GrantedKeyword> {
    match counter.as_str() {
        "first strike" => Some(super::GrantedKeyword::FirstStrike),
        "double strike" => Some(super::GrantedKeyword::DoubleStrike),
        name if !name.contains(' ') => super::parameterless_keyword_from_oracle_word(name)
            .filter(|keyword| !matches!(keyword, super::GrantedKeyword::Landwalk(_))),
        _ => None,
    }
}
