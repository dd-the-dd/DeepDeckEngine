//! `The same is true for K1, ..., and Kn.` (CR 608.2c): the sentence restates
//! the conditional keyword grant of the sentence just closed once per listed
//! keyword (`this creature gains flying until end of turn if you control a
//! creature with flying. The same is true for first strike, ...`).
//!
//! ```text
//! Restatement := "the" "same" "is" "true" "for" KeywordList
//! ```
//!
//! The restated sentence must be one keyword grant of exactly one
//! parameterless keyword K0, gated as a whole by one postposed condition
//! that names K0 exactly once. Each restatement is that grant and that
//! condition with K0 replaced by Ki, gated on its own: the shared keyword
//! list reads the keywords, and the shared conditional, grant and lowering
//! own everything else. A closed sentence of any other shape, a condition
//! that does not name K0 exactly once, or a condition part this child cannot
//! rewrite fails explicitly; nothing is restated approximately.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    BooleanConditionNode, ConditionAtom, ConditionNumber, GrantedKeyword, LocalEffectNode,
    NumericExpression, ObjectPredicate, PermanentOperandNode, PlayerStateMeasure,
    ReferencedObjectConditionNode, SentenceConditionNode, SentenceConditionalNode,
    recognize_effect_owned_keyword_list,
};

/// One restated sentence: the gated grant and its rewritten condition.
pub(in crate::oracle::canonical) struct RestatedKeywordSentence {
    pub effect: LocalEffectNode,
    pub condition: SentenceConditionNode,
}

/// Lexical claim only: `the same is true for`.
pub(in crate::oracle::canonical) fn keyword_restatement_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    ["the", "same", "is", "true", "for"]
        .iter()
        .enumerate()
        .all(|(offset, word)| {
            cursor
                .peek_ahead(offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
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
    let [LocalEffectNode::TemporaryKeywordGrant(grant)] =
        effects.get(sentence_start..).unwrap_or(&[])
    else {
        return Err(cursor.fail("one keyword grant in the restated sentence"));
    };
    let [restated] = grant.keywords.as_slice() else {
        return Err(cursor.fail("a restated grant of exactly one keyword"));
    };
    cursor.require(
        grant.abilities.is_empty() && !matches!(grant.objects, PermanentOperandNode::Targets(_)),
        "a restated grant without quoted abilities or declared targets",
    )?;
    let gate = conditionals
        .last()
        .filter(|gate| {
            gate.then_first == sentence_start
                && gate.then_end == sentence_start + 1
                && gate.else_end.is_none()
        })
        .ok_or_else(|| cursor.fail("a restated grant gated by one postposed condition"))?;
    let mut occurrences = 0;
    let rewritable = substitute_condition(&gate.condition, *restated, *restated, &mut occurrences);
    cursor.require(
        rewritable.is_some() && occurrences == 1,
        "a restated condition that names the granted keyword exactly once",
    )?;
    cursor.enter("sequence.keyword-restatement.introducer");
    cursor.consume_phrase(&["the", "same", "is", "true", "for"])?;
    cursor.enter("sequence.keyword-restatement.keywords");
    let keywords = recognize_effect_owned_keyword_list(cursor)?;
    cursor.require(
        keywords
            .iter()
            .enumerate()
            .all(|(index, keyword)| *keyword != *restated && !keywords[..index].contains(keyword)),
        "distinct keywords other than the restated one",
    )?;
    cursor.enter("sequence.keyword-restatement.end");
    cursor.require(
        matches!(cursor.peek(), None | Some(".")),
        "the end of the restatement",
    )?;
    keywords
        .into_iter()
        .map(|keyword| {
            let mut occurrences = 0;
            let condition =
                substitute_condition(&gate.condition, *restated, keyword, &mut occurrences)
                    .ok_or_else(|| cursor.fail("a rewritable restated condition"))?;
            let mut restated_grant = grant.clone();
            restated_grant.keywords = vec![keyword];
            Ok(RestatedKeywordSentence {
                effect: LocalEffectNode::TemporaryKeywordGrant(restated_grant),
                condition,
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
        ConditionNumber::Expression(_) | ConditionNumber::ActionResultObjects(_) => return None,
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
        | PlayerStateMeasure::ActionsPerformedThisTurn(_) => measure.clone(),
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
