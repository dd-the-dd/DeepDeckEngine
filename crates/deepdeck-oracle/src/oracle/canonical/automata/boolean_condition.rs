use super::super::{MachineResult, OracleTokenCursor, parse_number_word};
use super::{
    ConditionAtom, ContextualListConnector, ContextualListPolicy, recognize_contextual_list,
    recognize_contextual_list_before_separator, recognize_controlled_permanent_count_query,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum BooleanConditionNode<A = ConditionAtom> {
    Atom(A),
    And(Vec<BooleanConditionNode<A>>),
    Or(Vec<BooleanConditionNode<A>>),
    Not(Box<BooleanConditionNode<A>>),
}

/// Recognizes an arbitrary-length Boolean list over a parent-supplied atom
/// grammar. The generic layer owns only Boolean negation, list punctuation,
/// and precedence; it never reparses an atom's source text.
pub(in crate::oracle::canonical) fn recognize_boolean_condition_list<A>(
    cursor: &mut OracleTokenCursor<'_>,
    mut recognize_atom: impl FnMut(&mut OracleTokenCursor<'_>) -> MachineResult<A>,
) -> MachineResult<BooleanConditionNode<A>> {
    let list = recognize_contextual_list(
        cursor,
        ContextualListPolicy::serial(&[ContextualListConnector::And, ContextualListConnector::Or]),
        |cursor| recognize_boolean_atom(cursor, &mut recognize_atom),
    )?;
    lower_boolean_precedence(cursor, list.items, list.connectors)
}

/// Composes Boolean atoms while preserving the surrounding clause's comma.
/// Item callbacks follow the read-only lookahead contract of ContextualList.
pub(in crate::oracle::canonical) fn recognize_boolean_condition_list_before_separator<A>(
    cursor: &mut OracleTokenCursor<'_>,
    mut recognize_atom: impl FnMut(&mut OracleTokenCursor<'_>) -> MachineResult<A>,
) -> MachineResult<BooleanConditionNode<A>> {
    let list = recognize_contextual_list_before_separator(
        cursor,
        ContextualListPolicy::serial(&[ContextualListConnector::And, ContextualListConnector::Or]),
        |cursor| recognize_boolean_atom(cursor, &mut recognize_atom),
    )?;
    lower_boolean_precedence(cursor, list.items, list.connectors)
}

fn recognize_boolean_atom<A>(
    cursor: &mut OracleTokenCursor<'_>,
    recognize_atom: &mut impl FnMut(&mut OracleTokenCursor<'_>) -> MachineResult<A>,
) -> MachineResult<BooleanConditionNode<A>> {
    cursor.enter("condition.boolean.atom-or-negation");
    let mut negated = false;
    while cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("not"))
    {
        cursor.consume("not")?;
        negated = !negated;
        cursor.enter("condition.boolean.negated-atom");
    }
    let atom = match read_alternative_exact_counts(cursor, recognize_atom)? {
        Some(alternatives) => alternatives,
        None => BooleanConditionNode::Atom(recognize_atom(cursor)?),
    };
    Ok(if negated {
        BooleanConditionNode::Not(Box::new(atom))
    } else {
        atom
    })
}

/// The offset of `exactly N or M` in the atom at the cursor, before any
/// punctuation or other connective. Lexical lookahead only.
fn alternative_exact_counts_at(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let is = |offset: usize, word: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
    };
    let number = |offset: usize| {
        cursor.peek_ahead(offset).is_some_and(|raw| {
            raw.parse::<i64>().is_ok()
                || raw.eq_ignore_ascii_case("zero")
                || (parse_number_word(raw).is_some() && !["a", "an"].contains(&raw))
        })
    };
    let offset = (0..)
        .take_while(|offset| {
            cursor
                .peek_ahead(*offset)
                .is_some_and(|raw| !matches!(raw, "." | "," | ";" | ":" | "and" | "or"))
        })
        .find(|offset| is(*offset, "exactly"))?;
    (number(offset + 1) && is(offset + 2, "or") && number(offset + 3)).then_some(offset)
}

/// `you have exactly zero or seven cards in hand`: one atom stated of two
/// exact counts holds when either count does. The parent's atom grammar
/// reads the same atom once per count, over a view of the tokens without the
/// other one. `None` consumes nothing: the atom states no alternative count,
/// or its grammar does not read it with one count.
fn read_alternative_exact_counts<A>(
    cursor: &mut OracleTokenCursor<'_>,
    recognize_atom: &mut impl FnMut(&mut OracleTokenCursor<'_>) -> MachineResult<A>,
) -> MachineResult<Option<BooleanConditionNode<A>>> {
    let Some(offset) = alternative_exact_counts_at(cursor) else {
        return Ok(None);
    };
    let first = cursor.position() + offset + 1;
    let mut alternatives = Vec::with_capacity(2);
    let mut ends = Vec::with_capacity(2);
    // Without `or M`, then without `N or`.
    for removed in [first + 1, first] {
        let mut view = cursor.token_slice(0, usize::MAX).to_vec();
        view.drain(removed..removed + 2);
        let mut trial = cursor.with_tokens(&view);
        let Ok(atom) = recognize_atom(&mut trial) else {
            return Ok(None);
        };
        alternatives.push(BooleanConditionNode::Atom(atom));
        ends.push(trial.position() + 2);
    }
    if ends[0] != ends[1] || ends[0] <= first + 3 {
        return Ok(None);
    }
    cursor.enter("condition.boolean.alternative-exact-counts");
    cursor.advance_to(ends[0])?;
    Ok(Some(BooleanConditionNode::Or(alternatives)))
}

/// Applies conventional Boolean precedence: conjunction binds more tightly
/// than disjunction. Homogeneous children are flattened into n-ary nodes.
pub(in crate::oracle::canonical) fn lower_boolean_precedence<A>(
    cursor: &OracleTokenCursor<'_>,
    items: Vec<BooleanConditionNode<A>>,
    connectors: Vec<ContextualListConnector>,
) -> MachineResult<BooleanConditionNode<A>> {
    cursor.require(
        !items.is_empty() && items.len() == connectors.len() + 1,
        "a complete Boolean list",
    )?;

    let mut items = items.into_iter();
    let first = items
        .next()
        .expect("the Boolean list was checked as nonempty");
    let mut conjunction = vec![first];
    let mut disjunction = Vec::new();
    for (connector, item) in connectors.into_iter().zip(items) {
        match connector {
            ContextualListConnector::And => conjunction.push(item),
            ContextualListConnector::Or => {
                disjunction.push(fold_and(conjunction));
                conjunction = vec![item];
            }
            ContextualListConnector::Then => {
                return Err(cursor.fail("only `and` or `or` inside a Boolean condition"));
            }
        }
    }
    disjunction.push(fold_and(conjunction));
    Ok(if disjunction.len() == 1 {
        disjunction
            .pop()
            .expect("one completed Boolean disjunction branch")
    } else {
        BooleanConditionNode::Or(disjunction)
    })
}

fn fold_and<A>(mut conditions: Vec<BooleanConditionNode<A>>) -> BooleanConditionNode<A> {
    if conditions.len() == 1 {
        conditions
            .pop()
            .expect("one completed Boolean conjunction branch")
    } else {
        BooleanConditionNode::And(conditions)
    }
}

/// First integration leaf: compose the existing controlled-permanent-count
/// atom without changing that atom or duplicating its selector grammar. The
/// surrounding ability parent remains responsible for `if` and the final
/// clause separator.
pub(in crate::oracle::canonical) fn recognize_controlled_count_boolean_condition_body(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<BooleanConditionNode> {
    recognize_boolean_condition_list(cursor, |cursor| {
        recognize_controlled_permanent_count_query(cursor).map(|query| query.into_atom())
    })
}

#[cfg(test)]
#[path = "boolean_condition_tests.rs"]
mod tests;
