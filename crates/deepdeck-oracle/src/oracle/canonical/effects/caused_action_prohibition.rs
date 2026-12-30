//! Lowers `Spells and abilities PLAYERS control can't cause PERFORMER to
//! ACTION` (`automata/caused_action_prohibition.rs`) to one static modifier:
//! `prohibitCausedAction`, the players whose spells and abilities it reads
//! (`controllers`) and the action those can't make their own controller
//! perform (`action`), or `preventOpponentForcedSacrifice`, the player whom
//! no opponent's spell or ability makes sacrifice.
use super::super::*;
use crate::oracle::characteristic_vocabulary::type_line_has_permanent_card_type;
use crate::oracle::syntax::AbilityInput;

/// `None` when the ability is not such a sentence.
pub(in crate::oracle::canonical) fn try_parse_caused_action_prohibition(
    input: &AbilityInput<'_>,
) -> Option<MachineResult<CanonicalRuleDraft>> {
    let mut cursor = OracleTokenCursor::new("caused-action-prohibition", input.tokens);
    let node = match try_recognize_caused_action_prohibition(&mut cursor) {
        Ok(None) => return None,
        Ok(Some(node)) => node,
        Err(failure) => return Some(Err(failure)),
    };
    cursor.enter("static.caused-action.source");
    if let Err(failure) = cursor.require(
        type_line_has_permanent_card_type(input.face_type_line),
        "a permanent face for a battlefield-active prohibition",
    ) {
        return Some(Err(failure));
    }
    let controllers = match node.controllers {
        CauseControllers::You => controller(),
        CauseControllers::Opponents => json!({ "kind": "opponentsOf", "player": controller() }),
    };
    let modifier = match node.action {
        CausedActionNode::SearchOwnLibrary => json!({
            "kind": "prohibitCausedAction",
            "controllers": controllers,
            "action": "searchOwnLibrary",
        }),
        CausedActionNode::YouSacrificePermanents => json!({
            "kind": "preventOpponentForcedSacrifice",
            "player": controller(),
        }),
    };
    Some(Ok(draft(
        json!({
            "kind": "staticAbility",
            "source": self_ref(),
            "activeWhile": active_while_battlefield(),
            "modifiers": [modifier],
        }),
        &[
            "Read whose spells and abilities the prohibition is about",
            "Read the player and the action they can't make that player perform",
            "Lower to one battlefield-active prohibition (CR 101.2)",
        ],
    )))
}

#[cfg(test)]
#[path = "caused_action_prohibition_tests.rs"]
mod tests;
