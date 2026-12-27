//! `The same is true for K1, ..., and Kn.` and `Do the same for K1, ..., and
//! Kn.` (CR 608.2c): the sentence restates the conditional keyword sentence
//! just closed once per listed keyword (`this creature gains flying until end
//! of turn if you control a creature with flying. The same is true for first
//! strike, ...`; `If that creature has haste, put a haste counter on this
//! creature. Do the same for flying, ...`).
//!
//! ```text
//! Restatement := Introducer KeywordList
//! Introducer  := "the" "same" "is" "true" "for" | "do" "the" "same" "for"
//! ```
//!
//! The restated sentence must be one grant of exactly one parameterless
//! keyword K0, or one placement of K0 counters (CR 122.1b), gated as a whole
//! by one condition that names K0. Each restatement is that action and that
//! condition with every K0 replaced by Ki, gated on its own: the shared
//! keyword list reads the keywords, and the shared conditional, action and
//! lowering own everything else. The entry replacements restate the counters
//! of their entering state the same way (`entry_frame.rs`). A closed sentence
//! of any other shape, a condition that does not name K0, or a condition part
//! this child cannot rewrite fails explicitly; nothing is restated
//! approximately.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    BooleanConditionNode, ConditionAtom, ConditionNumber, CounterChangeDirection, CounterKindsNode,
    GrantedKeyword, LocalEffectNode, NumericExpression, ObjectPredicate, PermanentOperandNode,
    PlayerStateMeasure, ReferencedObjectConditionNode, SentenceConditionNode,
    SentenceConditionalNode, recognize_effect_owned_keyword_list,
};
use crate::oracle::counter_name::CounterName;

/// The introducers of a restatement.
const INTRODUCERS: [&[&str]; 2] = [
    &["the", "same", "is", "true", "for"],
    &["do", "the", "same", "for"],
];

/// The keywords a counter can grant and the counter's name (CR 122.1b), for
/// the keyword counters the engine reads as keywords; any other keyword
/// fails the restatement.
const KEYWORD_COUNTERS: [(GrantedKeyword, &str); 12] = [
    (GrantedKeyword::Flying, "flying"),
    (GrantedKeyword::FirstStrike, "first strike"),
    (GrantedKeyword::DoubleStrike, "double strike"),
    (GrantedKeyword::Deathtouch, "deathtouch"),
    (GrantedKeyword::Haste, "haste"),
    (GrantedKeyword::Hexproof, "hexproof"),
    (GrantedKeyword::Indestructible, "indestructible"),
    (GrantedKeyword::Lifelink, "lifelink"),
    (GrantedKeyword::Menace, "menace"),
    (GrantedKeyword::Reach, "reach"),
    (GrantedKeyword::Trample, "trample"),
    (GrantedKeyword::Vigilance, "vigilance"),
];

/// The keyword a keyword counter grants (CR 122.1b).
pub(in crate::oracle::canonical) fn keyword_of_counter(
    counter: &CounterName,
) -> Option<GrantedKeyword> {
    KEYWORD_COUNTERS
        .iter()
        .find(|(_, name)| *counter == *name)
        .map(|(keyword, _)| *keyword)
}

/// The counter that grants `keyword` (CR 122.1b).
pub(in crate::oracle::canonical) fn counter_of_keyword(
    keyword: GrantedKeyword,
) -> Option<CounterName> {
    KEYWORD_COUNTERS
        .iter()
        .find(|(granted, _)| *granted == keyword)
        .and_then(|(_, name)| CounterName::from_parts([*name]))
}

/// One restated sentence: the gated action and its rewritten condition.
pub(in crate::oracle::canonical) struct RestatedKeywordSentence {
    pub effect: LocalEffectNode,
    pub condition: SentenceConditionNode,
}

