//! The shared entry-replacement frame (CR 614.1c-e, 614.12, 707.9).
//!
//! ```text
//! EntryFrame := [Permission] SOURCE ENTER ENTERING-STATE [CONDITION] "."
//!               [ "As" "it" "enters" "," CHOICE "." ]
//!             | "As" SOURCE "enters" ["the" "battlefield"] "," BODY
//! Permission := "you" "may" "have"                    (the bare verb `enter`)
//! ENTERING-STATE := ["tapped"] ["with" COUNTERS "on" PRONOUN [FOR-EACH]]
//!                   [["and"] "with" GRANT ["and" GRANT]]
//! GRANT := KEYWORD | QUOTED-ABILITY
//!                   ["as" "a" "copy" "of" QUERY ["on" "the" "battlefield"]
//!                    ["," "except" EXCEPTIONS]]
//! FOR-EACH := the shared `for each COUNTABLE` multiplier of one counter kind
//! BODY := CHOICE "."
//!       | "you" "may" COST "." OUTCOME SOURCE "enters" ENTERING-STATE
//!         [CONDITION] "."
//!       | COUNTED-ACTION "." ENTRY [CONDITION] "." [RESTATEMENT "."]
//! CHOICE := "choose" (DOMAIN | N "," ... "or" N "at" "random")
//! CONTINUATION := "If" CONDITION "," ENTRY "."         (CR 614.1c)
//!               | OUTCOME "," ENTRY "."                (`If you do|don't`)
//!               | "When" "you" "do" "," PROGRAM          (CR 603.12)
//! ENTRY := ("it" | SOURCE) "enters" ENTERING-STATE
//! ```
//!
//! Each sentence after the frame's own is read by one continuation reader
//! (`recognize_entry_continuations`): a preposed condition over the cast X
//! or the entering object (the shared sentence condition) whose body is
//! another entering state, an outcome of the optional entry choice whose
//! body is another entering state, or the reflexive ability that choice
//! creates. Any other sentence fails at the continuation's own state.
//!
//! Every element is an independent typed child: the source is the shared
//! source reference, counters reuse the shared counter name and numeric atom,
//! the copied object is a shared object query, the copy exceptions are the
//! shared copiable-value exception list, and the condition is the shared
//! sentence condition program. An optional cost made as the source enters is
//! the shared payment-action list, its `If you do` / `If you don't` is the
//! shared outcome connector, and the state it decides is the same
//! entering-state reader the plain frame uses. The choice domain is
//! one typed binding (`CharacteristicChoiceBinding`) whose stored value later
//! abilities of the same permanent read (CR 614.12). The frame commits once
//! it has read its source and its entry verb; before that it leaves the
//! ability to its siblings.
use crate::oracle::characteristic_vocabulary::{CardColor, lookup_card_color};
use crate::oracle::counter_name::CounterName;
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

use super::super::{ChildOutcome, CommitPoint, MachineResult, OracleTokenCursor};
use super::{
    ActionResultSlot, CostListGrammar, OutcomePerformer, PaymentActionNode, PerformanceOutcome,
    recognize_cost_sequence, recognize_outcome_connector_after,
};
use super::{
    CharacteristicChoiceBinding, EffectRecognitionContext, LocalObjectReference,
    LocalPlayerReference, NumericAtom, NumericExpression, ObjectPredicate, ObjectQueryNode,
    SentenceConditionContext, SourceEntryConditionNode, TokenCopyExceptionsNode,
    recognize_boolean_condition_list_before_separator, recognize_copy_exceptions,
    recognize_counter_name, recognize_numeric_atom, recognize_object_query,
    recognize_sentence_condition_atom, recognize_source_reference,
};
use super::{
    GRANTED_OBJECT_TYPE_LINE, GrantedKeyword, QuotedAbilityNode, for_each_count_starts,
    parameterless_keyword_from_oracle_word, quoted_ability_starts, recognize_for_each_count,
    recognize_parameterless_keyword, recognize_quoted_ability, scale_by_for_each_count,
};

/// Counters a permanent enters with (CR 614.1c).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct EntryCounterNode {
    pub counter: CounterName,
    pub count: NumericExpression,
}

/// `as a copy of QUERY[, except ...]` (CR 707.9): the permanent enters with
/// the copiable values of a chosen battlefield permanent, or of a chosen
/// card in a graveyard when the query states that location.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct EntryCopyNode {
    pub object: ObjectQueryNode,
    /// `in a graveyard` / `in your graveyard` after the copied card (CR
    /// 400.1, 707.2): the card is chosen among the cards of those
    /// graveyards, not among battlefield permanents.
    pub graveyard: Option<EntryCopyGraveyard>,
    pub exceptions: TokenCopyExceptionsNode,
}

/// The graveyards an entering copy chooses its card from (CR 404.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum EntryCopyGraveyard {
    /// `in a graveyard`: any player's graveyard.
    Any,
    /// `in your graveyard`: the entering permanent's controller's.
    Controller,
}

/// The domain of a choice made as a permanent enters (CR 614.12).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum EntryChoiceDomain {
    /// `a color [other than COLOR]` (CR 105.1).
    Color { excluded: Vec<CardColor> },
    /// `a creature type` (CR 205.3m).
    CreatureType,
    /// `a basic land type` (CR 205.3i).
    BasicLandType,
    /// `a card type [other than TYPE [or TYPE]]` (CR 205.2a).
    CardType {
        excluded: Vec<super::ObjectCardType>,
    },
    /// `a player` / `an opponent` (CR 102.1, 102.3).
    Player { opponents_only: bool },
    /// `a number`, `a number between A and B` (both included) or `a number
    /// greater than N` (CR 107.1c): a non-negative integer.
    Number { minimum: i64, maximum: Option<i64> },
    /// `2, 3, or 4 at random` (CR 608.2d): one of the listed numbers, which
    /// the game and no player picks.
    NumberAtRandom { values: Vec<i64> },
}

impl EntryChoiceDomain {
    /// The persistent binding later abilities of the permanent read.
    pub(in crate::oracle::canonical) const fn binding(&self) -> CharacteristicChoiceBinding {
        match self {
            Self::Color { .. } => CharacteristicChoiceBinding::Color,
            Self::CreatureType => CharacteristicChoiceBinding::CreatureType,
            Self::BasicLandType => CharacteristicChoiceBinding::BasicLandType,
            Self::CardType { .. } => CharacteristicChoiceBinding::CardType,
            Self::Player { .. } => CharacteristicChoiceBinding::Player,
            Self::Number { .. } | Self::NumberAtRandom { .. } => {
                CharacteristicChoiceBinding::Number
            }
        }
    }
}

