//! `COSTS or COSTS: EFFECT` (`{3}, {T} or {B}, {T}: ...`): one activated
//! ability whose player pays either printed cost sequence.
//!
//! The choice is made while the ability is activated (CR 602.2b), and nothing
//! else of the ability depends on it, so the ability is the choice between two
//! activations with the same effect. Each is compiled by the ordinary ability
//! parser, and both belong to one printed ability. An activation limit
//! (`Activate only once each turn`) would count both together and is refused.
use super::super::*;
use super::keyword_template_expansion::KEYWORD_EXPANSION_KIND;
use crate::oracle::model::RecognizerProvenance;
use crate::oracle::syntax::AbilityInput;

/// A printed mana or tap symbol.
fn is_symbol(raw: &str) -> bool {
    raw.starts_with('{') && raw.ends_with('}')
}

/// The positions of `or` and `:` when the line starts with two sequences of
/// symbols joined by `or`. Any other cost (`Sacrifice a land or discard a
/// card:`) belongs to the shared cost grammar.
fn alternative_boundaries(input: &AbilityInput<'_>) -> Option<(usize, usize)> {
    let colon = input.tokens.iter().position(|token| token.raw == ":")?;
    let or = input.tokens[..colon]
        .iter()
        .position(|token| token.raw.eq_ignore_ascii_case("or"))?;
    let symbols = |range: std::ops::Range<usize>| {
        let tokens = &input.tokens[range];
        !tokens.is_empty()
            && tokens.iter().enumerate().all(|(index, token)| {
                if index % 2 == 0 {
                    is_symbol(&token.raw)
                } else {
                    token.raw == ","
                }
            })
            && tokens.len() % 2 == 1
    };
    (symbols(0..or) && symbols(or + 1..colon)).then_some((or, colon))
}

/// Expands the line, or `None` when it has no alternative symbol costs.
pub(super) fn expand_alternative_activation_costs(
    input: &AbilityInput<'_>,
    compile: &mut dyn FnMut(&str) -> CanonicalParseOutcome,
) -> Option<CanonicalParseOutcome> {
    let (or, colon) = alternative_boundaries(input)?;
    let text = &input.source.text;
    let failed = |failure: MachineFailure| CanonicalParseOutcome::Failed {
        failure,
        recognizer: RecognizerProvenance::Native,
    };
    let mut cursor = OracleTokenCursor::new("alternative-activation-costs", input.tokens);
    cursor.enter("activation.alternative-costs.boundary");
    if let Err(failure) = cursor.advance_to(or) {
        return Some(failed(failure));
    }
    let (Some(first), Some(second), Some(effect)) = (
        text.get(input.tokens[0].span_start..input.tokens[or - 1].span_end),
        text.get(input.tokens[or + 1].span_start..input.tokens[colon - 1].span_end),
        text.get(input.tokens[colon].span_end..),
    ) else {
        return Some(failed(cursor.fail("both costs inside the ability text")));
    };
    cursor.enter("activation.alternative-costs.limit");
    if input.tokens[colon..].windows(2).any(|pair| {
        pair[0].raw.eq_ignore_ascii_case("activate") && pair[1].raw.eq_ignore_ascii_case("only")
    }) {
        return Some(failed(cursor.fail(
            "alternative activation costs without an activation restriction shared by both",
        )));
    }
    let mut rules = Vec::with_capacity(2);
    for costs in [first, second] {
        let ability = format!("{costs}:{effect}");
        match compile(&ability) {
            CanonicalParseOutcome::Parsed { draft, .. }
                if draft.rule["kind"].as_str() == Some("activatedAbility") =>
            {
                rules.push(draft.rule);
            }
            CanonicalParseOutcome::Failed { failure, .. }
            | CanonicalParseOutcome::FailedWithCandidateEvidence { failure, .. } => {
                cursor.enter("activation.alternative-costs.expansion");
                let expansion = cursor.fail(&format!(
                    "\"{ability}\" compiled by the shared ability parser; it stopped in {}",
                    failure.state
                ));
                return Some(CanonicalParseOutcome::FailedWithCandidateEvidence {
                    failure: expansion,
                    candidate_failure: failure,
                    recognizer: RecognizerProvenance::Native,
                });
            }
            _ => {
                cursor.enter("activation.alternative-costs.expansion");
                return Some(failed(
                    cursor.fail("an activated ability for each alternative cost"),
                ));
            }
        }
    }
    let document = keyword_template_document();
    Some(CanonicalParseOutcome::Parsed {
        draft: draft(
            json!({
                "kind": KEYWORD_EXPANSION_KIND,
                "source": self_ref(),
                "keyword": "alternative-activation-costs",
                "parameters": { "costs": [first, second] },
                "definition": {
                    "rulesSection": "602.2b",
                    "rulesClause": "alternative-activation-costs.cr-602-2b",
                    "templateVersion": 1,
                    "catalogVersion": document.catalog_version,
                    "rulesEffectiveDate": document.rules_effective_date,
                },
                "rules": rules,
            }),
            &[
                "Recognize two symbol cost sequences joined by `or` before the colon",
                "Compile the ability once with each cost sequence",
            ],
        ),
        recognizer: RecognizerProvenance::Native,
    })
}
