use super::super::*;
use crate::oracle::syntax::AbilityInput;

/// A keyword line ending with `hexproof from QUALITIES` (CR 702.11d).
pub(in crate::oracle::canonical) fn claims_hexproof_from_family(input: &AbilityInput<'_>) -> bool {
    hexproof_from_line_starts(input.tokens)
}

/// The qualities reuse the protection quality reader and its lowering; the
/// keywords printed before it keep their own singular primitive.
pub(in crate::oracle::canonical) fn parse_hexproof_from_line(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("keyword-hexproof-from", input.tokens);
    let line = recognize_hexproof_from_line(&mut cursor)?;
    let mut abilities = line
        .keywords
        .iter()
        .map(|keyword| json!({ "kind": keyword.canonical_name() }))
        .collect::<Vec<_>>();
    abilities.push(json!({
        "kind": "hexproofFrom",
        "from": lower_protection_qualities(&line.qualities),
    }));
    let rule = if let [ability] = abilities.as_slice() {
        json!({ "kind": "keywordAbility", "source": self_ref(), "ability": ability })
    } else {
        json!({ "kind": "keywordAbilityGroup", "source": self_ref(), "abilities": abilities })
    };
    let trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");
    Ok(draft(
        rule,
        &[
            "Recognize `hexproof from` after an optional parameterless keyword list",
            "Read each quality with the shared protection quality reader",
            "Validate an optional color reminder against the printed quality",
            &trace,
        ],
    ))
}

/// Claims the mana Kicker family: `Kicker COST`, `Kicker COST and/or COST`
/// (CR 702.33f) and `Multikicker COST` (CR 702.33c). Nonmana Kicker
/// (`Kicker—Sacrifice a land.`) stays with the casting-keyword reader.
pub(in crate::oracle::canonical) fn claims_promoted_mana_kicker_family(
    input: &AbilityInput<'_>,
) -> bool {
    let tokens = input.tokens;
    tokens.first().is_some_and(|token| {
        token.raw.eq_ignore_ascii_case("kicker") || token.raw.eq_ignore_ascii_case("multikicker")
    }) && tokens
        .get(1)
        .is_some_and(|token| token.token_type == "manaSymbol")
}

pub(in crate::oracle::canonical) fn parse_promoted_mana_kicker(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("keyword-kicker", input.tokens);
    let kicker = recognize_mana_kicker(&mut cursor)?;
    let trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");
    let payment = |cost: &ManaCostNode| {
        json!({
            "kind": "payMana",
            "manaCost": cost.as_oracle_cost(),
        })
    };
    // CR 702.33f: two kicker costs are two payments the caster may each
    // make; the runtime keys each one by its mana cost (`kickerPaid:COST`).
    let mut ability = match kicker.costs.as_slice() {
        [cost] => json!({ "kind": "kicker", "cost": payment(cost) }),
        costs => json!({
            "kind": "kicker",
            "costs": costs.iter().map(payment).collect::<Vec<_>>(),
        }),
    };
    ability["repeatable"] = json!(kicker.repeatable);
    Ok(draft(
        json!({
            "kind": "keywordAbility",
            "source": self_ref(),
            "ability": ability,
        }),
        &[
            "Recognize the Kicker or Multikicker keyword from the shared token stream",
            "Delegate its payment to the mana-cost automaton",
            "Validate the optional reminder against the printed cost",
            &trace,
        ],
    ))
}
