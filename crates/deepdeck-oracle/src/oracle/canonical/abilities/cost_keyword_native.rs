use super::super::*;
use crate::oracle::syntax::AbilityInput;

/// The most chosen objects one keyword payment names (`Sacrifice three
/// creatures`): each becomes one declared part of a `compositeCost`.
const MAX_KEYWORD_PAYMENT_OBJECTS: i64 = 8;

/// One payment of a keyword cost parameter (`Keyword—COSTS`, CR 702.1)
/// lowered to the keyword-cost schema the casting and activation runtime
/// pays (`payMana`, `payLife`, and chosen permanents or cards by filter).
/// `N` chosen objects are `N` independent parts of one all-or-nothing cost,
/// each chosen while paying (CR 601.2h, 118.3). A payment that schema cannot
/// carry fails explicitly; it is never dropped.
pub(in crate::oracle::canonical) fn lower_keyword_cost_payment(
    cursor: &OracleTokenCursor<'_>,
    cost: &LocalActivationCostNode,
) -> MachineResult<Value> {
    let mut parts = lower_keyword_cost_parts(cursor, cost)?;
    Ok(match parts.len() {
        1 => parts.remove(0),
        _ => json!({ "kind": "compositeCost", "costs": parts }),
    })
}

/// The ordered parts of one keyword payment: one part, or one per chosen
/// object of a counted payment.
pub(in crate::oracle::canonical) fn lower_keyword_cost_parts(
    cursor: &OracleTokenCursor<'_>,
    cost: &LocalActivationCostNode,
) -> MachineResult<Vec<Value>> {
    lower_keyword_cost_parts_with(cursor, cost, KeywordCostX::Absent)
}

/// Whether a keyword cost may pay `{X}`: only a casting keyword whose X is
/// the one the spell announces while it is cast (`Flashback {X}{U}`, CR
/// 107.3, 601.2b). The card composition proves that announcement
/// (`contextual_binding`); every other keyword payment has no producer of X.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum KeywordCostX {
    Absent,
    AnnouncedBySpell,
}

fn lower_keyword_cost_parts_with(
    cursor: &OracleTokenCursor<'_>,
    cost: &LocalActivationCostNode,
    x: KeywordCostX,
) -> MachineResult<Vec<Value>> {
    let repeated = |part: Value, count: i64, exclude_source: bool| -> MachineResult<Vec<Value>> {
        cursor.require(
            !exclude_source,
            "chosen objects without `another` (a keyword payment has no source-exclusion runtime)",
        )?;
        cursor.require(
            (1..=MAX_KEYWORD_PAYMENT_OBJECTS).contains(&count),
            "a literal number of chosen objects from one to eight per keyword payment",
        )?;
        Ok(vec![part; usize::try_from(count).unwrap_or(1)])
    };
    Ok(match cost {
        LocalActivationCostNode::PayMana(mana) => {
            match x {
                KeywordCostX::Absent => mana.fixed_runtime_mana_value(),
                KeywordCostX::AnnouncedBySpell => mana.fixed_runtime_mana_value_except_x(),
            }
            .map_err(|error| cursor.fail(error.expected()))?;
            vec![lower_resource_mana_payment(mana)]
        }
        LocalActivationCostNode::PayLife(life) if life.fixed_amount().is_none() => {
            return Err(cursor.fail(
                "a fixed keyword life payment (an evaluated life amount has no keyword-cost runtime)",
            ));
        }
        LocalActivationCostNode::PayLife(life) => {
            vec![
                lower_resource_life_payment(life, ResourcePaymentPayer::ActivationController)
                    .ok_or_else(|| cursor.fail("a keyword life payment its payer can make"))?,
            ]
        }
        LocalActivationCostNode::SacrificeObject(sacrifice) => repeated(
            json!({
                "kind": "sacrificePermanent",
                "where": lower_permanent_object_predicate(&sacrifice.object.predicate),
            }),
            sacrifice.count,
            sacrifice.exclude_source,
        )?,
        LocalActivationCostNode::DiscardCard(discard)
            if discard.method == CollectionSelectionMethod::Choice =>
        {
            repeated(
                json!({
                    "kind": "discardCard",
                    "where": lower_card_object_predicate(&discard.filter),
                }),
                discard.count,
                false,
            )?
        }
        // `Flashback—{R}{R}, Discard X cards.` (CR 107.3, 601.2h, 702.34a):
        // exactly the X the spell announces, chosen from the caster's hand
        // while paying. Only a casting keyword has that X producer; the card
        // composition proves the face announces X (`contextual_binding`).
        LocalActivationCostNode::ChosenX(chosen)
            if x == KeywordCostX::AnnouncedBySpell
                && chosen.action == ChosenXAction::Discard
                && chosen.amount == ChosenObjectsAmount::AnnouncedX
                && !chosen.exclude_source
                && chosen
                    .zone
                    .is_none_or(|zone| zone == PaymentOriginZone::Hand) =>
        {
            let PaymentObjectFilter::Cards(filter) = &chosen.filter else {
                return Err(cursor.fail("cards of the caster's hand a keyword discard pays"));
            };
            vec![json!({
                "kind": "discardChosenCards",
                "where": lower_card_object_predicate(filter),
                "count": { "kind": "decisionResult", "decisionId": "xValue" },
            })]
        }
        LocalActivationCostNode::TapObjects(tap) => repeated(
            json!({
                "kind": "tap",
                "where": lower_permanent_object_predicate(&tap.tap.object.predicate),
            }),
            tap.tap.count,
            tap.tap.exclude_source,
        )?,
        _ => {
            return Err(cursor.fail(
                "a keyword payment the runtime pays: mana, life, or chosen permanents to sacrifice or tap or cards to discard",
            ));
        }
    })
}

