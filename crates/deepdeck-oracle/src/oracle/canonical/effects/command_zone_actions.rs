//! Lowering of the command-zone keyword actions (`automata/command_zone_action.rs`)
//! into runtime primitives of `engine::command_zone`.

use super::super::*;

/// One primitive per action. The planeswalking player is the planar
/// controller (CR 701.31a, 901.6); the abandoned scheme is the ability's
/// source (CR 701.33a); the scheme set in motion again is the triggering
/// event's scheme (CR 701.32b), bound by the trigger parent.
pub(in crate::oracle::canonical) fn lower_command_zone_action(
    action: CommandZoneKeywordAction,
) -> Value {
    match action {
        CommandZoneKeywordAction::Planeswalk => {
            json!({"kind": "planeswalk", "player": {"kind": "planarController"}})
        }
        CommandZoneKeywordAction::AbandonSourceScheme => {
            json!({"kind": "abandonScheme", "scheme": self_ref()})
        }
        CommandZoneKeywordAction::SetTriggeringSchemeInMotion => {
            json!({"kind": "setSchemeInMotion", "scheme": {"kind": "triggeringScheme"}})
        }
    }
}
