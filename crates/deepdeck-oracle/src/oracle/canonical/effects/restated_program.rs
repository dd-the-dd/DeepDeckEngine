//! Programs a later sentence restates instead of extending: a search
//! repeated for other mana values, a number of chosen cards replaced under a
//! condition, and a vote about a target declared before it. Each one is read as the ordinary program it stands
//! for by the shared contextual parent; no effect kind is added.
use super::super::*;
use crate::oracle::model::RecognizedEntity;
use crate::oracle::syntax::{AbilityInput, ResolvedNameLink};

/// Tried after every parent declined the ability as written.
pub(in crate::oracle::canonical) fn try_parse_restated_program(
    input: &AbilityInput<'_>,
) -> Option<CanonicalRuleDraft> {
    parse_restated_search_process(input)
        .or_else(|| parse_replaced_choice_count(input))
        .or_else(|| parse_declared_target_vote(input))
}

fn parse_program(
    input: &AbilityInput<'_>,
    tokens: &[RecognizedEntity],
    name_links: &[ResolvedNameLink],
) -> Option<CanonicalRuleDraft> {
    match try_parse_contextual_effect_program(&AbilityInput {
        face_name: input.face_name,
        face_type_line: input.face_type_line,
        source: input.source,
        tokens,
        name_links,
        // Its positions are those of the written text; it only explains a
        // failure, which this program does not report.
        name_resolution_failure: None,
    }) {
        EffectProgramParseAttempt::Parsed(draft) => Some(draft),
        _ => None,
    }
}

/// `Then repeat this process for CARDS with mana values A and B.`
fn parse_restated_search_process(input: &AbilityInput<'_>) -> Option<CanonicalRuleDraft> {
    let expansion = expand_restated_search_process(input.tokens)?;
    // A name written after the process would no longer be at its position.
    if input
        .name_links
        .iter()
        .any(|link| link.token_end > expansion.unchanged)
    {
        return None;
    }
    let mut draft = parse_program(input, &expansion.tokens, input.name_links)?;
    draft.operations.insert(
        0,
        "Write the repeated search out once per restated mana value (CR 608.2c)".to_string(),
    );
    Some(draft)
}

/// `Put N of those cards into your hand. If COND, put M of those cards into
/// your hand instead.`: the one choice of the program takes M or N cards.
fn parse_replaced_choice_count(input: &AbilityInput<'_>) -> Option<CanonicalRuleDraft> {
    let node = recognize_replaced_choice_count(
        input.tokens,
        input.name_links,
        input.name_resolution_failure,
    )?;
    let condition = lower_condition(&node.condition);
    if condition["kind"] == "unsupportedCondition" {
        return None;
    }
    // Names of the replacing sentence belong to its condition, already read;
    // a name after it would no longer be at its position.
    if input
        .name_links
        .iter()
        .any(|link| link.token_end > node.end)
    {
        return None;
    }
    let name_links = input
        .name_links
        .iter()
        .filter(|link| link.token_end <= node.start)
        .cloned()
        .collect::<Vec<_>>();
    let mut draft = parse_program(input, &node.program, &name_links)?;
    let mut choices = draft.rule["effects"]
        .as_array_mut()?
        .iter_mut()
        .filter(|effect| effect["kind"] == "chooseCards");
    let (Some(choice), None) = (choices.next(), choices.next()) else {
        return None;
    };
    // `minimum(N, the cards looked at)`: only N is replaced.
    let written = integer(node.default_count);
    let count = choice["count"]["operands"]
        .as_array_mut()?
        .iter_mut()
        .find(|operand| **operand == written)?;
    *count = json!({
        "kind": "conditionalValue",
        "condition": condition,
        "ifTrue": integer(node.replacing_count),
        "ifFalse": written,
    });
    draft.operations.insert(
        0,
        "Replace only the number of cards the one choice takes (CR 608.2c)".to_string(),
    );
    Some(draft)
}

/// `Choose TARGET. Starting with you, each player votes for A or B. ...`
fn parse_declared_target_vote(input: &AbilityInput<'_>) -> Option<CanonicalRuleDraft> {
    let restated = restate_declared_target_vote(input.tokens)?;
    if input
        .name_links
        .iter()
        .any(|link| link.token_end > restated.unchanged)
    {
        return None;
    }
    let mut draft = restated
        .readings
        .iter()
        .find_map(|tokens| parse_program(input, tokens, input.name_links))?;
    let mut votes = draft.rule["effects"]
        .as_array_mut()?
        .iter_mut()
        .filter(|effect| effect["kind"] == "vote");
    let (Some(vote), None) = (votes.next(), votes.next()) else {
        return None;
    };
    // CR 701.38a: the turn-order words of the vote's own sentence.
    apply_turn_order(std::slice::from_mut(vote), TurnOrderStart::Controller).ok()?;
    draft.operations.insert(
        0,
        "Read the vote on the declared target and start it with the controller (CR 701.38a)"
            .to_string(),
    );
    Some(draft)
}

#[cfg(test)]
#[path = "restated_program_tests.rs"]
mod tests;
