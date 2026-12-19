//! Trigger-occurrence modification (CR 603.2d): the abilities of a source
//! query, optionally restricted to the event that causes them to trigger.
//!
//! ```text
//! Multiplicity := "if" ( Occurrence "triggers"
//!                      | Cause "causes" Occurrence "to" "trigger" )
//!                 "," ("that" "ability" | "it") "triggers" N "additional" ("time" | "times") "."
//! Occurrence   := "a" "triggered" "ability" "of" ("a" | "an" | "another") ObjectQuery
//! Cause        := ("a" | "an") ObjectQuery Participle
//! Participle   := enter.PresentParticiple ["the" "battlefield"] | attack.PresentParticiple
//! ```
//!
//! The causing event is the shared object query plus one event verb of the
//! lexicon in its present-participle (nominalized) form; the parent lowers it.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    NumericAtom, ObjectQueryContext, RelatedObjectQueryNode, VerbForm, VerbLemma, is_verb_form,
    recognize_numeric_atom, recognize_object_noun_query,
};

/// The event whose occurrence causes the modified abilities to trigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum TriggerCauseEvent {
    /// The object enters the battlefield (CR 603.6a).
    Entered,
    /// The object is declared as an attacker (CR 508.1, 508.3a).
    Attacked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct TriggerCauseNode {
    pub object: RelatedObjectQueryNode,
    pub event: TriggerCauseEvent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct TriggerMultiplicityNode {
    pub cause: Option<TriggerCauseNode>,
    pub sources: RelatedObjectQueryNode,
    /// `another`: the modifier's own source is not one of the sources.
    pub exclude_source: bool,
    pub additional: i32,
}

/// The cause: an indefinite object query and one nominalized event verb.
fn recognize_trigger_cause(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<TriggerCauseNode> {
    cursor.enter("trigger-multiplicity.cause-object");
    let article = cursor
        .peek()
        .filter(|word| word.eq_ignore_ascii_case("a") || word.eq_ignore_ascii_case("an"))
        .ok_or_else(|| cursor.fail("an indefinite causing object query"))?
        .to_string();
    cursor.consume(&article)?;
    // `causes` closes the nominalized event; its event verb is the last
    // entering/attacking participle before it. The object query is read
    // within that bound, so `a creature attacking` is the attack event, not
    // the attacking-state qualifier of an object.
    let event_verb = |raw: &str| {
        [VerbLemma::Enter, VerbLemma::Attack]
            .iter()
            .any(|lemma| is_verb_form(raw, *lemma, VerbForm::PresentParticiple))
    };
    let causes = (0..)
        .map_while(|offset| cursor.peek_ahead(offset).map(|raw| (offset, raw)))
        .find(|(_, raw)| raw.eq_ignore_ascii_case("causes"))
        .map(|(offset, _)| offset);
    let participle = causes.and_then(|causes| {
        (0..causes)
            .rev()
            .find(|offset| cursor.peek_ahead(*offset).is_some_and(event_verb))
    });
    let read_object = |cursor: &mut OracleTokenCursor<'_>| {
        recognize_object_noun_query(cursor, ObjectQueryContext::ORDINARY)?
            .into_related_query(cursor)
    };
    let object = match participle {
        Some(offset) => cursor.bounded(cursor.position() + offset, read_object)?,
        None => read_object(cursor)?,
    };
    cursor.enter("trigger-multiplicity.cause-event");
    let raw = cursor.peek().unwrap_or_default().to_string();
    let participle = |lemma| is_verb_form(&raw, lemma, VerbForm::PresentParticiple);
    let event = if participle(VerbLemma::Enter) {
        cursor.consume(&raw)?;
        if cursor.peek().is_some_and(|w| w.eq_ignore_ascii_case("the")) {
            cursor.consume_phrase(&["the", "battlefield"])?;
        }
        TriggerCauseEvent::Entered
    } else if participle(VerbLemma::Attack) {
        cursor.consume(&raw)?;
        TriggerCauseEvent::Attacked
    } else {
        return Err(
            cursor.fail("a causing event the runtime records: the object entering or attacking")
        );
    };
    cursor.enter("trigger-multiplicity.cause-alternative");
    cursor.require(
        !cursor.peek().is_some_and(|w| w.eq_ignore_ascii_case("or")),
        "one causing event, not a disjunction of events",
    )?;
    Ok(TriggerCauseNode { object, event })
}

/// `a triggered ability of (a|an|another) SOURCE-QUERY`.
fn recognize_occurrence(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(RelatedObjectQueryNode, bool)> {
    cursor.enter("trigger-multiplicity.subject");
    cursor.consume_phrase(&["a", "triggered", "ability", "of"])?;
    let determiner = cursor
        .peek()
        .filter(|word| {
            ["a", "an", "another"]
                .iter()
                .any(|d| word.eq_ignore_ascii_case(d))
        })
        .ok_or_else(|| cursor.fail("an indefinite object-query article or another"))?
        .to_string();
    cursor.consume(&determiner)?;
    let sources = recognize_object_noun_query(cursor, ObjectQueryContext::ORDINARY)?
        .into_related_query(cursor)?;
    Ok((sources, determiner.eq_ignore_ascii_case("another")))
}

pub(in crate::oracle::canonical) fn recognize_trigger_multiplicity(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<TriggerMultiplicityNode> {
    cursor.enter("trigger-multiplicity.subject");
    cursor.consume("if")?;
    let caused = !(cursor.peek().is_some_and(|w| w.eq_ignore_ascii_case("a"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|w| w.eq_ignore_ascii_case("triggered")));
    let (cause, (sources, exclude_source)) = if caused {
        let cause = recognize_trigger_cause(cursor)?;
        cursor.enter("trigger-multiplicity.causation");
        cursor.consume("causes")?;
        let occurrence = recognize_occurrence(cursor)?;
        cursor.enter("trigger-multiplicity.causation");
        cursor.consume_phrase(&["to", "trigger"])?;
        (Some(cause), occurrence)
    } else {
        let occurrence = recognize_occurrence(cursor)?;
        cursor.enter("trigger-multiplicity.occurrence");
        cursor.consume("triggers")?;
        (None, occurrence)
    };
    cursor.enter("trigger-multiplicity.occurrence");
    cursor.consume(",")?;
    if cursor.peek().is_some_and(|w| w.eq_ignore_ascii_case("it")) {
        cursor.consume("it")?;
    } else {
        cursor.consume_phrase(&["that", "ability"])?;
    }
    cursor.consume("triggers")?;
    let additional = recognize_numeric_atom(cursor)?;
    cursor.enter("trigger-multiplicity.additional");
    let NumericAtom::Integer(value) = additional else {
        return Err(cursor.fail("a fixed positive additional occurrence count"));
    };
    let additional = i32::try_from(value)
        .ok()
        .filter(|v| *v > 0)
        .ok_or_else(|| cursor.fail("a positive executable additional occurrence count"))?;
    cursor.consume("additional")?;
    cursor.consume(if additional == 1 { "time" } else { "times" })?;
    cursor.consume(".")?;
    cursor.finish()?;
    Ok(TriggerMultiplicityNode {
        cause,
        sources,
        exclude_source,
        additional,
    })
}