/// One choice made by the entering permanent's controller as it enters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct EntryChoiceNode {
    pub player: LocalPlayerReference,
    pub domain: EntryChoiceDomain,
}

/// What a permanent enters with (CR 614.1c): the state shared by an entry
/// frame and by the outcome of an optional entry cost.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct EnteringStateNode {
    pub tapped: bool,
    pub counters: Vec<EntryCounterNode>,
    /// `with haste`, `and with first strike` (CR 614.1c): keyword abilities
    /// the permanent enters with and keeps while it is on the battlefield.
    pub keywords: Vec<GrantedKeyword>,
    /// `and with "ABILITY"` (CR 614.1c, 113.1): complete abilities the
    /// permanent enters with, each compiled from its quote.
    pub abilities: Vec<QuotedAbilityNode>,
    pub copy: Option<EntryCopyNode>,
    /// `if` / `unless` checked as the permanent enters.
    pub condition: Option<SourceEntryConditionNode>,
}

impl EnteringStateNode {
    fn modifies_entry(&self) -> bool {
        self.tapped
            || !self.counters.is_empty()
            || !self.keywords.is_empty()
            || !self.abilities.is_empty()
            || self.copy.is_some()
    }
}

/// `you may COST. If you do|don't, SOURCE enters STATE.` read as the source
/// enters (CR 614.12): the cost is the shared payment action, the outcome is
/// the shared connector, and the state applies on that outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct EntryOptionalCostNode {
    pub cost: PaymentActionNode,
    pub outcome: PerformanceOutcome,
    pub state: EnteringStateNode,
}

/// One complete entry replacement of the current source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct EntryFrameNode {
    /// `You may have SOURCE enter ...` (CR 614.1c): applied by choice.
    pub optional: bool,
    pub tapped: bool,
    pub counters: Vec<EntryCounterNode>,
    /// Keyword abilities the permanent enters with (CR 614.1c).
    pub keywords: Vec<GrantedKeyword>,
    /// Quoted abilities the permanent enters with (CR 614.1c, 113.1).
    pub abilities: Vec<QuotedAbilityNode>,
    pub copy: Option<EntryCopyNode>,
    /// `if` / `unless` checked as the permanent enters.
    pub condition: Option<SourceEntryConditionNode>,
    pub choice: Option<EntryChoiceNode>,
    pub optional_cost: Option<EntryOptionalCostNode>,
    /// `As SOURCE enters, [you may] VERB any number of OBJECTS. SOURCE
    /// enters with ... for each NOUN VERBed this way.` (CR 614.12).
    pub counted_action: Option<EntryCountedFrameNode>,
    /// The sentences after the frame's own (`recognize_entry_continuations`).
    pub continuations: Vec<EntryContinuationNode>,
}

/// One sentence after the sentence of an entry replacement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum EntryContinuationNode {
    /// `If CONDITION, it enters STATE.` (CR 614.1c): the same replacement
    /// applies STATE when CONDITION holds as the permanent enters.
    Conditional {
        condition: SourceEntryConditionNode,
        state: EnteringStateNode,
    },
    /// `If you do|don't, it enters STATE.` (CR 614.1c): STATE applies on that
    /// outcome of the optional entry choice of the frame.
    Outcome {
        outcome: PerformanceOutcome,
        state: EnteringStateNode,
    },
    /// `When you do, PROGRAM` (CR 603.12): making the optional entry choice
    /// creates a reflexive triggered ability.
    Reflexive(ReflexiveEntryProgram),
}

/// The program of a reflexive ability an optional entry choice creates.
#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) struct ReflexiveEntryProgram {
    pub program: super::EffectProgramNode,
    /// `that card` names the card the entry copied, chosen in a graveyard
    /// (CR 707.9, 400.7): the program reads it as the card the reflexive
    /// event names while it is still in that graveyard.
    pub copied_card: Option<super::CardZoneName>,
    /// The tokens the program was read from; two programs read from the
    /// same span of the same ability are the same program.
    pub tokens: std::ops::Range<usize>,
}

impl PartialEq for ReflexiveEntryProgram {
    fn eq(&self, other: &Self) -> bool {
        self.tokens == other.tokens && self.copied_card == other.copied_card
    }
}

impl Eq for ReflexiveEntryProgram {}

/// What a continuation knows of the entry sentence it follows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct EntryContinuationFrame {
    /// The entry is an optional choice (`You may have SOURCE enter ...`)
    /// whose outcome a connector reads; a mandatory entry has none.
    pub optional: bool,
    /// The optional entry copies a card chosen in a graveyard.
    pub copies_graveyard_card: bool,
}

/// A counted entry body: the shared counted action and the shared entering
/// state whose count restates it (`for each NOUN VERBed this way`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct EntryCountedFrameNode {
    pub action: super::entry_replacement::EntryCountedActionNode,
    pub state: EntryCountedOutcome,
}

/// How the entering state reads the objects of the counted action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum EntryCountedOutcome {
    /// `SOURCE enters with ... for each NOUN VERBed this way.`
    Scaled(EnteringStateNode),
    /// `It enters with a K counter on it if a NOUN VERBed this way has K.
    /// [The same is true for K1, ..., and Kn.]`: each state applies on its
    /// own condition.
    Gated(Vec<EntryGatedCountersNode>),
}

/// Counters the permanent enters with when an object the counted action
/// affected satisfies the condition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct EntryGatedCountersNode {
    pub counters: Vec<EntryCounterNode>,
    pub condition: super::SentenceConditionNode,
}