/// The introducer at the cursor, if any.
fn introducer_at(cursor: &OracleTokenCursor<'_>) -> Option<&'static [&'static str]> {
    INTRODUCERS.into_iter().find(|introducer| {
        introducer.iter().enumerate().all(|(offset, word)| {
            cursor
                .peek_ahead(offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
    })
}

/// Lexical claim only: `the same is true for`, `do the same for`.
pub(in crate::oracle::canonical) fn keyword_restatement_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    introducer_at(cursor).is_some()
}

/// Reads `INTRODUCER K1, ..., and Kn` up to its period: distinct keywords
/// other than `restated`, the keyword of the restated sentence.
pub(in crate::oracle::canonical) fn recognize_restated_keywords(
    cursor: &mut OracleTokenCursor<'_>,
    restated: GrantedKeyword,
) -> MachineResult<Vec<GrantedKeyword>> {
    cursor.enter("sequence.keyword-restatement.introducer");
    let introducer = introducer_at(cursor);
    let introducer = cursor.require_value(introducer, "`the same is true for`")?;
    cursor.consume_phrase(introducer)?;
    cursor.enter("sequence.keyword-restatement.keywords");
    let keywords = recognize_effect_owned_keyword_list(cursor)?;
    cursor.require(
        keywords
            .iter()
            .enumerate()
            .all(|(index, keyword)| *keyword != restated && !keywords[..index].contains(keyword)),
        "distinct keywords other than the restated one",
    )?;
    cursor.enter("sequence.keyword-restatement.end");
    cursor.require(
        matches!(cursor.peek(), None | Some(".")),
        "the end of the restatement",
    )?;
    Ok(keywords)
}

/// `condition` with every `from` replaced by `to`. `None` when it names
/// `from` nowhere or has a part this rewrite cannot reach.
pub(in crate::oracle::canonical) fn restate_condition(
    condition: &SentenceConditionNode,
    from: GrantedKeyword,
    to: GrantedKeyword,
) -> Option<SentenceConditionNode> {
    let mut occurrences = 0;
    substitute_condition(condition, from, to, &mut occurrences).filter(|_| occurrences > 0)
}

/// The one keyword a restatable action names.
fn restated_keyword(
    cursor: &OracleTokenCursor<'_>,
    effect: &LocalEffectNode,
) -> MachineResult<GrantedKeyword> {
    match effect {
        LocalEffectNode::TemporaryKeywordGrant(grant) => {
            let [restated] = grant.keywords.as_slice() else {
                return Err(cursor.fail("a restated grant of exactly one keyword"));
            };
            cursor.require(
                grant.abilities.is_empty()
                    && !matches!(grant.objects, PermanentOperandNode::Targets(_)),
                "a restated grant without quoted abilities or declared targets",
            )?;
            Ok(*restated)
        }
        LocalEffectNode::PutCounters(placement) => {
            cursor.require(
                placement.direction == CounterChangeDirection::Put
                    && placement.kinds == CounterKindsNode::Single
                    && !matches!(placement.permanent, PermanentOperandNode::Targets(_)),
                "a restated placement of one kind of counter without declared targets",
            )?;
            cursor.require_value(
                keyword_of_counter(&placement.counter),
                "a restated keyword counter",
            )
        }
        _ => Err(cursor.fail("one keyword grant in the restated sentence")),
    }
}

/// `effect` with its keyword replaced by `keyword`.
fn restate_effect(effect: &LocalEffectNode, keyword: GrantedKeyword) -> Option<LocalEffectNode> {
    match effect {
        LocalEffectNode::TemporaryKeywordGrant(grant) => {
            let mut grant = grant.clone();
            grant.keywords = vec![keyword];
            Some(LocalEffectNode::TemporaryKeywordGrant(grant))
        }
        LocalEffectNode::PutCounters(placement) => {
            let mut placement = placement.clone();
            placement.counter = counter_of_keyword(keyword)?;
            Some(LocalEffectNode::PutCounters(placement))
        }
        _ => None,
    }
}

/// Reads the restatement after the sentence that starts at `sentence_start`
/// closed. The enclosing sequence pushes each restated sentence as its own
/// gated action and consumes the final period.
pub(in crate::oracle::canonical) fn recognize_keyword_restatement(
    cursor: &mut OracleTokenCursor<'_>,
    effects: &[LocalEffectNode],
    conditionals: &[SentenceConditionalNode],
    sentence_start: usize,
) -> MachineResult<Vec<RestatedKeywordSentence>> {
    cursor.enter("sequence.keyword-restatement.antecedent");
    let [effect] = effects.get(sentence_start..).unwrap_or(&[]) else {
        return Err(cursor.fail("one keyword grant in the restated sentence"));
    };
    let restated = restated_keyword(cursor, effect)?;
    let gate = conditionals
        .last()
        .filter(|gate| {
            gate.then_first == sentence_start
                && gate.then_end == sentence_start + 1
                && gate.else_end.is_none()
        })
        .ok_or_else(|| cursor.fail("a restated action gated by one condition"))?;
    cursor.require(
        restate_condition(&gate.condition, restated, restated).is_some(),
        "a restated condition that names the granted keyword",
    )?;
    recognize_restated_keywords(cursor, restated)?
        .into_iter()
        .map(|keyword| {
            Ok(RestatedKeywordSentence {
                effect: restate_effect(effect, keyword)
                    .ok_or_else(|| cursor.fail("a keyword a counter can grant (CR 122.1b)"))?,
                condition: restate_condition(&gate.condition, restated, keyword)
                    .ok_or_else(|| cursor.fail("a rewritable restated condition"))?,
            })
        })
        .collect()
}

/// `node` with every `HasKeyword(from)` replaced by `HasKeyword(to)`,
/// counting the replacements. `None` for a condition part that may name a
/// keyword this rewrite cannot reach.
fn substitute_condition(
    node: &SentenceConditionNode,
    from: GrantedKeyword,
    to: GrantedKeyword,
    occurrences: &mut usize,
) -> Option<SentenceConditionNode> {
    Some(match node {
        BooleanConditionNode::Atom(atom) => {
            BooleanConditionNode::Atom(substitute_atom(atom, from, to, occurrences)?)
        }
        BooleanConditionNode::And(operands) => BooleanConditionNode::And(
            operands
                .iter()
                .map(|operand| substitute_condition(operand, from, to, occurrences))
                .collect::<Option<_>>()?,
        ),
        BooleanConditionNode::Or(operands) => BooleanConditionNode::Or(
            operands
                .iter()
                .map(|operand| substitute_condition(operand, from, to, occurrences))
                .collect::<Option<_>>()?,
        ),
        BooleanConditionNode::Not(operand) => BooleanConditionNode::Not(Box::new(
            substitute_condition(operand, from, to, occurrences)?,
        )),
    })
}

fn substitute_atom(
    atom: &ConditionAtom,
    from: GrantedKeyword,
    to: GrantedKeyword,
    occurrences: &mut usize,
) -> Option<ConditionAtom> {
    Some(match atom {
        ConditionAtom::Compare(comparison) => {
            let mut comparison = comparison.clone();
            comparison.left = substitute_number(&comparison.left, from, to, occurrences)?;
            comparison.right = substitute_number(&comparison.right, from, to, occurrences)?;
            ConditionAtom::Compare(comparison)
        }
        ConditionAtom::ObjectSatisfies(object) => {
            ConditionAtom::ObjectSatisfies(ReferencedObjectConditionNode {
                object: object.object,
                predicate: substitute_predicate(&object.predicate, from, to, occurrences)?,
            })
        }
        _ => return None,
    })
}

fn substitute_number(
    number: &ConditionNumber,
    from: GrantedKeyword,
    to: GrantedKeyword,
    occurrences: &mut usize,
) -> Option<ConditionNumber> {
    Some(match number {
        ConditionNumber::Integer(value) => ConditionNumber::Integer(*value),
        ConditionNumber::Player(measure) => {
            ConditionNumber::Player(substitute_measure(measure, from, to, occurrences)?)
        }
        ConditionNumber::GreatestOpponent(measure) => {
            ConditionNumber::GreatestOpponent(substitute_measure(measure, from, to, occurrences)?)
        }
        ConditionNumber::LeastOpponent(measure) => {
            ConditionNumber::LeastOpponent(substitute_measure(measure, from, to, occurrences)?)
        }
        ConditionNumber::ControllerMeasure(measure) => {
            ConditionNumber::ControllerMeasure(substitute_measure(measure, from, to, occurrences)?)
        }
        // `a creature you control has flying`: the quantified state atom's
        // count of permanents (CR 109.4).
        ConditionNumber::Expression(NumericExpression::PermanentCount(count)) => {
            let mut count = count.clone();
            count.predicate = substitute_predicate(&count.predicate, from, to, occurrences)?;
            ConditionNumber::Expression(NumericExpression::PermanentCount(count))
        }
        // `a card discarded this way has flying`: the restated result.
        ConditionNumber::ActionResultObjects(reference) => {
            let mut reference = reference.clone();
            reference.predicate =
                substitute_predicate(&reference.predicate, from, to, occurrences)?;
            ConditionNumber::ActionResultObjects(reference)
        }
        ConditionNumber::Expression(_) | ConditionNumber::CreatedTokens => return None,
    })
}

fn substitute_measure(
    measure: &PlayerStateMeasure,
    from: GrantedKeyword,
    to: GrantedKeyword,
    occurrences: &mut usize,
) -> Option<PlayerStateMeasure> {
    Some(match measure {
        PlayerStateMeasure::ControlledPermanents {
            predicate,
            exclude_source,
        } => PlayerStateMeasure::ControlledPermanents {
            predicate: substitute_predicate(predicate, from, to, occurrences)?,
            exclude_source: *exclude_source,
        },
        PlayerStateMeasure::CardsInZone { zone, predicate } => PlayerStateMeasure::CardsInZone {
            zone: *zone,
            predicate: substitute_predicate(predicate, from, to, occurrences)?,
        },
        PlayerStateMeasure::SpellsCastThisTurn(predicate) => {
            PlayerStateMeasure::SpellsCastThisTurn(match predicate {
                Some(predicate) => Some(substitute_predicate(predicate, from, to, occurrences)?),
                None => None,
            })
        }
        PlayerStateMeasure::Life
        | PlayerStateMeasure::PlayerCounters(_)
        | PlayerStateMeasure::CardsDrawnThisTurn
        | PlayerStateMeasure::PartySize
        | PlayerStateMeasure::ActionsPerformedThisTurn(_)
        | PlayerStateMeasure::DamageDealtBySourceThisTurn => measure.clone(),
    })
}

fn substitute_predicate(
    predicate: &ObjectPredicate,
    from: GrantedKeyword,
    to: GrantedKeyword,
    occurrences: &mut usize,
) -> Option<ObjectPredicate> {
    Some(match predicate {
        ObjectPredicate::HasKeyword(keyword) if *keyword == from => {
            *occurrences += 1;
            ObjectPredicate::HasKeyword(to)
        }
        ObjectPredicate::Not(operand) => ObjectPredicate::Not(Box::new(substitute_predicate(
            operand,
            from,
            to,
            occurrences,
        )?)),
        ObjectPredicate::Intersection(operands) => ObjectPredicate::Intersection(
            operands
                .iter()
                .map(|operand| substitute_predicate(operand, from, to, occurrences))
                .collect::<Option<_>>()?,
        ),
        ObjectPredicate::Union(operands) => ObjectPredicate::Union(
            operands
                .iter()
                .map(|operand| substitute_predicate(operand, from, to, occurrences))
                .collect::<Option<_>>()?,
        ),
        // A numeric comparison may count objects with the keyword.
        ObjectPredicate::NumericComparison { .. } => return None,
        other => other.clone(),
    })
}
