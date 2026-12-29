use super::super::*;
use crate::oracle::syntax::AbilityInput;

/// `gets +1/-1 or -1/+1 DURATION` (CR 608.2d): the ability's controller
/// chooses one of the literal changes as the action resolves; the chosen one
/// applies to every object of the action. `None` for a change whose amounts
/// are not literal.
pub(in crate::oracle::canonical) fn lower_alternative_stat_changes(
    deltas: &[&PowerToughnessDeltaNode<NumericExpression>],
    objects: &[Value],
    duration: &Value,
) -> Option<Value> {
    let literal = |amount: &NumericExpression| match amount {
        NumericExpression::Atom(NumericAtom::Integer(value)) => i32::try_from(*value).ok(),
        _ => None,
    };
    let options = deltas
        .iter()
        .map(|delta| {
            let (power, toughness) = (literal(&delta.power)?, literal(&delta.toughness)?);
            let effects = objects
                .iter()
                .map(|object| {
                    json!({
                        "kind": "modifyPowerToughness",
                        "object": object,
                        "power": { "kind": "integer", "value": power },
                        "toughness": { "kind": "integer", "value": toughness },
                        "duration": duration,
                    })
                })
                .collect::<Vec<_>>();
            Some(json!({
                "label": format!("{power:+}/{toughness:+}"),
                "effects": effects,
            }))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(json!({
        "kind": "chooseOneEffect",
        "player": controller(),
        "options": options,
    }))
}

fn starts_targeted_temporary_modifier(input: &AbilityInput<'_>) -> bool {
    match input.tokens {
        [first, ..]
            if first.raw.eq_ignore_ascii_case("target")
                || first.raw.eq_ignore_ascii_case("up")
                || first.token_type == "quantity" =>
        {
            true
        }
        [first, second, ..]
            if first.raw.eq_ignore_ascii_case("another")
                && second.raw.eq_ignore_ascii_case("target") =>
        {
            true
        }
        _ => false,
    }
}

/// Claims only the literal signed P/T family. Variable deltas retain their
/// existing parser until the numeric-expression child can represent them.
pub(in crate::oracle::canonical) fn claims_promoted_temporary_power_toughness_family(
    input: &AbilityInput<'_>,
) -> bool {
    let first_sentence_end = input
        .tokens
        .iter()
        .position(|token| token.raw == ".")
        .unwrap_or(input.tokens.len());
    starts_targeted_temporary_modifier(input)
        && input.tokens[..first_sentence_end].windows(2).any(|window| {
            matches!(window[0].raw.to_ascii_lowercase().as_str(), "get" | "gets")
                && signed_power_toughness_from_raw(&window[1].raw).is_some()
        })
}
