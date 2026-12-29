//! The pregame opening-hand action frame (CR 103.6).
//!
//! ```text
//! PregameFrame := [Condition ","] "you" "may" Action [Origin] "."
//!                 ["if" "you" "do" "," PROGRAM]
//! Condition    := "if" SOURCE "is" "in" "your" "opening" "hand"
//!                 ["and" "you're" "not" "the" "starting" "player"]
//! Action       := "reveal" OBJECT | "exile" OBJECT
//!               | "begin" "the" "game" "with" OBJECT "on" "the" "battlefield"
//!                 ["with" COUNT COUNTER "counter(s)" "on" "it"]
//! Origin       := "from" "your" "opening" "hand"
//! ```
//!
//! Once the mulligans are done, a player may take an action with a card of
//! their opening hand (CR 103.6): begin the game with it on the battlefield
//! (CR 103.6a), or reveal or exile it so that an `If you do` program runs
//! (CR 103.6b-c). The opening hand is proved either by the leading
//! condition or by the action's written origin; the frame refuses an action
//! whose card is merely `in your hand` during the game. The source and its
//! later pronoun are read by the shared reference machine. This automaton
//! stops at the first token of the `If you do` program, which the shared
//! effect program reads (`effects/opening_hand_battlefield.rs`).
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

use super::super::{MachineResult, OracleTokenCursor};
use super::{
    LocalObjectReference, recognize_source_reference, recognize_source_reference_with_antecedent,
};

/// The action a player takes with a card of their opening hand (CR 103.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PregameActionNode {
    /// `reveal OBJECT`: the card stays in the hand, revealed (CR 103.6b).
    Reveal,
    /// `exile OBJECT`: the card moves from the hand to exile (CR 103.6c).
    Exile,
    /// `begin the game with OBJECT on the battlefield` (CR 103.6a).
    BeginOnBattlefield,
}

