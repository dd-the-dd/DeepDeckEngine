use super::super::*;
use crate::oracle::syntax::AbilityInput;

const PERMANENT: &str = "swapPermanent";
const CARD: &str = "swapCard";

pub(in crate::oracle::canonical) fn claims_promoted_activated_target_swap_family(
    input: &AbilityInput<'_>,
) -> bool {
    activated_target_swap_starts(input.tokens)
}

/// Declares the permanent target, then the card target among the cards of
/// its controller's graveyard (CR 601.2c: targets are chosen in order). On
/// resolution, only when both targets are still legal (CR 608.2b), the
/// permanent's controller returns the card and sacrifices the permanent in
/// one simultaneous instruction. The return is listed first so the player
/// it names, the permanent's controller, is read before the permanent
/// leaves.
pub(in crate::oracle::canonical) fn parse_promoted_activated_target_swap(
    input: &AbilityInput<'_>,
) -> MachineResult<CanonicalRuleDraft> {
    let mut cursor = OracleTokenCursor::new("activated-target-swap", input.tokens);
    let ability = recognize_activated_target_swap(&mut cursor)?;
    cursor.enter("activation.target-swap.lowering");
    let permanent_filter = lower_card_object_predicate(&ability.permanent);
    let card_filter = lower_card_object_predicate(&ability.card);
    cursor.require(
        !permanent_filter.is_null() && !card_filter.is_null(),
        "card kinds the runtime card filter can express",
    )?;
    let costs = lower_activation_cost_list(&mut cursor, &ability.costs.costs)?;
    let that_player = json!({"kind": "controllerOf", "object": chosen_target(PERMANENT)});
    let rule = json!({
        "kind": "activatedAbility",
        "source": self_ref(),
        "costs": costs,
        "declaration": {
            "kind": "castingDeclaration",
            "decisions": [
                target_decision(
                    PERMANENT,
                    json!({"kind": "permanents", "where": permanent_filter}),
                    1,
                    1,
                ),
                target_decision(
                    CARD,
                    json!({
                        "kind": "cards",
                        "where": card_filter,
                        "zone": {"kind": "graveyard", "player": that_player},
                    }),
                    1,
                    1,
                ),
            ],
        },
        "effects": [{
            "kind": "conditional",
            "condition": {
                "kind": "and",
                "operands": [
                    {"kind": "targetLegal", "target": PERMANENT},
                    {"kind": "targetLegal", "target": CARD},
                ],
            },
            "then": [{
                "kind": "simultaneous",
                "effects": [
                    {
                        "kind": "moveCards",
                        "cards": {"kind": "chosenTargets", "id": CARD},
                        "to": {"kind": "battlefield", "player": that_player, "tapped": false},
                    },
                    {
                        "kind": "sacrificePermanent",
                        "performer": that_player,
                        "permanent": chosen_target(PERMANENT),
                    },
                ],
            }],
        }],
    });
    Ok(draft(
        with_activation_object_cost_decisions(rule, &ability.costs),
        &[
            "Read a permanent target and a card target of its controller's graveyard",
            "Require both targets to be legal on resolution",
            "Return the card and sacrifice the permanent in one simultaneous instruction",
        ],
    ))
}