impl EntryFrameNode {
    fn empty() -> Self {
        Self {
            optional: false,
            tapped: false,
            counters: Vec::new(),
            keywords: Vec::new(),
            abilities: Vec::new(),
            copy: None,
            condition: None,
            choice: None,
            optional_cost: None,
            counted_action: None,
            continuations: Vec::new(),
        }
    }
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

fn is_entry_verb(raw: &str) -> bool {
    raw.eq_ignore_ascii_case("enters") || raw.eq_ignore_ascii_case("enter")
}

/// The current source: a resolved name, `this TYPE`, or a bare `this` whose
/// noun the entry verb replaces (`As this enters`).
fn recognize_entering_source(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<LocalObjectReference> {
    cursor.enter("replacement.entry-frame.source");
    if word_at(cursor, 0, "this") && cursor.peek_ahead(1).is_some_and(is_entry_verb) {
        cursor.consume("this")?;
        return Ok(LocalObjectReference::SourceSelf);
    }
    // `this TYPE` enters only as a permanent (CR 110.1): a nonpermanent noun
    // (`this instant`) names no entering object.
    if word_at(cursor, 0, "this")
        && let Some(noun) = cursor.peek_ahead(1)
        && super::positive_object_selector_atom(noun).is_some_and(|predicate| {
            matches!(
                &predicate,
                ObjectPredicate::CardType(card_type) if !card_type.is_permanent_type()
            ) || predicate == ObjectPredicate::ObjectKind(super::ObjectKind::Spell)
        })
    {
        return Err(cursor.fail("a permanent card type or `permanent` after `this`"));
    }
    recognize_source_reference(cursor, name_links, name_failure)
}

/// `enters` / `enter` and the older `the battlefield` complement.
fn recognize_entry_verb(cursor: &mut OracleTokenCursor<'_>, bare: bool) -> MachineResult<()> {
    cursor.enter("replacement.entry-frame.verb");
    cursor.consume(if bare { "enter" } else { "enters" })?;
    if word_at(cursor, 0, "the") && word_at(cursor, 1, "battlefield") {
        cursor.consume_phrase(&["the", "battlefield"])?;
    }
    Ok(())
}

/// `with COUNT KIND counter(s) on it [and COUNT KIND counter(s) on it]`.
fn recognize_entry_counters(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Vec<EntryCounterNode>> {
    cursor.enter("replacement.entry-frame.counters");
    cursor.consume("with")?;
    let mut counters = Vec::new();
    loop {
        cursor.enter("replacement.entry-frame.counters.quantity");
        let atom = recognize_additional_quantity(cursor)?;
        cursor.require(
            !matches!(atom, NumericAtom::Integer(value) if value <= 0),
            "a positive counter quantity",
        )?;
        if word_at(cursor, 0, "additional") {
            cursor.consume("additional")?;
        }
        cursor.enter("replacement.entry-frame.counters.kind");
        let counter = recognize_counter_name(cursor)?;
        cursor.enter("replacement.entry-frame.counters.noun");
        let singular = matches!(atom, NumericAtom::Integer(1));
        cursor.consume(if singular { "counter" } else { "counters" })?;
        counters.push(EntryCounterNode {
            counter,
            count: NumericExpression::Atom(atom),
        });
        cursor.enter("replacement.entry-frame.counters.connector");
        if word_at(cursor, 0, "and") && !word_at(cursor, 1, "doesn't") {
            cursor.consume("and")?;
            continue;
        }
        break;
    }
    cursor.enter("replacement.entry-frame.counters.recipient");
    cursor.consume("on")?;
    let pronoun = cursor
        .peek()
        .filter(|raw| {
            ["it", "him", "her"]
                .iter()
                .any(|candidate| raw.eq_ignore_ascii_case(candidate))
        })
        .map(str::to_string);
    let pronoun =
        cursor.require_value(pronoun, "the entering source pronoun `it`, `him` or `her`")?;
    cursor.consume(&pronoun)?;
    Ok(counters)
}

/// `an additional X +1/+1 counters` (CR 122.6): the article of `an
/// additional` before a written quantity is not itself the count. Without a
/// following quantity, `an additional +1/+1 counter` is the one counter the
/// article counts.
fn recognize_additional_quantity(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<NumericAtom> {
    if (word_at(cursor, 0, "a") || word_at(cursor, 0, "an")) && word_at(cursor, 1, "additional") {
        let checkpoint = cursor.checkpoint();
        let article = cursor.peek().unwrap_or_default().to_string();
        cursor.consume(&article)?;
        cursor.consume("additional")?;
        match recognize_numeric_atom(cursor) {
            Ok(atom) => return Ok(atom),
            Err(_) => cursor.rollback(checkpoint),
        }
    }
    recognize_numeric_atom(cursor)
}

/// Whether an ability the permanent enters with starts at `offset`: a
/// keyword (`haste`, `first strike`) or a quoted ability.
fn entry_keyword_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    cursor.peek_ahead(offset).is_some_and(|raw| {
        parameterless_keyword_from_oracle_word(raw).is_some()
            || ((raw.eq_ignore_ascii_case("first") || raw.eq_ignore_ascii_case("double"))
                && word_at(cursor, offset + 1, "strike"))
            || matches!(raw, "\"" | "\u{201C}")
    })
}

/// `with GRANT ["and" GRANT]` (CR 614.1c): the keyword abilities (the shared
/// parameterless keyword reader) and quoted abilities (the shared quoted
/// ability compiler) the permanent enters with.
fn recognize_entry_grants(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(Vec<GrantedKeyword>, Vec<QuotedAbilityNode>)> {
    cursor.enter("replacement.entry-frame.keywords");
    cursor.consume("with")?;
    let mut keywords = Vec::new();
    let mut abilities = Vec::new();
    loop {
        if quoted_ability_starts(cursor) {
            cursor.enter("replacement.entry-frame.quoted-ability");
            abilities.push(recognize_quoted_ability(cursor, GRANTED_OBJECT_TYPE_LINE)?);
        } else {
            keywords.push(recognize_parameterless_keyword(cursor)?);
        }
        if !(word_at(cursor, 0, "and") && entry_keyword_at(cursor, 1)) {
            break;
        }
        cursor.enter("replacement.entry-frame.keywords.connector");
        cursor.consume("and")?;
    }
    Ok((keywords, abilities))
}

/// `... for each COUNTABLE` after the counters (`enters with a +1/+1 counter
/// on it for each time it was kicked`): the shared `for each` multiplier of
/// the one counter kind the permanent enters with.
/// `with COUNT [additional] KIND counter(s) on it [for each ...]`: the one
/// reader of the counters a permanent enters with, shared by the entry
/// frames and by the permanent a cast spell becomes (`cast_spell_entry.rs`).
pub(in crate::oracle::canonical) fn recognize_scaled_entry_counters(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Vec<EntryCounterNode>> {
    let mut counters = recognize_entry_counters(cursor)?;
    if for_each_count_starts(cursor) {
        scale_entry_counters(cursor, &mut counters)?;
    }
    Ok(counters)
}

fn scale_entry_counters(
    cursor: &mut OracleTokenCursor<'_>,
    counters: &mut [EntryCounterNode],
) -> MachineResult<()> {
    cursor.enter("replacement.entry-frame.counters.for-each");
    let [counter] = counters else {
        return Err(cursor.fail("one counter kind a trailing `for each` multiplies"));
    };
    let count = recognize_for_each_count(cursor)?;
    let scaled = scale_by_for_each_count(&counter.count, count);
    counter.count =
        cursor.require_value(scaled, "a literal counter quantity a `for each` scales")?;
    Ok(())
}

/// The end of an object query read inside the frame: before `on the
/// battlefield`, a comma, a period, `from` or a graveyard location `in a|your
/// graveyard`.
fn query_end(cursor: &OracleTokenCursor<'_>) -> usize {
    let mut offset = 0;
    while let Some(raw) = cursor.peek_ahead(offset) {
        if matches!(raw, "," | ".")
            || raw.eq_ignore_ascii_case("from")
            || (raw.eq_ignore_ascii_case("in")
                && (word_at(cursor, offset + 1, "a") || word_at(cursor, offset + 1, "your"))
                && word_at(cursor, offset + 2, "graveyard"))
            || (raw.eq_ignore_ascii_case("on")
                && word_at(cursor, offset + 1, "the")
                && word_at(cursor, offset + 2, "battlefield"))
        {
            break;
        }
        offset += 1;
    }
    cursor.position() + offset
}

/// An indefinite or universal determiner before a chosen object (`a`, `an`,
/// `any`).
fn consume_choice_determiner(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    let raw = cursor
        .peek()
        .filter(|raw| {
            ["a", "an", "any"]
                .iter()
                .any(|candidate| raw.eq_ignore_ascii_case(candidate))
        })
        .map(str::to_string);
    let raw = cursor.require_value(raw, "`a`, `an` or `any` before the chosen object")?;
    cursor.consume(&raw)
}

/// `as a copy of QUERY [on the battlefield] [, except EXCEPTIONS]`.
fn recognize_entry_copy(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<EntryCopyNode> {
    cursor.enter("replacement.entry-frame.copy");
    cursor.consume_phrase(&["as", "a", "copy", "of"])?;
    cursor.enter("replacement.entry-frame.copy.object");
    consume_choice_determiner(cursor)?;
    let end = query_end(cursor);
    let mut object = cursor.bounded(end, recognize_object_query)?;
    let graveyard = if word_at(cursor, 0, "in") && word_at(cursor, 2, "graveyard") {
        Some(recognize_entry_copy_graveyard(cursor, &mut object)?)
    } else {
        cursor.enter("replacement.entry-frame.copy.domain");
        cursor.require(
            object.denotes_battlefield_permanents(),
            "a battlefield permanent to copy (CR 707.2)",
        )?;
        if word_at(cursor, 0, "on") {
            cursor.consume_phrase(&["on", "the", "battlefield"])?;
            // `any creature on the battlefield with mana value less than or
            // equal to ...`: the shared postnominal list continues the
            // copied permanent's predicate after its zone (CR 400.1).
            cursor.enter("replacement.entry-frame.copy.battlefield.postnominal");
            let end = query_end_after_location(cursor);
            let head = object.predicate.clone();
            object.predicate = cursor.bounded(end, |cursor| {
                super::continue_unrelated_predicate(
                    cursor,
                    super::ObjectQueryContext::ENTERING_COPY,
                    head,
                    false,
                )
            })?;
        }
        None
    };
    let exceptions = if cursor.peek() == Some(",") && word_at(cursor, 1, "except") {
        let exceptions = recognize_copy_exceptions(cursor, false)?;
        // An entering copy has no resolving ability to keep (CR 614.1c).
        cursor.enter("replacement.entry-frame.copy-exception.this-ability");
        cursor.require(
            !exceptions.retains_this_ability,
            "an ability-created copy for `has this ability`",
        )?;
        exceptions
    } else {
        TokenCopyExceptionsNode::default()
    };
    Ok(EntryCopyNode {
        object,
        graveyard,
        exceptions,
    })
}

/// `in a graveyard` / `in your graveyard` after the copied card noun (CR
/// 400.1, 707.2), then the shared postnominal continuation of that card
/// (`that was put there from the battlefield this turn`), composed with the
/// card query. The copied object is then a card, never a controlled
/// permanent.
fn recognize_entry_copy_graveyard(
    cursor: &mut OracleTokenCursor<'_>,
    object: &mut ObjectQueryNode,
) -> MachineResult<EntryCopyGraveyard> {
    cursor.enter("replacement.entry-frame.copy.graveyard");
    cursor.require(
        object.controller.is_none()
            && !object.exclude_source
            && object.predicate.is_in_domain(super::ObjectKind::Card),
        "a card noun without a controller before its graveyard (CR 404.1)",
    )?;
    cursor.consume("in")?;
    let graveyard = if word_at(cursor, 0, "a") {
        cursor.consume("a")?;
        EntryCopyGraveyard::Any
    } else if word_at(cursor, 0, "your") {
        cursor.consume("your")?;
        EntryCopyGraveyard::Controller
    } else {
        return Err(cursor.fail("`a graveyard` or `your graveyard` holding the copied card"));
    };
    cursor.consume("graveyard")?;
    cursor.enter("replacement.entry-frame.copy.graveyard.postnominal");
    let end = query_end_after_location(cursor);
    let head = object.predicate.clone();
    object.predicate = cursor.bounded(end, |cursor| {
        super::continue_unrelated_predicate(
            cursor,
            super::ObjectQueryContext::ORDINARY,
            head,
            false,
        )
    })?;
    Ok(graveyard)
}

/// The end of the postnominal continuation after the copied card's zone:
/// before a comma or a period (the exceptions and the sentence end).
fn query_end_after_location(cursor: &OracleTokenCursor<'_>) -> usize {
    let mut offset = 0;
    while let Some(raw) = cursor.peek_ahead(offset) {
        if matches!(raw, "," | ".") {
            break;
        }
        offset += 1;
    }
    cursor.position() + offset
}

/// `choose DOMAIN` as the permanent enters.
pub(in crate::oracle::canonical) fn recognize_entry_choice(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<EntryChoiceNode> {
    cursor.enter("replacement.entry-choice.action");
    cursor.consume("choose")?;
    if super::entry_player_number::random_number_list_starts(cursor) {
        return Ok(EntryChoiceNode {
            player: LocalPlayerReference::Controller,
            domain: super::entry_player_number::recognize_random_number_list(cursor)?,
        });
    }
    cursor.enter("replacement.entry-choice.article");
    consume_choice_determiner(cursor)?;
    cursor.enter("replacement.entry-choice.domain");
    let domain = if word_at(cursor, 0, "color") {
        cursor.consume("color")?;
        let mut excluded = Vec::new();
        if word_at(cursor, 0, "other") && word_at(cursor, 1, "than") {
            cursor.enter("replacement.entry-choice.color-exclusion");
            cursor.consume_phrase(&["other", "than"])?;
            let color = cursor.peek().and_then(lookup_card_color);
            let color = cursor.require_value(color, "a color the choice excludes")?;
            cursor.consume(color.oracle_name())?;
            excluded.push(color);
        }
        EntryChoiceDomain::Color { excluded }
    } else if word_at(cursor, 0, "creature") && word_at(cursor, 1, "type") {
        cursor.consume_phrase(&["creature", "type"])?;
        EntryChoiceDomain::CreatureType
    } else if word_at(cursor, 0, "basic")
        && word_at(cursor, 1, "land")
        && word_at(cursor, 2, "type")
    {
        cursor.consume_phrase(&["basic", "land", "type"])?;
        EntryChoiceDomain::BasicLandType
    } else if word_at(cursor, 0, "card") && word_at(cursor, 1, "type") {
        cursor.consume_phrase(&["card", "type"])?;
        EntryChoiceDomain::CardType {
            excluded: recognize_excluded_card_types(cursor)?,
        }
    } else if let Some(domain) = super::entry_player_number::recognize_player_or_number(cursor)? {
        domain
    } else {
        return Err(cursor.fail(
            "a color, creature type, basic land type, card type, player or number stored on the entering permanent (CR 614.12)",
        ));
    };
    Ok(EntryChoiceNode {
        player: LocalPlayerReference::Controller,
        domain,
    })
}

/// `other than TYPE [or TYPE]` after a card-type domain: the types the
/// choice leaves out.
fn recognize_excluded_card_types(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Vec<super::ObjectCardType>> {
    use crate::oracle::characteristic_vocabulary::{AcceptedForms, lookup_card_type};
    let mut excluded = Vec::new();
    if !(word_at(cursor, 0, "other") && word_at(cursor, 1, "than")) {
        return Ok(excluded);
    }
    cursor.enter("replacement.entry-choice.card-type-exclusion");
    cursor.consume_phrase(&["other", "than"])?;
    loop {
        let stated = cursor
            .peek()
            .and_then(|raw| lookup_card_type(raw, AcceptedForms::SingularOnly));
        excluded.push(cursor.require_value(stated, "a card type the choice excludes")?);
        cursor.advance_to(cursor.position() + 1)?;
        if !word_at(cursor, 0, "or") {
            return Ok(excluded);
        }
        cursor.consume("or")?;
    }
}

/// `SOURCE|It enters STATE.` after `As SOURCE enters, choose DOMAIN.`
/// (CR 614.1c, 614.12): the state is applied by the same entry, so its
/// amounts read the choice.
fn recognize_state_after_entry_choice(
    cursor: &mut OracleTokenCursor<'_>,
    frame: &mut EntryFrameNode,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<()> {
    cursor.enter("replacement.entry-frame.state-after-choice");
    if word_at(cursor, 0, "it") {
        cursor.consume("it")?;
    } else {
        let source = recognize_entering_source(cursor, name_links, name_failure)?;
        cursor.require(
            source == LocalObjectReference::SourceSelf,
            "the current source entering the battlefield",
        )?;
    }
    recognize_entry_verb(cursor, false)?;
    let state = recognize_entering_state(cursor, name_links, name_failure)?;
    cursor.enter("replacement.entry-frame.state-after-choice.shape");
    cursor.require(
        state.copy.is_none() && state.condition.is_none(),
        "an unconditional entering state after the choice",
    )?;
    frame.tapped = state.tapped;
    frame.counters = state.counters;
    frame.keywords = state.keywords;
    frame.abilities = state.abilities;
    cursor.enter("replacement.entry-frame.state-after-choice.terminator");
    cursor.consume(".")
}

/// `if` / `unless` CONDITION, checked as the permanent enters. No effect has
/// introduced an object yet, so the shared atoms bind no sequence antecedent.
fn recognize_entry_condition(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<Option<SourceEntryConditionNode>> {
    cursor.enter("replacement.entry-frame.condition");
    let unless = if word_at(cursor, 0, "unless") {
        true
    } else if word_at(cursor, 0, "if") {
        false
    } else {
        return Ok(None);
    };
    cursor.consume(if unless { "unless" } else { "if" })?;
    let effects = EffectRecognitionContext::default();
    let context = SentenceConditionContext {
        name_links,
        name_failure,
        effects: &effects,
        card_target: None,
        card_focus: false,
        departed_targets: &[],
    };
    let condition = recognize_boolean_condition_list_before_separator(cursor, |cursor| {
        recognize_sentence_condition_atom(cursor, &context)
    })?;
    Ok(Some(SourceEntryConditionNode { condition, unless }))
}

/// A closing reminder restating the rule of a counter whose effect the
/// counter itself carries (CR 122.1d: a stun counter replaces untapping;
/// CR 122.1c: a shield counter replaces damage and destruction).
/// It adds no rule, so it is read only after such a counter, as the last
/// parenthesized group of the ability.
pub(in crate::oracle::canonical) fn recognize_intrinsic_counter_reminder<'c>(
    cursor: &mut OracleTokenCursor<'_>,
    counters: impl IntoIterator<Item = &'c CounterName>,
) -> MachineResult<()> {
    cursor.enter("replacement.entry-frame.counter-reminder");
    cursor.require(
        counters
            .into_iter()
            .any(|counter| matches!(counter.as_str(), "stun" | "shield")),
        "a reminder only after a counter with an intrinsic rule (CR 122.1c-d)",
    )?;
    cursor.consume("(")?;
    let mut depth = 1_usize;
    while depth > 0 {
        let raw = cursor
            .peek()
            .ok_or_else(|| cursor.fail("the closing parenthesis of the reminder"))?
            .to_string();
        match raw.as_str() {
            "(" => depth += 1,
            ")" => depth -= 1,
            _ => {}
        }
        cursor.consume(&raw)?;
    }
    Ok(())
}

/// `As it enters, choose DOMAIN.` after an entering-state sentence: the same
/// replacement, its pronoun bound to the source of the first sentence.
fn recognize_trailing_entry_choice(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<EntryChoiceNode>> {
    cursor.enter("replacement.entry-frame.trailing-choice");
    if !word_at(cursor, 0, "as") {
        return Ok(None);
    }
    cursor.consume_phrase(&["as", "it", "enters", ","])?;
    let choice = recognize_entry_choice(cursor)?;
    cursor.enter("replacement.entry-frame.trailing-choice.terminator");
    cursor.consume(".")?;
    Ok(Some(choice))
}

/// `ENTERING-STATE [CONDITION]` after `SOURCE enter(s)`: the one reader of
/// what a permanent enters with, shared by every entry frame.
fn recognize_entering_state(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<EnteringStateNode> {
    let mut state = EnteringStateNode::default();
    cursor.enter("replacement.entry-frame.state");
    if word_at(cursor, 0, "tapped") {
        cursor.consume("tapped")?;
        state.tapped = true;
    }
    if word_at(cursor, 0, "with") && !entry_keyword_at(cursor, 1) {
        state.counters = recognize_scaled_entry_counters(cursor)?;
    }
    // `[and] with haste`: the keyword abilities it enters with (CR 614.1c).
    let keyword_offset = usize::from(!state.counters.is_empty() && word_at(cursor, 0, "and"));
    if word_at(cursor, keyword_offset, "with") && entry_keyword_at(cursor, keyword_offset + 1) {
        if keyword_offset == 1 {
            cursor.consume("and")?;
        }
        (state.keywords, state.abilities) = recognize_entry_grants(cursor)?;
    }
    if word_at(cursor, 0, "as") && word_at(cursor, 1, "a") && word_at(cursor, 2, "copy") {
        state.copy = Some(recognize_entry_copy(cursor)?);
    }
    cursor.enter("replacement.entry-frame.state.coordination");
    cursor.require(
        !(word_at(cursor, 0, "and") && word_at(cursor, 1, "doesn't")),
        "an entering state without a coordinated untap restriction, which is a separate static ability (CR 302.6)",
    )?;
    cursor.require(
        !word_at(cursor, 0, "under"),
        "an entering state without a controller on entry",
    )?;
    state.condition = recognize_entry_condition(cursor, name_links, name_failure)?;
    cursor.enter("replacement.entry-frame.state.complete");
    cursor.require(
        state.modifies_entry(),
        "an entering state: `tapped`, counters, keywords or a copy (CR 614.1c)",
    )?;
    Ok(state)
}

/// `[You may have] SOURCE enter(s) STATE [CONDITION].` followed by an
/// optional `As it enters, choose DOMAIN.`
fn recognize_entering_state_frame(
    cursor: &mut OracleTokenCursor<'_>,
    commit: &mut CommitPoint,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<EntryFrameNode> {
    let mut frame = EntryFrameNode::empty();
    // `If CONDITION, SOURCE enters STATE.` (CR 614.1c): the leading form of
    // the entry condition, checked as the permanent enters.
    let leading_condition = if word_at(cursor, 0, "if") {
        let condition = recognize_entry_condition(cursor, name_links, name_failure)?;
        cursor.enter("replacement.entry-frame.leading-condition.separator");
        cursor.consume(",")?;
        condition
    } else {
        None
    };
    cursor.enter("replacement.entry-frame.permission");
    if word_at(cursor, 0, "you") {
        cursor.consume_phrase(&["you", "may", "have"])?;
        frame.optional = true;
    }
    // After a leading condition, `it enters` names the one object an entry
    // replacement of this frame modifies: its own entering source.
    let source = if leading_condition.is_some()
        && word_at(cursor, 0, "it")
        && cursor.peek_ahead(1).is_some_and(is_entry_verb)
    {
        cursor.enter("replacement.entry-frame.source");
        cursor.consume("it")?;
        LocalObjectReference::SourceSelf
    } else {
        recognize_entering_source(cursor, name_links, name_failure)?
    };
    cursor.require(
        source == LocalObjectReference::SourceSelf,
        "the current source entering the battlefield",
    )?;
    recognize_entry_verb(cursor, frame.optional)?;
    commit.commit();
    let state = recognize_entering_state(cursor, name_links, name_failure)?;
    cursor.enter("replacement.entry-frame.leading-condition");
    cursor.require(
        leading_condition.is_none() || state.condition.is_none(),
        "one entry condition, leading or trailing",
    )?;
    frame.tapped = state.tapped;
    frame.counters = state.counters;
    frame.keywords = state.keywords;
    frame.abilities = state.abilities;
    frame.copy = state.copy;
    frame.condition = leading_condition.or(state.condition);
    cursor.require(
        !(frame.optional && frame.condition.is_some()),
        "one applicability for an optional entry replacement",
    )?;
    cursor.enter("replacement.entry-frame.terminator");
    // A sentence ending with a quoted ability closes inside its quotation
    // marks (`... and with "Whenever ..., you gain that much life."`).
    let position = cursor.position();
    let closed_in_quote = position >= 2
        && matches!(
            cursor.token_slice(position - 2, position),
            [period, close]
                if period.raw == "." && matches!(close.raw.as_str(), "\"" | "\u{201D}")
        );
    if !(closed_in_quote && cursor.peek() != Some(".")) {
        cursor.consume(".")?;
    }
    if cursor.peek() == Some("(") {
        recognize_entry_sentence_reminder(cursor, &frame)?;
    }
    if frame.copy.is_none() && !frame.optional && frame.condition.is_none() {
        frame.choice = recognize_trailing_entry_choice(cursor)?;
    }
    frame.continuations = recognize_entry_continuations(
        cursor,
        EntryContinuationFrame {
            optional: frame.optional,
            copies_graveyard_card: frame
                .copy
                .as_ref()
                .is_some_and(|copy| copy.graveyard.is_some()),
        },
        name_links,
        name_failure,
    )?;
    if !frame.continuations.is_empty() {
        cursor.enter("replacement.entry-frame.continuation.applicability");
        // The frame's own condition gates its whole replacement; a following
        // sentence is applied independently of it.
        cursor.require(
            frame.condition.is_none(),
            "an entry sentence without its own condition before a continuation",
        )?;
        if cursor.peek() == Some("(") {
            recognize_intrinsic_counter_reminder(
                cursor,
                frame
                    .counters
                    .iter()
                    .chain(frame.continuations.iter().flat_map(continuation_counters))
                    .map(|counter| &counter.counter),
            )?;
        }
    }
    cursor.enter("replacement.entry-frame.complete");
    cursor.finish()?;
    Ok(frame)
}

/// The reminder closing an entry sentence: the rules of a keyword the
/// permanent enters with or that its copy exceptions grant (CR 207.2, the
/// shared granted-keyword reminder), else the restated rule of a counter
/// with an intrinsic rule (a stun counter, CR 122.1d).
fn recognize_entry_sentence_reminder(
    cursor: &mut OracleTokenCursor<'_>,
    frame: &EntryFrameNode,
) -> MachineResult<()> {
    let keywords = frame
        .keywords
        .iter()
        .chain(
            frame
                .copy
                .iter()
                .filter_map(|copy| copy.exceptions.changes.as_ref())
                .flat_map(|changes| changes.characteristics.keywords.iter()),
        )
        .cloned()
        .collect::<Vec<_>>();
    if keywords.is_empty() {
        return recognize_intrinsic_counter_reminder(
            cursor,
            frame.counters.iter().map(|counter| &counter.counter),
        );
    }
    cursor.enter("replacement.entry-frame.keyword-reminder");
    super::recognize_granted_keyword_reminder(cursor, &keywords, false)
}

/// The counters a continuation's entering state places.
pub(in crate::oracle::canonical) fn continuation_counters(
    continuation: &EntryContinuationNode,
) -> &[EntryCounterNode] {
    match continuation {
        EntryContinuationNode::Conditional { state, .. }
        | EntryContinuationNode::Outcome { state, .. } => &state.counters,
        EntryContinuationNode::Reflexive(_) => &[],
    }
}

/// The subject of a sentence continuing an entry: `it` before the entry verb
/// (the one object the replacement modifies) or the source itself. Only
/// another entering state of the same source continues the replacement; any
/// other instruction (`draw a card`) is not an entry modification (CR
/// 614.1c) and is never folded into it.
fn recognize_same_entering_source(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<()> {
    let source = if word_at(cursor, 0, "it") && cursor.peek_ahead(1).is_some_and(is_entry_verb) {
        cursor.consume("it")?;
        LocalObjectReference::SourceSelf
    } else if word_at(cursor, 0, "this")
        || super::source_reference_starts_at(
            cursor.position(),
            cursor.peek(),
            name_links,
            name_failure,
        )
    {
        recognize_entering_source(cursor, name_links, name_failure)?
    } else {
        return Err(cursor.fail(
            "`it enters` or `SOURCE enters`: another entering state of the same replacement (CR 614.1c)",
        ));
    };
    cursor.require(
        source == LocalObjectReference::SourceSelf,
        "the same entering source",
    )
}

/// `it enters STATE.` / `SOURCE enters STATE.` as the body of a continuation:
/// `it` names the entering source, the one object the replacement modifies.
fn recognize_continuation_entry(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<EnteringStateNode> {
    cursor.enter("replacement.entry-continuation.source");
    recognize_same_entering_source(cursor, name_links, name_failure)?;
    recognize_entry_verb(cursor, false)?;
    let state = recognize_entering_state(cursor, name_links, name_failure)?;
    cursor.enter("replacement.entry-continuation.state");
    cursor.require(
        state.copy.is_none(),
        "an entering state without a second copy (CR 707.9)",
    )?;
    cursor.enter("replacement.entry-continuation.terminator");
    cursor.consume(".")?;
    Ok(state)
}

/// The context of the program of a reflexive ability an entry choice
/// creates: the entering permanent is its source, and `that card` names the
/// card the entry copied in a graveyard.
fn reflexive_entry_context(copied_card: Option<super::CardZoneName>) -> EffectRecognitionContext {
    let mut context = super::triggered_body_context(
        EffectRecognitionContext::for_source(LocalObjectReference::SourceSelf),
        None,
    );
    context.frame.event_card = copied_card;
    context
}

/// Reads every sentence after an entry sentence: `If CONDITION, it enters
/// STATE.` (the shared sentence condition, over the cast X or the entering
/// object), `If you do|don't, it enters STATE.` and `When you do, PROGRAM`
/// after an optional entry choice. The reader stops before anything else
/// (the end, or a reminder its parent owns); an outcome after a mandatory
/// entry, or a body that is not an entering state, fails here explicitly.
pub(in crate::oracle::canonical) fn recognize_entry_continuations(
    cursor: &mut OracleTokenCursor<'_>,
    frame: EntryContinuationFrame,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<Vec<EntryContinuationNode>> {
    let mut continuations = Vec::new();
    loop {
        if super::outcome_connector_at(cursor, 0).is_some() {
            cursor.enter("replacement.entry-continuation.outcome");
            cursor.require(
                frame.optional,
                "an optional entry choice (`You may have ...`) whose outcome the connector reads",
            )?;
            let outcome = recognize_outcome_connector_after(
                cursor,
                ActionResultSlot {
                    performer: OutcomePerformer::Controller,
                },
            )?;
            if outcome == PerformanceOutcome::Reflexive {
                cursor.enter("replacement.entry-continuation.reflexive");
                let copied_card = frame
                    .copies_graveyard_card
                    .then_some(super::CardZoneName::Graveyard);
                let start = cursor.position();
                let program = super::recognize_effect_program_with_context(
                    cursor,
                    name_links,
                    name_failure,
                    &reflexive_entry_context(copied_card),
                )?;
                continuations.push(EntryContinuationNode::Reflexive(ReflexiveEntryProgram {
                    program,
                    copied_card,
                    tokens: start..cursor.position(),
                }));
            } else {
                let state = recognize_continuation_entry(cursor, name_links, name_failure)?;
                cursor.enter("replacement.entry-continuation.outcome-state");
                cursor.require(
                    state.condition.is_none(),
                    "an outcome entering state without a condition of its own",
                )?;
                continuations.push(EntryContinuationNode::Outcome { outcome, state });
            }
        } else if word_at(cursor, 0, "if") || word_at(cursor, 0, "unless") {
            let condition = recognize_entry_condition(cursor, name_links, name_failure)?;
            let condition = cursor.require_value(condition, "an entry condition")?;
            cursor.enter("replacement.entry-continuation.condition.separator");
            cursor.consume(",")?;
            let state = recognize_continuation_entry(cursor, name_links, name_failure)?;
            cursor.enter("replacement.entry-continuation.condition.state");
            cursor.require(
                state.condition.is_none(),
                "one condition for a conditional entering state",
            )?;
            continuations.push(EntryContinuationNode::Conditional { condition, state });
        } else {
            return Ok(continuations);
        }
    }
}

/// `you may COST. OUTCOME, SOURCE enters STATE [CONDITION].`: the optional
/// cost is the shared payment-action list bounded to its sentence, the
/// outcome is the shared connector with the controller as its performer, and
/// the state is the shared entering-state reader. The parent's lowering
/// decides which costs the entry replacement can apply.
fn recognize_optional_entry_cost(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<EntryOptionalCostNode> {
    cursor.enter("replacement.entry-cost.permission");
    cursor.consume_phrase(&["you", "may"])?;
    cursor.enter("replacement.entry-cost.cost");
    let mut sequence = recognize_cost_sequence(
        cursor,
        CostListGrammar {
            comma: false,
            and: false,
        },
    )?;
    cursor.require(sequence.costs.len() == 1, "one optional entry cost")?;
    let cost = sequence.costs.remove(0);
    cursor.enter("replacement.entry-cost.terminator");
    cursor.consume(".")?;
    cursor.enter("replacement.entry-cost.outcome");
    let outcome = recognize_outcome_connector_after(
        cursor,
        ActionResultSlot {
            performer: OutcomePerformer::Controller,
        },
    )?;
    cursor.require(
        outcome != PerformanceOutcome::Reflexive,
        "`If you do` or `If you don't` deciding the entering state",
    )?;
    cursor.enter("replacement.entry-cost.outcome-source");
    recognize_same_entering_source(cursor, name_links, name_failure)?;
    recognize_entry_verb(cursor, false)?;
    let state = recognize_entering_state(cursor, name_links, name_failure)?;
    cursor.enter("replacement.entry-cost.outcome-terminator");
    cursor.consume(".")?;
    Ok(EntryOptionalCostNode {
        cost,
        outcome,
        state,
    })
}

/// The entering state `COUNTERS if CONDITION` of a counted entry body just
/// closed, then an optional `The same is true for K1, ..., and Kn.`: the
/// shared keyword restatement, over the counter and the condition.
fn recognize_gated_entry_counters(
    cursor: &mut OracleTokenCursor<'_>,
    state: EnteringStateNode,
    gate: SourceEntryConditionNode,
) -> MachineResult<Vec<EntryGatedCountersNode>> {
    cursor.enter("replacement.entry-action.gated-counters");
    cursor.require(
        !gate.unless
            && !state.tapped
            && !state.counters.is_empty()
            && state.keywords.is_empty()
            && state.abilities.is_empty(),
        "only counters, gated by one `if` condition after a counted action",
    )?;
    let first = EntryGatedCountersNode {
        counters: state.counters,
        condition: gate.condition,
    };
    if !super::keyword_restatement_starts(cursor) {
        return Ok(vec![first]);
    }
    cursor.enter("replacement.entry-action.restated-counter");
    let [counter] = first.counters.as_slice() else {
        return Err(cursor.fail("a restated state with one kind of counter"));
    };
    let restated = super::keyword_of_counter(&counter.counter)
        .filter(|keyword| super::restate_condition(&first.condition, *keyword, *keyword).is_some())
        .ok_or_else(|| {
            cursor.fail("a keyword counter whose condition names the same keyword (CR 122.1b)")
        })?;
    let count = counter.count.clone();
    let mut gated = vec![first];
    for keyword in super::recognize_restated_keywords(cursor, restated)? {
        let counter = super::counter_of_keyword(keyword)
            .ok_or_else(|| cursor.fail("a keyword a counter can grant (CR 122.1b)"))?;
        let condition = super::restate_condition(&gated[0].condition, restated, keyword)
            .ok_or_else(|| cursor.fail("a rewritable restated condition"))?;
        gated.push(EntryGatedCountersNode {
            counters: vec![EntryCounterNode {
                counter,
                count: count.clone(),
            }],
            condition,
        });
    }
    cursor.enter("replacement.entry-action.restatement-terminator");
    cursor.consume(".")?;
    Ok(gated)
}

/// `[you may] VERB any number of OBJECTS. SOURCE enters STATE. [RESTRICTION]`
/// after `As SOURCE enters,`: the shared counted action, then the shared
/// entering-state reader as the second action of the body, so its
/// `for each NOUN VERBed this way` reads the counted action's result.
fn recognize_counted_entry_body(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<EntryCountedFrameNode> {
    let mut action = super::entry_replacement::recognize_entry_counted_action(cursor)?;
    cursor.enter("replacement.entry-action.outcome-source");
    recognize_same_entering_source(cursor, name_links, name_failure)?;
    recognize_entry_verb(cursor, false)?;
    let mut state = super::entry_replacement::read_with_entry_action_result(cursor, |cursor| {
        recognize_entering_state(cursor, name_links, name_failure)
    })?;
    cursor.require(
        state.copy.is_none(),
        "an entering state without a copy after a counted action",
    )?;
    cursor.enter("replacement.entry-action.outcome-terminator");
    cursor.consume(".")?;
    if let Some(gate) = state.condition.take() {
        let state =
            EntryCountedOutcome::Gated(recognize_gated_entry_counters(cursor, state, gate)?);
        return Ok(EntryCountedFrameNode { action, state });
    }
    let state = EntryCountedOutcome::Scaled(state);
    super::entry_replacement::recognize_entering_cards_restriction(cursor, &mut action)?;
    Ok(EntryCountedFrameNode { action, state })
}

/// `As SOURCE enters [the battlefield], BODY`.
fn recognize_as_enters_frame(
    cursor: &mut OracleTokenCursor<'_>,
    commit: &mut CommitPoint,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<EntryFrameNode> {
    let mut frame = EntryFrameNode::empty();
    cursor.enter("replacement.entry-frame.as");
    cursor.consume("as")?;
    let source = recognize_entering_source(cursor, name_links, name_failure)?;
    cursor.require(
        source == LocalObjectReference::SourceSelf,
        "the current source entering the battlefield",
    )?;
    recognize_entry_verb(cursor, false)?;
    cursor.enter("replacement.entry-frame.as.separator");
    cursor.consume(",")?;
    commit.commit();
    cursor.enter("replacement.entry-frame.body");
    if super::entry_replacement::entry_counted_action_starts(cursor) {
        frame.counted_action = Some(recognize_counted_entry_body(
            cursor,
            name_links,
            name_failure,
        )?);
    } else if word_at(cursor, 0, "choose") {
        frame.choice = Some(recognize_entry_choice(cursor)?);
        cursor.enter("replacement.entry-choice.terminator");
        cursor.consume(".")?;
        if cursor.peek().is_some_and(|raw| raw != "(") {
            recognize_state_after_entry_choice(cursor, &mut frame, name_links, name_failure)?;
        }
    } else if word_at(cursor, 0, "you") && word_at(cursor, 1, "may") {
        frame.optional_cost = Some(recognize_optional_entry_cost(
            cursor,
            name_links,
            name_failure,
        )?);
    } else {
        return Err(
            cursor.fail("a choice or an optional cost made as the source enters (CR 614.12)")
        );
    }
    // `(To behold a Jace, ...)`: the printed reminder of an optional keyword
    // action cost restates its rules definition (CR 207.2, 701.4a).
    if cursor.peek() == Some("(")
        && let Some(EntryOptionalCostNode {
            cost: PaymentActionNode::KeywordAction(action),
            ..
        }) = &frame.optional_cost
    {
        cursor.enter("replacement.entry-cost.reminder");
        let reminder = super::recognize_keyword_action_cost_reminder(cursor, [action]);
        cursor.require_value(
            reminder,
            "the printed reminder of the optional entry keyword action",
        )?;
    }
    cursor.enter("replacement.entry-frame.complete");
    cursor.finish()?;
    Ok(frame)
}

/// Reads one complete entry replacement of the current source. The frame
/// commits after its source and entry verb; a different ability shape is a
/// `NoMatch` the caller leaves to its siblings.
pub(in crate::oracle::canonical) fn try_recognize_entry_frame(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> ChildOutcome<EntryFrameNode> {
    cursor.transaction(|cursor, commit| {
        if word_at(cursor, 0, "as") {
            recognize_as_enters_frame(cursor, commit, name_links, name_failure)
        } else {
            recognize_entering_state_frame(cursor, commit, name_links, name_failure)
        }
    })
}

#[cfg(test)]
#[path = "entry_frame_tests.rs"]
mod tests;
