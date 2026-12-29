use super::super::{MachineResult, OracleTokenCursor};
use super::{
    LocalObjectReference, ObjectQueryNode, SpellCastQueryNode, recognize_object_query,
    recognize_spell_cast_collection,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CounterProhibitionSubjectNode {
    SourceSelf(LocalObjectReference),
    ObjectSet(ObjectQueryNode),
    /// `SPELLS [PLAYER cast] can't be countered`: the shared spell
    /// collection with its optional caster relation (CR 601.2, 701.6).
    CastSpells(SpellCastQueryNode),
}

/// `can't` / `cannot` at the cursor.
fn negation_follows(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("can't") || raw.eq_ignore_ascii_case("cannot"))
}

/// The spell subject: an object set (`spells you control`) or, when that
/// reading does not reach the negation, the spell collection with a cast
/// relation (`creature spells you cast`, `spells`).
fn recognize_spell_subject(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CounterProhibitionSubjectNode> {
    let mut trial = cursor.clone();
    if let Ok(query) = recognize_object_query(&mut trial)
        && negation_follows(&trial)
    {
        *cursor = trial;
        return Ok(CounterProhibitionSubjectNode::ObjectSet(query));
    }
    recognize_spell_cast_collection(cursor).map(CounterProhibitionSubjectNode::CastSpells)
}

/// `SPELLS can't be countered` without its terminator, for a parent that
/// owns the rest of the clause (a temporary rule's lifetime, CR 611.2a):
/// the shared spell-set subject (`spells you control`, `creature spells
/// you cast`, `other spells you control`) and the passive prohibition (CR
/// 701.6). A determined subject (`target spell`, `that spell`, `this
/// spell`) is a declared or referenced stack object, never a set: it is
/// refused before any token is read. The flag is `true` when the cast
/// relation of the subject stated the rule's lifetime (`you cast this turn`).
pub(in crate::oracle::canonical) fn recognize_spell_set_counter_prohibition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(CounterProhibitionSubjectNode, bool)> {
    cursor.enter("counter-prohibition.spell-set.subject");
    cursor.require(
        cursor.peek().is_some_and(|raw| {
            ![
                "target", "that", "this", "it", "the", "those", "a", "an", "each", "another",
            ]
            .iter()
            .any(|determiner| raw.eq_ignore_ascii_case(determiner))
        }),
        "an undetermined spell set",
    )?;
    let subject = recognize_spell_subject(cursor)?;
    // `Creature spells you cast this turn can't be countered`: the period of
    // the cast relation, which the temporary-rule parent reads as the rule's
    // lifetime (CR 611.2a). Only a cast relation states one here.
    let period = matches!(
        &subject,
        CounterProhibitionSubjectNode::CastSpells(spells) if spells.caster.is_some()
    ) && cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("this"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("turn"))
        && cursor.peek_ahead(2).is_some_and(|raw| {
            raw.eq_ignore_ascii_case("can't") || raw.eq_ignore_ascii_case("cannot")
        });
    if period {
        cursor.enter("counter-prohibition.spell-set.period");
        cursor.consume_phrase(&["this", "turn"])?;
    }
    cursor.enter("counter-prohibition.spell-set.negation");
    let negation = cursor
        .peek()
        .filter(|_| negation_follows(cursor))
        .ok_or_else(|| cursor.fail("`can't` or `cannot`"))?
        .to_string();
    cursor.consume(&negation)?;
    cursor.consume("be")?;
    cursor.enter("counter-prohibition.spell-set.action");
    let participle = cursor
        .peek()
        .filter(|raw| {
            super::is_verb_form(
                raw,
                super::VerbLemma::Counter,
                super::VerbForm::PastParticiple,
            )
        })
        .ok_or_else(|| cursor.fail("`countered`"))?
        .to_string();
    cursor.consume(&participle)?;
    Ok((subject, period))
}

/// The passive action a stack-object prohibition forbids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ProhibitedStackAction {
    /// `can't be countered` (CR 701.6).
    Countered,
    /// `can't be copied` (CR 707.10): an effect that would copy the spell
    /// creates no copy of it.
    Copied,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CounterProhibitionNode {
    pub subject: CounterProhibitionSubjectNode,
    pub action: ProhibitedStackAction,
    /// `SPELLS and abilities can't be countered`: the coordinated second
    /// subject, every activated or triggered ability on the stack (CR
    /// 113.7a, 701.6a). The parent decides which spell sets it can share
    /// that scope with.
    pub abilities: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CounterProhibitionState {
    Subject,
    Negation,
    Passive,
    Action,
    Terminator,
    Complete,
}

pub(in crate::oracle::canonical) fn recognize_counter_prohibition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CounterProhibitionNode> {
    let mut state = CounterProhibitionState::Subject;
    let mut subject = None;
    let mut action = ProhibitedStackAction::Countered;
    let mut abilities = false;
    loop {
        state = match state {
            CounterProhibitionState::Subject => {
                cursor.enter("counter-prohibition.subject");
                subject = Some(
                    if cursor
                        .peek()
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("this"))
                    {
                        cursor.enter("counter-prohibition.reference.demonstrative");
                        cursor.consume_phrase(&["this", "spell"])?;
                        CounterProhibitionSubjectNode::SourceSelf(LocalObjectReference::SourceSelf)
                    } else {
                        recognize_spell_subject(cursor)?
                    },
                );
                if !matches!(subject, Some(CounterProhibitionSubjectNode::SourceSelf(_)))
                    && cursor
                        .peek()
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("and"))
                    && cursor
                        .peek_ahead(1)
                        .is_some_and(|raw| raw.eq_ignore_ascii_case("abilities"))
                {
                    cursor.enter("counter-prohibition.subject.abilities");
                    cursor.consume_phrase(&["and", "abilities"])?;
                    abilities = true;
                }
                CounterProhibitionState::Negation
            }
            CounterProhibitionState::Negation => {
                cursor.enter("counter-prohibition.negation");
                let negation = cursor
                    .peek()
                    .filter(|raw| {
                        raw.eq_ignore_ascii_case("can't") || raw.eq_ignore_ascii_case("cannot")
                    })
                    .ok_or_else(|| cursor.fail("`can't` or `cannot`"))?
                    .to_string();
                cursor.consume(&negation)?;
                CounterProhibitionState::Passive
            }
            CounterProhibitionState::Passive => {
                cursor.enter("counter-prohibition.passive");
                cursor.consume("be")?;
                CounterProhibitionState::Action
            }
            CounterProhibitionState::Action => {
                cursor.enter("counter-prohibition.action");
                // `can't be copied` is the source spell's own prohibition
                // only: a copy prohibition over a spell set has no runtime
                // reader and stays an explicit failure here.
                let copied = cursor.peek().is_some_and(|raw| {
                    super::is_verb_form(
                        raw,
                        super::VerbLemma::Copy,
                        super::VerbForm::PastParticiple,
                    )
                });
                if copied {
                    cursor.enter("counter-prohibition.action.copy");
                    cursor.require(
                        matches!(subject, Some(CounterProhibitionSubjectNode::SourceSelf(_))),
                        "the source spell itself (`This spell can't be copied`)",
                    )?;
                    cursor.consume("copied")?;
                    action = ProhibitedStackAction::Copied;
                } else {
                    cursor.consume("countered")?;
                }
                CounterProhibitionState::Terminator
            }
            CounterProhibitionState::Terminator => {
                cursor.enter("counter-prohibition.terminator");
                cursor.consume(".")?;
                // `(This includes by the ward ability.)` restates that a
                // ward trigger's counter is a counter too (CR 702.21a); it
                // adds no rule and only follows the spell's own prohibition.
                if cursor.peek() == Some("(")
                    && action == ProhibitedStackAction::Countered
                    && matches!(subject, Some(CounterProhibitionSubjectNode::SourceSelf(_)))
                {
                    cursor.enter("counter-prohibition.ward-reminder");
                    cursor.consume_phrase(&[
                        "(", "this", "includes", "by", "the", "ward", "ability", ".", ")",
                    ])?;
                }
                CounterProhibitionState::Complete
            }
            CounterProhibitionState::Complete => {
                cursor.enter("counter-prohibition.complete");
                cursor.finish()?;
                return Ok(CounterProhibitionNode {
                    subject: cursor
                        .require_value(subject, "a populated counter-prohibition subject")?,
                    action,
                    abilities,
                });
            }
        };
    }
}

#[cfg(test)]
#[path = "counter_prohibition_tests.rs"]
mod tests;
