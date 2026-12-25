use super::super::*;
use crate::oracle::syntax::AbilityInput;

/// `Cleave COST` at the start of a keyword line (CR 702.148).
pub(in crate::oracle::canonical) fn claims_promoted_mana_cleave_family(
    input: &AbilityInput<'_>,
) -> bool {
    input
        .tokens
        .first()
        .is_some_and(|token| token.raw.eq_ignore_ascii_case("cleave"))
        && input
            .tokens
            .get(1)
            .is_some_and(|token| token.token_type == "manaSymbol")
}

/// CR 702.148a: Cleave is an alternative cost of the spell. The text change
/// of a spell cast for it is the spell paragraph's second reading, compiled
/// by the card pipeline under `wasCastWithAlternativeCost(cleave)`.
pub(in crate::oracle::canonical) fn parse_promoted_mana_cleave(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("keyword-cleave", input.tokens);
    let cleave = recognize_mana_cleave(&mut cursor)?;
    let trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");

    Ok(draft(
        json!({
            "kind": "keywordAbility",
            "source": self_ref(),
            "ability": {
                "kind": "alternativeCost",
                "mode": "cleave",
                "costs": [{
                    "kind": "payMana",
                    "manaCost": cleave.cost.as_oracle_cost(),
                }],
            },
        }),
        &[
            "Recognize Cleave from the shared token stream",
            "Delegate its alternative payment to the mana-cost automaton",
            "Validate the canonical reminder token by token",
            &trace,
        ],
    ))
}
