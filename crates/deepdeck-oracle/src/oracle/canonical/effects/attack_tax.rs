use crate::oracle::syntax::AbilityInput;

use super::super::*;

/// The attack-tax family: one sentence, after an optional leading `As long
/// as CONDITION,`, whose noun phrase before `can't attack you` names
/// creatures, with the payer clause `unless their controller pays` and a
/// per-attacker `for each`. Any other `can't attack` restriction stays with
/// the combat-restriction family.
pub(in crate::oracle::canonical) fn claims_promoted_attack_tax_family(
    input: &AbilityInput<'_>,
) -> bool {
    let tokens = input.tokens;
    let is = |index: usize, expected: &str| {
        tokens
            .get(index)
            .is_some_and(|token| token.raw.eq_ignore_ascii_case(expected))
    };
    let separator = |index: usize| {
        tokens
            .get(index)
            .is_some_and(|token| matches!(token.raw.as_str(), "," | "." | ";" | ":"))
    };
    let sentence_end = (0..tokens.len())
        .find(|index| is(*index, "."))
        .unwrap_or(tokens.len());
    let start = if is(0, "as") && is(1, "long") && is(2, "as") {
        match (3..sentence_end).find(|index| separator(*index)) {
            Some(comma) if is(comma, ",") => comma + 1,
            _ => return false,
        }
    } else {
        0
    };
    let Some(prohibition) = (start..sentence_end)
        .find(|index| separator(*index) || is(*index, "can't") || is(*index, "can’t"))
    else {
        return false;
    };
    let window = |words: &[&str]| {
        (prohibition..sentence_end).any(|index| {
            words
                .iter()
                .enumerate()
                .all(|(offset, word)| is(index + offset, word))
        })
    };
    !separator(prohibition)
        && (start..prohibition).any(|index| is(index, "creatures"))
        && is(prohibition + 1, "attack")
        // Any written protected player is claimed: the reader owns the
        // refusal of one other than the ability controller.
        && window(&["unless", "their", "controller", "pays"])
        && window(&["for", "each"])
}

pub(in crate::oracle::canonical) fn parse_promoted_attack_tax(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("static-attack-tax", input.tokens);
    let modifier = recognize_attack_tax_modifier(
        &mut cursor,
        StaticConditionContext {
            source_subject: true,
            name_links: input.name_links,
            name_failure: input.name_resolution_failure,
        },
    )?;
    cursor.enter("modifier.attack-tax.lower.player");
    cursor.require(
        modifier.protected_player == LocalPlayerReference::Controller,
        "the ability controller as protected player",
    )?;
    cursor.enter("modifier.attack-tax.lower.payer");
    cursor.require(
        modifier.payer == AttackTaxPayerNode::AttackingCreatureController,
        "the attacking creature's controller as payer",
    )?;
    let amount = lower_numeric_expression(&modifier.amount)
        .ok_or_else(|| cursor.fail("a runtime-supported numeric attack tax"))?;
    let mut tax = json!({
        "kind": "attackTax",
        "protectedPlayer": controller(),
        "amount": amount,
    });
    if let Some(condition) = &modifier.condition {
        cursor.enter("modifier.attack-tax.lower.condition");
        let condition = lower_condition(condition);
        cursor.require(
            condition["kind"] != "unsupportedCondition",
            "a runtime-supported static condition",
        )?;
        tax["condition"] = condition;
    }
    if modifier.protects_planeswalkers {
        tax["protectPlaneswalkers"] = json!(true);
    }
    if let Some(filter) = &modifier.attacker_filter {
        cursor.enter("modifier.attack-tax.lower.attackers");
        let filter = lower_permanent_object_predicate(filter);
        cursor.require(!filter.is_null(), "a runtime-supported attacker predicate")?;
        tax["attackers"] = filter;
    }
    let trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");

    Ok(draft(
        json!({
            "kind": "staticAbility",
            "source": self_ref(),
            "activeWhile": active_while_battlefield(),
            "modifiers": [tax],
        }),
        &[
            "Recognize the attacking creatures through the shared object query",
            "Bind the protected player through the shared player-reference automaton",
            "Retain the attacking creature's controller as the payer relation",
            "Lower the generic mana payment through the shared numeric-expression IR",
            "Emit the existing attackTax runtime modifier",
            &trace,
        ],
    ))
}

#[cfg(test)]
#[path = "attack_tax_tests.rs"]
mod tests;
