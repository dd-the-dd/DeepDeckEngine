use super::super::*;
use crate::oracle::syntax::AbilityInput;

pub(in crate::oracle::canonical) fn claims_promoted_simple_keyword_family(
    input: &AbilityInput<'_>,
) -> bool {
    let mut cursor = OracleTokenCursor::new("simple-keyword-list", input.tokens);
    // A keyword cost may name the source by its own name (`Ward—Pay life
    // equal to NAME's power`, CR 201.5).
    cursor.replace_source_names(Some(input.name_links.into()));
    let failure = match try_recognize_standalone_keyword_ability(&mut cursor) {
        StandaloneKeywordRecognition::Parsed(_) => return true,
        StandaloneKeywordRecognition::FailedParameterizedResource(_) => return true,
        StandaloneKeywordRecognition::RejectedEnvelope {
            parameterized_resource: true,
            ..
        } => return false,
        StandaloneKeywordRecognition::Failed(failure)
        | StandaloneKeywordRecognition::RejectedEnvelope { failure, .. } => failure,
    };

    let committed_keyword_reminder = failure
        .trace
        .iter()
        .any(|transition| transition.state == "keyword.reminder.open");

    let first_is_exalted = input.tokens.first().is_some_and(|token| {
        parameterless_keyword_from_oracle_word(&token.raw) == Some(GrantedKeyword::Exalted)
    });
    let ends_with_bare_ward = failure.state == "keyword.ward.cost"
        && input
            .tokens
            .last()
            .is_some_and(|token| token.raw.eq_ignore_ascii_case("ward"));
    let ends_with_list_connector = failure.state == "keyword-list.item"
        && input
            .tokens
            .last()
            .is_some_and(|token| token.raw == "," || token.raw.eq_ignore_ascii_case("and"));
    let is_bare_ward_ability = input
        .tokens
        .first()
        .is_some_and(|token| token.raw.eq_ignore_ascii_case("ward"))
        && input.tokens.len() == 1;

    committed_keyword_reminder
        || first_is_exalted
        || ends_with_bare_ward
        || ends_with_list_connector
        || is_bare_ward_ability
}

pub(in crate::oracle::canonical) fn parse_promoted_simple_keyword(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("simple-keyword-list", input.tokens);
    // A keyword cost may name the source by its own name (`Ward—Pay life
    // equal to NAME's power`, CR 201.5).
    cursor.replace_source_names(Some(input.name_links.into()));
    let keywords = recognize_standalone_keyword_ability(&mut cursor)?.keywords;
    let abilities = keywords
        .into_iter()
        .map(|keyword| {
            Ok(match keyword {
                KeywordAtomNode::Parameterless(keyword) => {
                    json!({ "kind": keyword.canonical_name() })
                }
                KeywordAtomNode::Ward { cost } => json!({
                    "kind": "ward",
                    "cost": lower_ward_cost(&cursor, &cost)?,
                }),
                KeywordAtomNode::Protection { qualities } => json!({
                    "kind": "protection",
                    "from": lower_protection_qualities(&qualities),
                }),
                KeywordAtomNode::ManaCost(node) => {
                    lower_mana_cost_keyword(&node, lower_resolution_cost)
                        .map_err(|expected| cursor.fail(expected))?
                }
                // CR 702.14c: landwalk over a typed land predicate.
                KeywordAtomNode::Landwalk(node) => node.ability(),
                KeywordAtomNode::Quoted(_) => {
                    unreachable!("this parent never enables quoted keyword atoms")
                }
            })
        })
        .collect::<MachineResult<Vec<_>>>()?;
    let transition_trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");
    let rule = if let [ability] = abilities.as_slice() {
        json!({
            "kind": "keywordAbility",
            "source": self_ref(),
            "ability": ability,
        })
    } else {
        json!({
            "kind": "keywordAbilityGroup",
            "source": self_ref(),
            "abilities": abilities,
        })
    };
    Ok(draft(
        rule,
        &[
            "Recognize a parameterless-keyword list from the shared token stream",
            "Lower one keyword as the existing singular primitive or several as a primitive group",
            &transition_trace,
        ],
    ))
}