impl PregameActionNode {
    /// The runtime name of the action.
    pub(in crate::oracle::canonical) fn runtime_name(self) -> &'static str {
        match self {
            Self::Reveal => "reveal",
            Self::Exile => "exile",
            Self::BeginOnBattlefield => "beginOnBattlefield",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct OpeningHandFrameNode {
    /// `If SOURCE is in your opening hand,`: the leading condition's object.
    pub condition_source: Option<LocalObjectReference>,
    /// `and you're not the starting player` (CR 103.1): the action exists
    /// only for a player who does not take the first turn.
    pub not_starting_player: bool,
    pub action: PregameActionNode,
    /// `with a KIND counter on it`: the counters the permanent begins the
    /// game with (CR 122.6).
    pub entering_counters: Option<super::EnteringCountersNode>,
    /// The object of the action: the source or its pronoun.
    pub object: LocalObjectReference,
    /// `from your opening hand` written after the action's object.
    pub origin_written: bool,
    /// The token where the `If you do` program begins; the cursor stands
    /// there. `None` when the frame ends with its action's sentence.
    pub outcome_start: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpeningHandFrameState {
    Start,
    Conditional,
    Source,
    SourceState,
    HandRelation,
    HandOwner,
    StartingPlayer,
    Separator,
    Player,
    Modality,
    Action,
    ActionObject,
    Begin,
    GameArticle,
    GameScope,
    ObjectRelation,
    EnteringObject,
    DestinationRelation,
    DestinationArticle,
    DestinationZone,
    EnteringCounters,
    Origin,
    ZoneProof,
    Terminator,
    Outcome,
    Complete,
}

#[derive(Default)]
struct OpeningHandFrame {
    condition_source: Option<LocalObjectReference>,
    not_starting_player: bool,
    entering_counters: Option<super::EnteringCountersNode>,
    action: Option<PregameActionNode>,
    object: Option<LocalObjectReference>,
    origin_written: bool,
    outcome_start: Option<usize>,
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

/// Reads `your opening hand` (the hand zone as it is once the mulligans are
/// done, CR 103.5), entering one state per word.
fn recognize_opening_hand(
    cursor: &mut OracleTokenCursor<'_>,
    owner_state: &'static str,
    qualifier_state: &'static str,
    zone_state: &'static str,
) -> MachineResult<()> {
    cursor.enter(owner_state);
    cursor.consume("your")?;
    cursor.enter(qualifier_state);
    cursor.consume("opening")?;
    cursor.enter(zone_state);
    let zone = cursor.consume_type("zoneWord")?;
    cursor.require(zone.raw.eq_ignore_ascii_case("hand"), "the hand zone")
}

/// Recognizes the pregame action frame up to its `If you do` program.
pub(in crate::oracle::canonical) fn recognize_opening_hand_frame(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<OpeningHandFrameNode> {
    let mut state = OpeningHandFrameState::Start;
    let mut frame = OpeningHandFrame::default();

    loop {
        state = match state {
            OpeningHandFrameState::Start => {
                cursor.enter("pregame.opening-hand.start");
                if word_at(cursor, 0, "if") {
                    OpeningHandFrameState::Conditional
                } else {
                    OpeningHandFrameState::Player
                }
            }
            OpeningHandFrameState::Conditional => {
                cursor.enter("pregame.opening-hand.conditional");
                let conditional = cursor.consume_type("logicWord")?;
                cursor.require(
                    conditional.raw.eq_ignore_ascii_case("if"),
                    "the `if` conditional",
                )?;
                OpeningHandFrameState::Source
            }
            OpeningHandFrameState::Source => {
                cursor.enter("pregame.opening-hand.source");
                frame.condition_source = Some(recognize_source_reference(
                    cursor,
                    name_links,
                    name_failure,
                )?);
                OpeningHandFrameState::SourceState
            }
            OpeningHandFrameState::SourceState => {
                cursor.enter("pregame.opening-hand.source-state");
                cursor.consume("is")?;
                OpeningHandFrameState::HandRelation
            }
            OpeningHandFrameState::HandRelation => {
                cursor.enter("pregame.opening-hand.hand-relation");
                cursor.consume("in")?;
                OpeningHandFrameState::HandOwner
            }
            OpeningHandFrameState::HandOwner => {
                recognize_opening_hand(
                    cursor,
                    "pregame.opening-hand.hand-owner",
                    "pregame.opening-hand.opening-qualifier",
                    "pregame.opening-hand.hand-zone",
                )?;
                if word_at(cursor, 0, "and") {
                    OpeningHandFrameState::StartingPlayer
                } else {
                    OpeningHandFrameState::Separator
                }
            }
            OpeningHandFrameState::StartingPlayer => {
                // The player who takes the first turn is known before any
                // pregame action is offered (CR 103.1, 103.6); no other
                // conjoined condition is read here.
                cursor.enter("pregame.opening-hand.starting-player");
                cursor.consume("and")?;
                let subject = cursor
                    .peek()
                    .filter(|raw| {
                        raw.eq_ignore_ascii_case("you're") || raw.eq_ignore_ascii_case("you’re")
                    })
                    .map(str::to_owned);
                let subject = cursor.require_value(subject, "`you're`")?;
                cursor.consume(&subject)?;
                cursor.consume_phrase(&["not", "the", "starting", "player"])?;
                frame.not_starting_player = true;
                OpeningHandFrameState::Separator
            }
            OpeningHandFrameState::Separator => {
                cursor.enter("pregame.opening-hand.separator");
                cursor.consume(",")?;
                OpeningHandFrameState::Player
            }
            OpeningHandFrameState::Player => {
                cursor.enter("pregame.opening-hand.player");
                cursor.consume("you")?;
                OpeningHandFrameState::Modality
            }
            OpeningHandFrameState::Modality => {
                cursor.enter("pregame.opening-hand.modality");
                let modality = cursor.consume_type("modalityWord")?;
                cursor.require(
                    modality.raw.eq_ignore_ascii_case("may"),
                    "the optional `may` modality",
                )?;
                OpeningHandFrameState::Action
            }
            OpeningHandFrameState::Action => {
                cursor.enter("pregame.opening-hand.action");
                if word_at(cursor, 0, "begin") {
                    OpeningHandFrameState::Begin
                } else if word_at(cursor, 0, "reveal") {
                    cursor.consume("reveal")?;
                    frame.action = Some(PregameActionNode::Reveal);
                    OpeningHandFrameState::ActionObject
                } else if word_at(cursor, 0, "exile") {
                    cursor.consume("exile")?;
                    frame.action = Some(PregameActionNode::Exile);
                    OpeningHandFrameState::ActionObject
                } else {
                    return Err(cursor.fail(
                        "a pregame action with the opening-hand card: `reveal`, `exile` or `begin the game with` (CR 103.6)",
                    ));
                }
            }
            OpeningHandFrameState::ActionObject => {
                cursor.enter("pregame.opening-hand.action-object");
                frame.object = Some(recognize_source_reference_with_antecedent(
                    cursor,
                    name_links,
                    name_failure,
                    frame.condition_source.as_ref(),
                )?);
                if word_at(cursor, 0, "from") {
                    OpeningHandFrameState::Origin
                } else {
                    OpeningHandFrameState::ZoneProof
                }
            }
            OpeningHandFrameState::Origin => {
                cursor.enter("pregame.opening-hand.origin");
                cursor.consume("from")?;
                recognize_opening_hand(
                    cursor,
                    "pregame.opening-hand.origin-owner",
                    "pregame.opening-hand.origin-qualifier",
                    "pregame.opening-hand.origin-zone",
                )?;
                frame.origin_written = true;
                OpeningHandFrameState::ZoneProof
            }
            OpeningHandFrameState::Begin => {
                cursor.enter("pregame.opening-hand.begin");
                cursor.consume("begin")?;
                frame.action = Some(PregameActionNode::BeginOnBattlefield);
                OpeningHandFrameState::GameArticle
            }
            OpeningHandFrameState::GameArticle => {
                cursor.enter("pregame.opening-hand.game-article");
                cursor.consume("the")?;
                OpeningHandFrameState::GameScope
            }
            OpeningHandFrameState::GameScope => {
                cursor.enter("pregame.opening-hand.game-scope");
                cursor.consume("game")?;
                OpeningHandFrameState::ObjectRelation
            }
            OpeningHandFrameState::ObjectRelation => {
                cursor.enter("pregame.opening-hand.object-relation");
                cursor.consume("with")?;
                OpeningHandFrameState::EnteringObject
            }
            OpeningHandFrameState::EnteringObject => {
                cursor.enter("pregame.opening-hand.entering-object");
                frame.object = Some(recognize_source_reference_with_antecedent(
                    cursor,
                    name_links,
                    name_failure,
                    frame.condition_source.as_ref(),
                )?);
                OpeningHandFrameState::DestinationRelation
            }
            OpeningHandFrameState::DestinationRelation => {
                cursor.enter("pregame.opening-hand.destination-relation");
                cursor.consume("on")?;
                OpeningHandFrameState::DestinationArticle
            }
            OpeningHandFrameState::DestinationArticle => {
                cursor.enter("pregame.opening-hand.destination-article");
                cursor.consume("the")?;
                OpeningHandFrameState::DestinationZone
            }
            OpeningHandFrameState::DestinationZone => {
                cursor.enter("pregame.opening-hand.destination-zone");
                let zone = cursor.consume_type("zoneWord")?;
                cursor.require(
                    zone.raw.eq_ignore_ascii_case("battlefield"),
                    "the battlefield zone",
                )?;
                if word_at(cursor, 0, "with") {
                    OpeningHandFrameState::EnteringCounters
                } else {
                    OpeningHandFrameState::ZoneProof
                }
            }
            OpeningHandFrameState::EnteringCounters => {
                cursor.enter("pregame.opening-hand.entering-counters");
                frame.entering_counters = Some(super::recognize_entering_counters(cursor)?);
                OpeningHandFrameState::ZoneProof
            }
            OpeningHandFrameState::ZoneProof => {
                // CR 103.6: only a card of the opening hand, once the
                // mulligans are done, offers a pregame action. `You may
                // reveal this card` alone names a card in hand during the
                // game, which is no pregame action.
                cursor.enter("pregame.opening-hand.zone-proof");
                cursor.require(
                    frame.condition_source.is_some() != frame.origin_written,
                    "the opening hand, stated once: `If this card is in your opening hand` or `from your opening hand` (CR 103.6)",
                )?;
                OpeningHandFrameState::Terminator
            }
            OpeningHandFrameState::Terminator => {
                cursor.enter("pregame.opening-hand.terminator");
                cursor.consume(".")?;
                if cursor.peek().is_none() {
                    OpeningHandFrameState::Complete
                } else {
                    OpeningHandFrameState::Outcome
                }
            }
            OpeningHandFrameState::Outcome => {
                // `If you do,` observes whether the player took the action
                // (CR 608.2c); the program after it is read by the shared
                // effect program.
                cursor.enter("pregame.opening-hand.outcome");
                cursor.consume_phrase(&["if", "you", "do", ","])?;
                frame.outcome_start = Some(cursor.position());
                OpeningHandFrameState::Complete
            }
            OpeningHandFrameState::Complete => {
                cursor.enter("pregame.opening-hand.complete");
                if frame.outcome_start.is_none() {
                    cursor.finish()?;
                }
                return Ok(OpeningHandFrameNode {
                    condition_source: frame.condition_source,
                    not_starting_player: frame.not_starting_player,
                    entering_counters: frame.entering_counters,
                    action: cursor.require_value(frame.action, "a pregame action")?,
                    object: cursor.require_value(frame.object, "a resolved action object")?,
                    origin_written: frame.origin_written,
                    outcome_start: frame.outcome_start,
                });
            }
        };
    }
}

#[cfg(test)]
#[path = "opening_hand_battlefield_tests.rs"]
mod tests;
