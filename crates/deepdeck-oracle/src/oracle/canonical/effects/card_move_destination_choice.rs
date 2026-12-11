//! Per-card destination choices of a card move (`put that card onto the
//! battlefield or into your hand`, `put it into your hand or graveyard`).
//!
//! The instruction's performer chooses one written destination for each
//! moved card while the effect resolves (CR 608.2d). With N destinations the
//! choice is a partition of the moved cards: the performer chooses which
//! cards go to the first destination, then which of the remaining cards go
//! to the next one, and the cards left go to the last. Each part is moved by
//! the ordinary `moveCards` primitive, so no destination modifier, entry
//! replacement or binding has a second implementation here.
//!
//! Every destination is lowered by the shared card-action lowering of the
//! same move: the first on the real scope, each other one on a throwaway
//! copy of the scope taken before the move. A destination choice is lowered
//! only when every copy produced the same preparatory effects, the same
//! declarations and the same moved cards, so the choice changes nothing but
//! where each card goes. Any other difference fails explicitly.
use super::super::*;

const DESTINATION_CHOICE_ID: &str = "destinationChoice";

/// The keys of a lowered move that only the destination may change.
const DESTINATION_KEYS: [&str; 3] = ["to", "bind", "order"];

/// A move without its destination-dependent keys: what every destination of
/// one choice must share.
fn move_without_destination(movement: &Value) -> Value {
    let mut shared = movement.clone();
    if let Some(map) = shared.as_object_mut() {
        for key in DESTINATION_KEYS {
            map.remove(key);
        }
    }
    shared
}

/// The destinations of the choice in the order they are offered: a
/// battlefield destination first, so the shared lowering proves the moved
/// cards' identities for the entry and its binding names exactly the cards
/// that entered; every other destination keeps its written order. The
/// choice is symmetric (CR 608.2d), so the order changes no outcome.
fn offered_destinations(destination: &CardMoveDestinationNode) -> Vec<CardMoveDestinationNode> {
    let mut first = destination.clone();
    first.alternatives = Vec::new();
    let mut offered = std::iter::once(first)
        .chain(destination.alternatives.iter().cloned())
        .collect::<Vec<_>>();
    if let Some(battlefield) = offered
        .iter()
        .position(|option| option.zone == CardZoneName::Battlefield)
    {
        let entry = offered.remove(battlefield);
        offered.insert(0, entry);
    }
    offered
}

/// The shared card-action lowering of the move to one offered destination.
fn lower_destination_option(
    memory: &mut CardCollectionMemory,
    cursor: &mut OracleTokenCursor<'_>,
    decisions: &mut Vec<Value>,
    cards: &CardOperandNode,
    option: &CardMoveDestinationNode,
    declarations: TargetlessDeclarationSupport,
) -> MachineResult<Vec<Value>> {
    let action = CardActionNode::Move {
        cards: cards.clone(),
        destination: option.clone(),
    };
    memory.lower_action(cursor, &action, declarations, decisions)
}

/// Lowers one card action. A move with a destination choice is lowered as a
/// partition of its cards; every other action is the shared lowering's.
pub(in crate::oracle::canonical) fn lower_card_action_with_destination_choice(
    collections: &mut CardCollectionMemory,
    cursor: &mut OracleTokenCursor<'_>,
    action: &CardActionNode,
    declarations: TargetlessDeclarationSupport,
    target_decisions: &mut Vec<Value>,
) -> MachineResult<Vec<Value>> {
    let CardActionNode::Move { cards, destination } = action else {
        return collections.lower_action(cursor, action, declarations, target_decisions);
    };
    if destination.alternatives.is_empty() {
        return collections.lower_action(cursor, action, declarations, target_decisions);
    }
    cursor.enter("lower.card-action.move.destination-choice");
    let offered = offered_destinations(destination);
    cursor.require(
        offered
            .iter()
            .filter(|option| option.zone == CardZoneName::Battlefield)
            .count()
            <= 1,
        "at most one battlefield destination in a destination choice",
    )?;
    // An exiled card is linked, restated or returned by the exile's own
    // readers (CR 607.2a, 610.3); none of them reads a partial exile.
    cursor.require(
        offered.iter().all(|option| {
            option.zone != CardZoneName::Exile && option.until.is_none() && option.origin.is_none()
        }),
        "a destination choice without an exile destination",
    )?;
    cursor.require(
        offered.iter().all(|option| option.attached_to.is_none()),
        "a destination choice without an attached entry",
    )?;
    let scope_before = collections.clone();
    let decisions_before = target_decisions.clone();
    let mut first = lower_destination_option(
        collections,
        cursor,
        target_decisions,
        cards,
        &offered[0],
        declarations,
    )?;
    cursor.enter("lower.card-action.move.destination-choice.first");
    let first_move = first
        .pop()
        .filter(|movement| movement["kind"] == "moveCards")
        .ok_or_else(|| cursor.fail("one move of the chosen cards for each destination"))?;
    let shared = move_without_destination(&first_move);
    let mut moves = vec![first_move];
    for option in &offered[1..] {
        let mut scope = scope_before.clone();
        let mut decisions = decisions_before.clone();
        let mut option_cursor = cursor.clone();
        let mut lowered = lower_destination_option(
            &mut scope,
            &mut option_cursor,
            &mut decisions,
            cards,
            option,
            declarations,
        )?;
        cursor.enter("lower.card-action.move.destination-choice.alternative");
        let movement = lowered
            .pop()
            .filter(|movement| movement["kind"] == "moveCards")
            .ok_or_else(|| cursor.fail("one move of the chosen cards for each destination"))?;
        // The destinations differ only in where the cards go: the same
        // preparatory effects, declarations and moved cards.
        cursor.require(
            lowered == first
                && decisions == *target_decisions
                && move_without_destination(&movement) == shared,
            "destinations of one choice that move the same cards with the same preparation",
        )?;
        // Only the first offered destination binds what it moved.
        cursor.require(
            movement.get("bind").is_none(),
            "one destination of the choice that binds its moved cards",
        )?;
        moves.push(movement);
    }
    let cards_value = shared["cards"].clone();
    let mut effects = first;
    let mut remaining = cards_value;
    let last = moves.len() - 1;
    for (index, mut movement) in moves.into_iter().enumerate() {
        if index == last {
            movement["cards"] = remaining.clone();
            effects.push(movement);
            break;
        }
        // The performer chooses which of the remaining cards go here; any
        // number of them, so every card may go to any destination.
        let id = collections.allocate_selection_id(DESTINATION_CHOICE_ID);
        effects.push(json!({
            "kind": "chooseCards",
            "id": id,
            "player": controller(),
            "from": remaining,
            "minimum": 0,
            "maximum": {"kind": "countObjects", "objects": remaining},
        }));
        let chosen = decision_result(&id);
        movement["cards"] = chosen.clone();
        effects.push(movement);
        remaining = json!({"kind": "setDifference", "left": remaining, "right": chosen});
    }
    Ok(effects)
}

#[cfg(test)]
#[path = "card_move_destination_choice_tests.rs"]
mod tests;