/// A keyword cost parameter as one payment, or a `compositeCost` paid in
/// printed order (CR 601.2h). The parts of counted payments join the list.
pub(in crate::oracle::canonical) fn lower_keyword_cost_sequence(
    cursor: &OracleTokenCursor<'_>,
    costs: &ActivationCostSequenceNode,
) -> MachineResult<Value> {
    lower_keyword_cost_sequence_with(cursor, costs, KeywordCostX::Absent)
}

/// [`lower_keyword_cost_sequence`] whose mana payment may pay `{X}` as `x`
/// states.
pub(in crate::oracle::canonical) fn lower_keyword_cost_sequence_with(
    cursor: &OracleTokenCursor<'_>,
    costs: &ActivationCostSequenceNode,
    x: KeywordCostX,
) -> MachineResult<Value> {
    let mut lowered = Vec::new();
    for cost in &costs.costs {
        lowered.extend(lower_keyword_cost_parts_with(cursor, cost, x)?);
    }
    Ok(match lowered.len() {
        0 => return Err(cursor.fail("a keyword cost with at least one payment")),
        1 => lowered.remove(0),
        _ => json!({ "kind": "compositeCost", "costs": lowered }),
    })
}

/// Claims a line whose first token is a registered parameterized casting
/// keyword. Splice additionally requires its `onto` relation, so an unrelated
/// sentence that merely starts with the same word is never intercepted.
pub(in crate::oracle::canonical) fn claims_promoted_cost_keyword_family(
    input: &AbilityInput<'_>,
) -> bool {
    let Some(keyword) = input
        .tokens
        .first()
        .and_then(|token| CostKeyword::from_head(&token.raw))
    else {
        return false;
    };
    let next = input.tokens.get(1);
    match keyword {
        CostKeyword::Splice => next.is_some_and(|token| token.raw.eq_ignore_ascii_case("onto")),
        CostKeyword::Dredge => next.is_some_and(|token| {
            !token.raw.is_empty() && token.raw.bytes().all(|byte| byte.is_ascii_digit())
        }),
        CostKeyword::Plot | CostKeyword::Foretell => {
            next.is_some_and(|token| token.token_type == "manaSymbol")
        }
    }
}

fn pay_mana(cost: &ManaCostNode) -> Value {
    json!({ "kind": "payMana", "manaCost": cost.as_oracle_cost() })
}

pub(in crate::oracle::canonical) fn parse_promoted_cost_keyword(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("keyword-cost-parameter", input.tokens);
    let node = recognize_cost_keyword(&mut cursor)?;
    cursor.enter("keyword.cost-keyword.lowering");
    let ability = match (node.keyword, &node.parameter) {
        (CostKeyword::Plot, CostKeywordParameter::Mana(cost)) => {
            json!({ "kind": "plot", "cost": pay_mana(cost) })
        }
        // CR 702.143a: the special action always costs {2}.
        (CostKeyword::Foretell, CostKeywordParameter::Mana(cost)) => json!({
            "kind": "foretell",
            "cost": pay_mana(cost),
            "exileCost": { "kind": "payMana", "manaCost": "{2}" },
        }),
        (CostKeyword::Dredge, CostKeywordParameter::Count(count)) => {
            json!({ "kind": "dredge", "count": integer(*count) })
        }
        (CostKeyword::Splice, CostKeywordParameter::SpliceOnto { quality, cost }) => {
            let onto = lower_spell_object_predicate(quality)
                .ok_or_else(|| cursor.fail("a spell quality with a runtime spell filter"))?;
            json!({ "kind": "splice", "onto": onto, "cost": pay_mana(cost) })
        }
        _ => return Err(cursor.fail("the parameter kind registered for this keyword")),
    };
    Ok(draft(
        json!({ "kind": "keywordAbility", "source": self_ref(), "ability": ability }),
        &[
            "Recognize a registered parameterized casting keyword from the shared token stream",
            "Read its typed parameter through the shared mana-cost, count, or spell-quality child",
            "Validate the optional reminder against the printed parameter",
            "Lower to the existing keyword primitive executed by the casting runtime",
        ],
    ))
}

#[cfg(test)]
#[path = "keyword_cost_tests.rs"]
mod keyword_cost_tests;
