use super::super::*;
use crate::oracle::syntax::AbilityInput;

/// Words that end an `Equip [quality]` claim: a sentence about equip
/// abilities (`Equip abilities you activate ... cost {1} less`) is a static
/// ability, not the keyword.
const NON_QUALITY_WORDS: &[&str] = &["abilities", "ability", "you", "that", "cost", "costs"];

pub(in crate::oracle::canonical) fn claims_promoted_mana_equip_family(
    input: &AbilityInput<'_>,
) -> bool {
    let tokens = input.tokens;
    if !tokens
        .first()
        .is_some_and(|token| token.raw.eq_ignore_ascii_case("equip"))
    {
        return false;
    }
    let rest = &tokens[1..];
    // `Equip {cost}`, `Equip—COSTS`, or the CR 702.6c `Equip [quality]
    // [creature] {cost}` form whose short quality precedes the mana cost.
    rest.first()
        .is_some_and(|token| token.token_type == "manaSymbol" || token.raw == "\u{2014}")
        || rest
            .iter()
            .position(|token| token.token_type == "manaSymbol")
            .is_some_and(|cost| {
                (1..=3).contains(&cost)
                    && rest[..cost].iter().all(|token| {
                        token
                            .raw
                            .chars()
                            .all(|character| character.is_alphanumeric() || character == '-')
                            && !NON_QUALITY_WORDS
                                .iter()
                                .any(|word| token.raw.eq_ignore_ascii_case(word))
                    })
            })
}

/// The fields a reduction adds to the equip ability: the shared activation
/// reduction (`manaCostReduction`, `activationCostModifiers`), the counters of
/// the targeted creature (`targetCounterCostReduction`) or one of its
/// characteristics (`targetCostReduction`).
fn lower_equip_cost_reduction(
    cursor: &mut OracleTokenCursor<'_>,
    reduction: Option<&EquipCostReductionNode>,
) -> MachineResult<Option<serde_json::Map<String, Value>>> {
    let Some(reduction) = reduction else {
        return Ok(None);
    };
    let mut fields = json!({});
    match reduction {
        EquipCostReductionNode::Activation(reduction) => {
            install_activation_cost_reduction(cursor, &mut fields, reduction)?;
        }
        EquipCostReductionNode::TargetCounters { counter, generic } => {
            fields["targetCounterCostReduction"] = json!({
                "counter": counter.as_str(),
                "amountPerCounter": integer(*generic),
            });
        }
        EquipCostReductionNode::TargetColors { generic } => {
            fields["targetCostReduction"] =
                json!({ "characteristic": "colors", "amountPer": *generic });
        }
        EquipCostReductionNode::TargetPower => {
            fields["targetCostReduction"] = json!({ "characteristic": "power", "amountPer": 1 });
        }
    }
    Ok(fields.as_object().cloned())
}

pub(in crate::oracle::canonical) fn parse_promoted_mana_equip(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("keyword-equip", input.tokens);
    let equip = recognize_mana_equip(&mut cursor)?;
    // The attach runtime pays one mana cost and the keyword-cost payments
    // (life, chosen permanents sacrificed or tapped, chosen cards discarded)
    // of the shared lowering; any other printed payment fails here instead
    // of being accepted unpaid. `N` chosen objects are `N` parts.
    cursor.enter("keyword.equip.cost-support");
    let mut costs = Vec::new();
    for payment in &equip.costs.costs {
        costs.extend(lower_keyword_cost_parts(&cursor, payment)?);
    }
    cursor.require(
        !costs.is_empty()
            && costs
                .iter()
                .filter(|cost| cost["kind"].as_str() == Some("payMana"))
                .count()
                <= 1
            && costs.iter().all(|cost| {
                matches!(
                    cost["kind"].as_str(),
                    Some("payMana" | "payLife" | "sacrificePermanent" | "discardCard" | "tap")
                )
            }),
        "Equip payments the attach runtime pays: at most one mana cost, life, and chosen permanents or cards",
    )?;
    let reduction = lower_equip_cost_reduction(&mut cursor, equip.reduction.as_ref())?;
    let trace = cursor
        .transitions()
        .iter()
        .map(|transition| transition.state)
        .collect::<Vec<_>>()
        .join(" -> ");

    let mut ability = json!({
        "kind": "equip",
        "costs": costs,
    });
    if let Some(quality) = &equip.quality {
        ability["where"] = lower_permanent_object_predicate(&ObjectPredicate::Intersection(vec![
            ObjectPredicate::CardType(ObjectCardType::Creature),
            quality.clone(),
        ]));
    }
    if let (Some(ability), Some(reduction)) = (ability.as_object_mut(), reduction) {
        ability.extend(reduction);
    }
    Ok(draft(
        json!({
            "kind": "keywordAbility",
            "source": self_ref(),
            "ability": ability,
        }),
        &[
            "Recognize Equip independently of any card name",
            "Read the printed activation cost with the shared mana-cost or cost-sequence child",
            "Validate the optional attach-and-sorcery reminder structurally",
            "Lower to the existing primitive equip keyword contract",
            &trace,
        ],
    ))
}
