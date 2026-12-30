//! Controlling another player (CR 724).
//!
//! ```text
//! PlayerControl := "you" ("control" | "gain" "control" "of") Player
//!                  "during" ("their" | "that" "player's") "next" Window
//!                  ["." "after" "that" "turn" "," "that" "player" "takes"
//!                   "an" "extra" "turn"]
//! Player        := "target" ("player" | "opponent") | "that" "player"
//! Window        := "turn" | "combat" "phase"
//! ```
//!
//! The controlled player is the clause's player: it is declared or bound like
//! the subject of any other player action. The extra turn is part of the
//! action because it follows the controlled turn, not the current one.
//!
//! Opposition Agent's two sentences are whole static abilities:
//!
//! ```text
//! SearchControl := "you" "control" "your" "opponents" "while" "they're"
//!                  "searching" "their" "libraries" "."
//! FoundExile    := "while" "an" "opponent" "is" "searching" "their" "library"
//!                  "," "they" "exile" "each" "card" "they" "find" "." "you"
//!                  "may" "play" "those" "cards" "for" "as" "long" "as" "they"
//!                  "remain" "exiled" ["," "and" "you" "may" Allowance "to"
//!                  "cast" "them"] "."
//! ```
use super::super::{MachineResult, OracleTokenCursor};
use super::source_sacrifice::atomic_action::player_subject::recognize_player_effect_subject;
use super::{
    EffectRecognitionContext, ManaSpendAllowanceNode, PlayerActionNode, PlayerBinding,
    SingularPlayerAction, recognize_mana_spend_allowance,
};

/// How long the control lasts once it begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PlayerControlWindow {
    NextTurn,
    NextCombatPhase,
}

/// The ability's controller controls the acting player during `window`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PlayerControlNode {
    pub window: PlayerControlWindow,
    /// `After that turn, that player takes an extra turn.`
    pub extra_turn_after: bool,
}

fn phrase_at(cursor: &OracleTokenCursor<'_>, offset: usize, phrase: &[&str]) -> bool {
    phrase.iter().enumerate().all(|(index, word)| {
        cursor
            .peek_ahead(offset + index)
            .is_some_and(|raw| raw.replace('\u{2019}', "'").eq_ignore_ascii_case(word))
    })
}

fn advance(cursor: &mut OracleTokenCursor<'_>, width: usize) -> MachineResult<()> {
    cursor.advance_to(cursor.position() + width)
}

/// The width of `you control` / `you gain control of` before a player.
/// Lexical lookahead only.
fn player_control_verb_width(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let width = if phrase_at(cursor, 0, &["you", "control"]) {
        2
    } else if phrase_at(cursor, 0, &["you", "gain", "control", "of"]) {
        4
    } else {
        return None;
    };
    [
        ["target", "player", "during"],
        ["target", "opponent", "during"],
        ["that", "player", "during"],
    ]
    .iter()
    .any(|player| phrase_at(cursor, width, player))
    .then_some(width)
}

/// Whether a player-controlling action starts here.
pub(in crate::oracle::canonical) fn player_control_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    player_control_verb_width(cursor).is_some()
}

/// Reads the action [`player_control_starts`] claimed. The last sentence
/// terminator stays with the enclosing sequence.
pub(in crate::oracle::canonical) fn recognize_player_control(
    cursor: &mut OracleTokenCursor<'_>,
    binding: PlayerBinding,
    antecedent: Option<PlayerBinding>,
    context: &EffectRecognitionContext,
) -> MachineResult<PlayerActionNode> {
    cursor.enter("player-control.verb");
    let width = player_control_verb_width(cursor)
        .ok_or_else(|| cursor.fail("`you control PLAYER during their next ...`"))?;
    advance(cursor, width)?;
    cursor.enter("player-control.player");
    let player =
        recognize_player_effect_subject(cursor, binding, antecedent, context.frame.event_player)?;
    cursor.enter("player-control.window");
    cursor.consume("during")?;
    if phrase_at(cursor, 0, &["that", "player's"]) {
        advance(cursor, 2)?;
    } else {
        cursor.consume("their")?;
    }
    cursor.consume("next")?;
    let window = if phrase_at(cursor, 0, &["combat", "phase"]) {
        advance(cursor, 2)?;
        PlayerControlWindow::NextCombatPhase
    } else {
        cursor.consume("turn")?;
        PlayerControlWindow::NextTurn
    };
    const EXTRA_TURN: &[&str] = &[
        ".", "after", "that", "turn", ",", "that", "player", "takes", "an", "extra", "turn",
    ];
    let extra_turn_after =
        window == PlayerControlWindow::NextTurn && phrase_at(cursor, 0, EXTRA_TURN);
    if extra_turn_after {
        cursor.enter("player-control.extra-turn");
        advance(cursor, EXTRA_TURN.len())?;
    }
    Ok(PlayerActionNode {
        player,
        action: SingularPlayerAction::Controlled(PlayerControlNode {
            window,
            extra_turn_after,
        }),
    })
}

/// A static ability about a player searching their library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum SearchingOpponentsStatic {
    /// Their decisions are the controller's while they search.
    Controlled,
    /// The cards they find are exiled, for the controller to play.
    FoundCardsExiled {
        spending: Option<ManaSpendAllowanceNode>,
    },
}

/// `Ok(None)` when the ability is neither sentence; each prefix commits.
pub(in crate::oracle::canonical) fn try_recognize_searching_opponents_static(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<SearchingOpponentsStatic>> {
    const CONTROLLED: &[&str] = &["you", "control", "your", "opponents", "while"];
    const SEARCHING: &[&str] = &["while", "an", "opponent", "is", "searching"];
    let node = if phrase_at(cursor, 0, CONTROLLED) {
        cursor.enter("static.searching-opponents.control");
        advance(cursor, CONTROLLED.len())?;
        cursor.require(
            phrase_at(cursor, 0, &["they're", "searching"]),
            "`they're searching their libraries`",
        )?;
        advance(cursor, 2)?;
        cursor.consume_phrase(&["their", "libraries"])?;
        SearchingOpponentsStatic::Controlled
    } else if phrase_at(cursor, 0, SEARCHING) {
        cursor.enter("static.searching-opponents.exile");
        advance(cursor, SEARCHING.len())?;
        cursor.consume_phrase(&[
            "their", "library", ",", "they", "exile", "each", "card", "they", "find", ".",
        ])?;
        cursor.enter("static.searching-opponents.permission");
        cursor.consume_phrase(&[
            "you", "may", "play", "those", "cards", "for", "as", "long", "as", "they", "remain",
            "exiled",
        ])?;
        let spending = if cursor.peek() == Some(",") {
            cursor.enter("static.searching-opponents.spending");
            cursor.consume_phrase(&[",", "and", "you", "may"])?;
            let allowance = recognize_mana_spend_allowance(cursor)?;
            cursor.consume_phrase(&["to", "cast", "them"])?;
            Some(allowance)
        } else {
            None
        };
        SearchingOpponentsStatic::FoundCardsExiled { spending }
    } else {
        return Ok(None);
    };
    cursor.enter("static.searching-opponents.terminator");
    cursor.consume(".")?;
    cursor.finish()?;
    Ok(Some(node))
}
