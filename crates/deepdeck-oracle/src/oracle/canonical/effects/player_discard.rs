use super::super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PlayerDiscardLoweringIds<'a> {
    pub target_player: &'a str,
    pub random_selection: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct BoundPlayerLowering<'a> {
    pub binding: PlayerBinding,
    pub target_id: &'a str,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::oracle::canonical) struct LoweredPlayerDiscardFragment {
    pub decisions: Vec<Value>,
    pub effects: Vec<Value>,
    pub declared_player: Option<(PlayerBinding, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PlayerDiscardLoweringError {
    InvalidDeclaredPlayerTarget,
    MissingBoundPlayer,
    BoundPlayerMismatch,
    UnsupportedNumericExpression,
    /// The card query of an every-matching-card discard has no card-domain
    /// lowering, or compares a number the discard cannot validate.
    UnsupportedCardPredicate,
}

/// Lowers the typed player-discard node exclusively to existing engine
/// primitives. Random discard is a generic random `chooseCards` over the
/// player's hand followed by a linked `discardCards` consumer.
pub(in crate::oracle::canonical) fn lower_player_discard_effect(
    node: &PlayerDiscardEffectNode,
    ids: PlayerDiscardLoweringIds<'_>,
    antecedent: Option<BoundPlayerLowering<'_>>,
) -> Result<LoweredPlayerDiscardFragment, PlayerDiscardLoweringError> {
    let lowered = lower_player_effect_subject(&node.player, ids.target_player, antecedent)?;
    let effects = lower_player_discard_action_for_player(node, ids, lowered.player)?;
    Ok(LoweredPlayerDiscardFragment {
        decisions: lowered.decisions,
        effects,
        declared_player: lowered.declared_player,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::oracle::canonical) struct LoweredPlayerSubject {
    pub player: Value,
    pub decisions: Vec<Value>,
    pub declared_player: Option<(PlayerBinding, String)>,
}

/// Shared declaration/reference lowering, independent of the player action.
pub(in crate::oracle::canonical) fn lower_player_effect_subject(
    subject: &PlayerEffectSubject,
    target_id: &str,
    antecedent: Option<BoundPlayerLowering<'_>>,
) -> Result<LoweredPlayerSubject, PlayerDiscardLoweringError> {
    let mut decisions = Vec::new();
    let mut declared_player = None;
    let player = match subject {
        PlayerEffectSubject::Controller => controller(),
        PlayerEffectSubject::EventPlayer => json!({ "kind": "triggeringPlayer" }),
        // Lowered by the sequence, which owns the object's target bindings.
        PlayerEffectSubject::ObjectRelation { .. } => {
            return Err(PlayerDiscardLoweringError::MissingBoundPlayer);
        }
        PlayerEffectSubject::DeclaredTarget { target, binding } => {
            let [slot] = target.slots.as_slice() else {
                return Err(PlayerDiscardLoweringError::InvalidDeclaredPlayerTarget);
            };
            let (_, candidates) = lower_target_selector_candidates(&slot.selector)
                .ok_or(PlayerDiscardLoweringError::InvalidDeclaredPlayerTarget)?;
            // The slot's own bounds: one player, or the exact pair of a
            // reciprocal exchange (`two target players`, CR 701.12c).
            decisions.push(target_decision(
                target_id,
                candidates,
                i64::from(slot.cardinality.minimum),
                i64::from(slot.cardinality.maximum),
            ));
            declared_player = Some((*binding, target_id.to_string()));
            chosen_target(target_id)
        }
        PlayerEffectSubject::Bound(binding) => {
            let antecedent = antecedent.ok_or(PlayerDiscardLoweringError::MissingBoundPlayer)?;
            if antecedent.binding != *binding {
                return Err(PlayerDiscardLoweringError::BoundPlayerMismatch);
            }
            chosen_target(antecedent.target_id)
        }
    };
    Ok(LoweredPlayerSubject {
        player,
        decisions,
        declared_player,
    })
}

/// Lower an already-resolved player identity without manufacturing a target.
/// Both singular subject resolution and scoped player iteration call this child.
pub(in crate::oracle::canonical) fn lower_player_discard_action_for_player(
    node: &PlayerDiscardEffectNode,
    ids: PlayerDiscardLoweringIds<'_>,
    player: Value,
) -> Result<Vec<Value>, PlayerDiscardLoweringError> {
    // CR 701.9a: the whole hand is one discard of every card in it.
    let count = match &node.quantity {
        DiscardQuantity::WholeHand => {
            return Ok(vec![json!({ "kind": "discardHand", "player": player })]);
        }
        // `discards all QUERY cards`: one discard of every matching card of
        // the acting player's hand, read on resolution (CR 701.9a). The
        // collection is the shared hand query; nothing is chosen.
        DiscardQuantity::Matching(predicate) => {
            // A numeric comparison needs the program's declarations, which
            // this child does not see: refused rather than lowered unchecked.
            if predicate.contains_numeric_comparison() {
                return Err(PlayerDiscardLoweringError::UnsupportedCardPredicate);
            }
            let filter = lower_card_object_predicate(predicate);
            if filter.is_null() {
                return Err(PlayerDiscardLoweringError::UnsupportedCardPredicate);
            }
            return Ok(vec![json!({
                "kind": "discardCards",
                "player": player.clone(),
                "cards": {
                    "kind": "cardsInZone",
                    "zone": hand(player),
                    "where": filter,
                },
            })]);
        }
        // `up to N cards` / `any number of cards`: the discarding player
        // chooses zero to N (or to every) card of their hand, then discards
        // exactly the chosen cards (CR 701.9a).
        DiscardQuantity::UpTo(_) | DiscardQuantity::AnyNumber => {
            let maximum = match &node.quantity {
                DiscardQuantity::UpTo(maximum) => lower_numeric_expression(maximum)
                    .ok_or(PlayerDiscardLoweringError::UnsupportedNumericExpression)?,
                _ => json!({
                    "kind": "countCards",
                    "zone": hand(player.clone()),
                    "where": Value::Null,
                }),
            };
            let selection_id = ids.random_selection;
            return Ok(vec![
                json!({
                    "kind": "chooseCards",
                    "id": selection_id,
                    "player": player.clone(),
                    "minimum": 0,
                    "maximum": maximum,
                    "candidates": {
                        "kind": "cards",
                        "zone": hand(player.clone()),
                        "where": Value::Null,
                    },
                }),
                json!({
                    "kind": "discardCards",
                    "player": player,
                    "cards": decision_result(selection_id),
                }),
            ]);
        }
        DiscardQuantity::Count(count) => lower_numeric_expression(count)
            .ok_or(PlayerDiscardLoweringError::UnsupportedNumericExpression)?,
    };

    let effects = match node.selection {
        CollectionSelectionMethod::Choice => vec![json!({
            "kind": "discardCards",
            "player": player,
            "count": count,
        })],
        CollectionSelectionMethod::Random => {
            let selection_id = ids.random_selection;
            vec![
                json!({
                    "kind": "chooseCards",
                    "id": selection_id,
                    "player": player.clone(),
                    "minimum": count.clone(),
                    "maximum": count,
                    "candidates": {
                        "kind": "cards",
                        "zone": hand(player.clone()),
                        "where": Value::Null,
                    },
                    "selection": { "kind": "random" },
                }),
                json!({
                    "kind": "discardCards",
                    "player": player,
                    "cards": decision_result(selection_id),
                    "selectionProvenance": {
                        "kind": "random",
                        "decisionId": selection_id,
                    },
                }),
            ]
        }
    };

    Ok(effects)
}

#[cfg(test)]
#[path = "player_discard_tests.rs"]
mod tests;
