use super::super::*;
use crate::oracle::syntax::AbilityInput;

/// `Cycling—COSTS` (CR 702.29a): a hand activated ability of the cycling
/// class whose costs are the printed nonmana costs, then the discard of the
/// card, and whose effect is the controller drawing one card.
fn lower_nonmana_cycling(
    cursor: &mut OracleTokenCursor<'_>,
    printed: &ActivationCostSequenceNode,
    expansion: &CyclingExpansion,
) -> MachineResult<CanonicalRuleDraft> {
    cursor.enter("keyword.cycling.nonmana-lowering");
    let CyclingExpansion::Draw(draw) = expansion else {
        return Err(cursor.fail("plain cycling drawing one card"));
    };
    let count = lower_numeric_expression(&draw.count)
        .ok_or_else(|| cursor.fail("a lowerable cycling draw count"))?;
    let mut costs = printed.clone();
    costs
        .costs
        .push(LocalActivationCostNode::DiscardSelf(DiscardSelfCostNode));
    let lowered = lower_activation_cost_list(cursor, &costs.costs)?;
    let rule = json!({
        "kind": "activatedAbility",
        "source": self_ref(),
        "abilityClass": "cycling",
        "activationZone": "hand",
        "costs": lowered,
        "declaration": {"kind": "castingDeclaration", "decisions": []},
        "effects": [{
            "kind": "drawCards",
            "player": controller(),
            "count": count,
        }],
    });
    Ok(draft(
        with_activation_object_cost_decisions(rule, &costs),
        &[
            "Recognize the cycling keyword and its nonmana cost sequence",
            "Expand to a hand activation of the cycling class that discards this card and draws one card",
            "Validate the optional reminder against that expansion",
        ],
    ))
}

/// Claims the cycling keyword family: `Cycling [mana cost]` (CR 702.29a) and
/// `[Type]cycling [cost]` (CR 702.29e).
pub(in crate::oracle::canonical) fn claims_promoted_typecycling_family(
    input: &AbilityInput<'_>,
) -> bool {
    typecycling_label_starts(input.tokens) || plain_cycling_starts(input.tokens)
}

pub(in crate::oracle::canonical) fn parse_promoted_typecycling(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("keyword-typecycling", input.tokens);
    let cycling = recognize_typecycling_keyword(&mut cursor)?;
    let mana = match &cycling.cost {
        CyclingCost::Mana(mana) => mana,
        CyclingCost::Nonmana(costs) => {
            return lower_nonmana_cycling(&mut cursor, costs, &cycling.expansion);
        }
    };
    let cost = json!({
        "kind": "payMana",
        "manaCost": mana.as_oracle_cost(),
    });
    let discard_self =
        lower_local_activation_cost(&LocalActivationCostNode::DiscardSelf(DiscardSelfCostNode))
            .map_err(|expected| cursor.fail(expected))?;
    match &cycling.expansion {
        CyclingExpansion::Draw(draw) => {
            cursor.enter("keyword.cycling.lowering");
            let count = lower_numeric_expression(&draw.count)
                .ok_or_else(|| cursor.fail("a lowerable cycling draw count"))?;
            Ok(draft(
                json!({
                    "kind": "keywordAbility",
                    "source": self_ref(),
                    "ability": {
                        "kind": "cycling",
                        "cost": cost,
                        "activationZone": "hand",
                        "costs": [discard_self],
                        "effects": [{
                            "kind": "drawCards",
                            "player": controller(),
                            "count": count,
                        }],
                    },
                }),
                &[
                    "Recognize the cycling keyword and its shared mana cost",
                    "Expand to a hand-zone discard-self activation in which the controller draws one card",
                    "Validate the optional reminder against that expansion",
                ],
            ))
        }
        CyclingExpansion::Search(search) => {
            cursor.enter("keyword.typecycling.lowering");
            let where_filter = lower_card_object_predicate(&search.filter);
            cursor.require(
                !where_filter.is_null(),
                "a searched-card predicate the runtime card filter can express",
            )?;
            let effects = lower_library_search_effects(&mut cursor, search, controller())?;
            Ok(draft(
                json!({
                    "kind": "keywordAbility",
                    "source": self_ref(),
                    "ability": {
                        "kind": "typecycling",
                        "cost": cost,
                        "activationZone": "hand",
                        "costs": [discard_self],
                        "where": where_filter,
                        "effects": effects,
                    },
                }),
                &[
                    "Recognize the typecycling label as a shared search-card selector",
                    "Expand to a hand-zone discard-self activation with a controller library search",
                    "Validate the optional reminder against that expansion",
                ],
            ))
        }
    }
}
