//! Keyword actions of the command-zone variants (Planechase, Archenemy) read
//! as controller actions of the shared effect grammar:
//!
//! ```text
//! Planeswalk  := "planeswalk"                                   CR 701.31a
//! Abandon     := "abandon" "this" "scheme"                      CR 701.33a
//! SetInMotion := "set" "that" "scheme" "in" "motion" ["again"]  CR 701.32
//! ```
//!
//! `planeswalk to|away from OBJECT` (CR 701.31b-c names a plane) and `set
//! N schemes in motion` have no frame here: the leftover words fail in the
//! enclosing sequence, never as a bare planeswalk. `that scheme` is the
//! scheme of the triggering `set a scheme in motion` event; the trigger
//! parent checks that its event binds one.

use super::super::{MachineResult, OracleTokenCursor};
use super::*;

/// The command-zone keyword actions (`ControllerKeywordAction`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CommandZoneKeywordAction {
    /// `planeswalk` (CR 701.31a): the planar controller planeswalks.
    Planeswalk,
    /// `abandon this scheme` (CR 701.33a): the source scheme is turned face
    /// down and put on the bottom of its owner's scheme deck.
    AbandonSourceScheme,
    /// `set that scheme in motion again` (CR 701.32b): the triggering
    /// scheme's abilities that trigger on being set in motion trigger again.
    SetTriggeringSchemeInMotion,
}

impl CommandZoneKeywordAction {
    /// The lexical row of an imperative verb; the argument frame is read by
    /// [`recognize_command_zone_action_arguments`].
    pub(super) fn from_imperative_verb(raw: &str) -> Option<Self> {
        if raw.eq_ignore_ascii_case("planeswalk") {
            Some(Self::Planeswalk)
        } else if raw.eq_ignore_ascii_case("abandon") {
            Some(Self::AbandonSourceScheme)
        } else if raw.eq_ignore_ascii_case("set") {
            Some(Self::SetTriggeringSchemeInMotion)
        } else {
            None
        }
    }
}

/// The argument frame after the consumed verb of one command-zone action.
pub(in crate::oracle::canonical) fn recognize_command_zone_action_arguments(
    cursor: &mut OracleTokenCursor<'_>,
    action: CommandZoneKeywordAction,
) -> MachineResult<ControllerKeywordActionNode> {
    match action {
        CommandZoneKeywordAction::Planeswalk => {
            cursor.enter("effect.command-zone.planeswalk");
            // `planeswalk to it`, `planeswalk away from this phenomenon`
            // name a plane: another frame, never the bare action.
            cursor.require(
                !cursor.peek().is_some_and(|raw| {
                    raw.eq_ignore_ascii_case("to") || raw.eq_ignore_ascii_case("away")
                }),
                "a bare `planeswalk` (CR 701.31a); a named destination has no frame",
            )?;
        }
        CommandZoneKeywordAction::AbandonSourceScheme => {
            cursor.enter("effect.command-zone.abandon.scheme");
            cursor.consume_phrase(&["this", "scheme"])?;
        }
        CommandZoneKeywordAction::SetTriggeringSchemeInMotion => {
            cursor.enter("effect.command-zone.set-in-motion.scheme");
            cursor.consume_phrase(&["that", "scheme"])?;
            cursor.enter("effect.command-zone.set-in-motion.motion");
            cursor.consume_phrase(&["in", "motion"])?;
            if cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("again"))
            {
                cursor.consume("again")?;
            }
        }
    }
    Ok(ControllerKeywordActionNode {
        action: ControllerKeywordAction::CommandZone(action),
        quantity: None,
        times: None,
    })
}
