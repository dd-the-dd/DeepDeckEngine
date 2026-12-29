//! Lowers the player-controlling actions and statics of
//! `automata/player_control.rs` (CR 724): `controlPlayer`, and Opposition
//! Agent's `controlSearchingPlayers` and `exileCardsFoundInLibrary`.
use super::super::*;
use crate::oracle::characteristic_vocabulary::type_line_has_permanent_card_type;
use crate::oracle::syntax::AbilityInput;

pub(in crate::oracle::canonical) fn lower_player_control(
    control: PlayerControlNode,
    player: Value,
) -> Value {
    let mut effect = json!({
        "kind": "controlPlayer",
        "player": player,
        "window": match control.window {
            PlayerControlWindow::NextTurn => "nextTurn",
            PlayerControlWindow::NextCombatPhase => "nextCombatPhase",
        },
    });
    if control.extra_turn_after {
        effect["extraTurnAfter"] = Value::Bool(true);
    }
    effect
}

/// `None` when the ability is not such a sentence.
pub(in crate::oracle::canonical) fn try_parse_searching_opponents_static(
    input: &AbilityInput<'_>,
) -> Option<MachineResult<CanonicalRuleDraft>> {
    let mut cursor = OracleTokenCursor::new("searching-opponents-static", input.tokens);
    let node = match try_recognize_searching_opponents_static(&mut cursor) {
        Ok(None) => return None,
        Ok(Some(node)) => node,
        Err(failure) => return Some(Err(failure)),
    };
    cursor.enter("static.searching-opponents.source");
    if let Err(failure) = cursor.require(
        type_line_has_permanent_card_type(input.face_type_line),
        "a permanent face for a battlefield-active ability",
    ) {
        return Some(Err(failure));
    }
    let opponents = json!({ "kind": "opponentsOf", "player": controller() });
    let modifier = match node {
        SearchingOpponentsStatic::Controlled => json!({
            "kind": "controlSearchingPlayers",
            "players": opponents,
        }),
        SearchingOpponentsStatic::FoundCardsExiled { spending } => {
            let mut modifier = json!({
                "kind": "exileCardsFoundInLibrary",
                "players": opponents,
            });
            if let Some(allowance) = &spending {
                modifier["spendManaAsThough"] = lower_mana_spend_allowance(allowance);
            }
            modifier
        }
    };
    Some(Ok(draft(
        json!({
            "kind": "staticAbility",
            "source": self_ref(),
            "activeWhile": active_while_battlefield(),
            "modifiers": [modifier],
        }),
        &[
            "Read the opponents searching their own libraries",
            "Read who decides for them, or what happens to the cards they find",
            "Lower to one battlefield-active modifier (CR 724.2, 701.23)",
        ],
    )))
}

#[cfg(test)]
#[path = "player_control_tests.rs"]
mod tests;
