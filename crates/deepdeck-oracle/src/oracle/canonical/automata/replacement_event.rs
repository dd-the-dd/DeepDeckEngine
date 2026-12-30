//! Replaced events read after `would` (CR 614.1a, 614.1c, 614.10, 121.6).
//!
//! ```text
//! Replacement    := "If" EVENT "," BODY
//! EVENT          := PLAYER "would" "draw" "a" "card" [DRAW-EXCEPTION]
//!                   ["while" CONDITION]
//!                 | PLAYER "would" "lose" "the" "game"
//!                 | "you" "would" "lose" "unspent" "mana"
//!                 | "you" "would" "begin" "your" "turn" "while" CONDITION
//!                 | SOURCE "would" "enter" ["the" "battlefield"]
//! PLAYER         := "you" | "an" "opponent" | "a" "player" | "target" "player"
//! DRAW-EXCEPTION := "except" "the" "first" "one" PRONOUN "draw" "in" "each"
//!                   "of" POSSESSIVE "draw" "steps"
//! BODY (draw)    := "draw" N "cards" "instead" "."
//!                 | ["you" "may"] "instead" [SKIP ("." | "and")] PROGRAM
//!                 | SKIP "instead" "."
//!                 | "you" "may" "skip" "that" "draw" "instead" "."
//!                 | ["you" "may"] PROGRAM' "instead" "." [PROGRAM'']
//!                   -- the postposed `instead` closes the first sentence of
//!                   -- one program read without it (CR 614.1a)
//! NEXT-TIME      := "the" "next" "time" PLAYER "would" "draw" "a" "card"
//!                   "this" "turn" "," BODY (draw)
//!                   -- a created replacement applying once (CR 614.1a, 611.2a)
//! SKIP           := ("that" "player" "skips" | "they" "skip" | "you" "skip")
//!                   "that" "draw"
//! BODY (game)    := ["you" "may"] "instead" PROGRAM
//!                 | ["you" "may"] PROGRAM' "instead" "." [PROGRAM'']
//!                   -- the event does not happen; the program is performed
//!                   -- instead (CR 614.1a, 104.3)
//! BODY (turn)    := "you" "may" "skip" "that" "turn" "instead" "."
//!                   "If" "you" "do" "," PROGRAM
//!                   -- the turn does not happen; the program is the first
//!                   -- thing of the next turn taken (CR 614.10, 614.10b)
//! BODY (mana)    := "that" "mana" "becomes" COLOR "instead" "."
//! BODY (entry)   := ["you" "may"] COST "instead" "."
//!                   "If" "you" "do" "," "put" SOURCE "onto" "the" "battlefield" "."
//!                   "If" "you" "don't" "," "put" "it" "into" "its" "owner's" "graveyard" "."
//! ```
//!
//! The subject and the event verb are read with the shared clause lexicon
//! (`consume_lemma`); the frame commits once both are read, so another
//! replacement family keeps an event this reader does not own. The program
//! performed instead is the shared instruction program (`PROGRAM`) or the
//! shared resolution cost (`COST`); `SKIP` only restates that the replaced
//! draw does not happen. A replacement program the runtime cannot apply to
//! the replaced event fails at its own state instead of being approximated.
use super::super::{ChildOutcome, CommitPoint, MachineResult, OracleTokenCursor};
use super::*;
use super::{
    LocalPlayerReference, NumericAtom, VerbAgreement, VerbLemma, consume_lemma,
    recognize_numeric_atom,
};
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

/// The player whose event is replaced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ReplacedEventPlayer {
    /// `you`: the replacement's controller.
    Controller,
    /// `an opponent`: each opponent of the replacement's controller.
    Opponent,
    /// `a player`: every player.
    Any,
    /// `target player`: the player a resolving spell declares when it
    /// creates the replacement (CR 611.2a). Only a created replacement
    /// has one.
    Target,
}

/// The replaced event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ReplacedEventNode {
    /// `PLAYER would draw a card` (CR 121.6): one draw, possibly excepting
    /// the first draw of the player's draw step.
    Draw {
        player: ReplacedEventPlayer,
        except_first_in_draw_step: bool,
    },
    /// `PLAYER would draw one or more cards`: one draw event of any number
    /// of cards, replaced as a whole (CR 121.2, 614.1a), not card by card.
    DrawOneOrMore { player: ReplacedEventPlayer },
    /// `PLAYER would lose unspent mana` (CR 500.4): the player's mana pool
    /// empties as a step or phase ends.
    LoseUnspentMana { player: LocalPlayerReference },
    /// `PLAYER would lose the game` (CR 104.3, 614.1a): any way the player
    /// would lose, a state-based loss or an effect's.
    LoseGame { player: ReplacedEventPlayer },
    /// `you would begin your turn` (CR 500.11, 614.10): any turn the
    /// controller is due to take, an extra one included.
    BeginTurn,
    /// `SOURCE would enter [the battlefield]` (CR 614.1c, 614.12): the
    /// source's own entry, replaced before it happens.
    SourceEntry,
}

/// The program performed instead of the replaced event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ReplacementProgramNode {
    /// `draw N cards`: the replaced draw becomes N draws.
    Draw { count: i64 },
    /// `draw that many cards plus N`: the replaced draw event draws N more
    /// cards than it would have.
    DrawThatManyPlus { additional: i64 },
    /// `that mana becomes COLOR`: the mana stays in the pool as that type
    /// (`W`, `U`, `B`, `R`, `G` or `C`, CR 106.4).
    ManaBecomes { symbol: &'static str },
    /// The replaced draw does not happen (CR 614.1a, 614.10); the
    /// replacement performs `EventReplacementNode::body` instead, when it
    /// states one.
    SkipDraw,
    /// The replaced player event does not happen; the replacement performs
    /// `EventReplacementNode::body` instead (CR 614.1a).
    PerformInstead,
    /// `[you may] COST instead. If you do, put SOURCE onto the battlefield.
    /// If you don't, put it into its owner's graveyard.`: the source enters
    /// only if the cost is paid (CR 614.1c, 614.12); otherwise it goes to
    /// its owner's graveyard instead. A cost without `you may` is paid when
    /// it can be (CR 118.3).
    EntryCost {
        cost: ResolutionCostNode,
        optional: bool,
    },
}

#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) struct EventReplacementNode {
    pub event: ReplacedEventNode,
    pub program: ReplacementProgramNode,
    /// The shared instruction program performed instead of a skipped draw
    /// (`instead you create a Treasure token`), read with the event's player
    /// bound as `that player`.
    pub body: Option<EffectProgramNode>,
    /// `you may ... instead`: the replacement's controller chooses, as the
    /// event would happen, whether it applies (CR 614.1a); declined, the
    /// event happens unless another replacement applies.
    pub optional: bool,
    /// `The next time PLAYER would draw a card this turn,`: a created
    /// replacement that applies to one event only, then ends (CR 614.1a).
    pub next_time_only: bool,
    /// `... would draw a card while CONDITION,`: the shared static condition
    /// that must hold as the event would happen (CR 614.1a, 611.3a).
    pub condition: Option<StaticConditionNode>,
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

/// `PLAYER would`: the event's player (lexical; the verb commits).
fn recognize_event_player(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ReplacedEventPlayer> {
    cursor.enter("replacement.event.subject");
    let (words, player): (&[&str], ReplacedEventPlayer) = if word_at(cursor, 0, "you") {
        (&["you"], ReplacedEventPlayer::Controller)
    } else if word_at(cursor, 0, "an") && word_at(cursor, 1, "opponent") {
        (&["an", "opponent"], ReplacedEventPlayer::Opponent)
    } else if word_at(cursor, 0, "a") && word_at(cursor, 1, "player") {
        (&["a", "player"], ReplacedEventPlayer::Any)
    } else if word_at(cursor, 0, "target") && word_at(cursor, 1, "player") {
        (&["target", "player"], ReplacedEventPlayer::Target)
    } else {
        return Err(cursor.fail(
            "`you`, `an opponent`, `a player` or `target player` as the replaced event's player",
        ));
    };
    cursor.consume_phrase(words)?;
    Ok(player)
}

/// `except the first one PRONOUN draw[s] in each of POSSESSIVE draw steps`
/// (CR 504.1): the pronoun and possessive restate the event's player.
fn recognize_first_draw_step_exception(
    cursor: &mut OracleTokenCursor<'_>,
    player: ReplacedEventPlayer,
) -> MachineResult<()> {
    cursor.enter("replacement.event.draw.exception");
    cursor.consume_phrase(&["except", "the", "first", "one"])?;
    let (pronoun, possessive) = match player {
        ReplacedEventPlayer::Controller => ("you", "your"),
        _ => ("they", "their"),
    };
    cursor.consume(pronoun)?;
    consume_lemma(cursor, VerbLemma::Draw, VerbAgreement::Base)?;
    cursor.enter("replacement.event.draw.exception.step");
    cursor.consume_phrase(&["in", "each", "of", possessive, "draw", "steps"])?;
    Ok(())
}

fn recognize_draw_event(
    cursor: &mut OracleTokenCursor<'_>,
    player: ReplacedEventPlayer,
) -> MachineResult<ReplacedEventNode> {
    cursor.enter("replacement.event.draw.object");
    if word_at(cursor, 0, "one") && word_at(cursor, 1, "or") && word_at(cursor, 2, "more") {
        cursor.enter("replacement.event.draw.one-or-more");
        cursor.consume_phrase(&["one", "or", "more", "cards"])?;
        return Ok(ReplacedEventNode::DrawOneOrMore { player });
    }
    cursor.consume_phrase(&["a", "card"])?;
    let except_first_in_draw_step = if word_at(cursor, 0, "except") {
        recognize_first_draw_step_exception(cursor, player)?;
        true
    } else {
        false
    };
    Ok(ReplacedEventNode::Draw {
        player,
        except_first_in_draw_step,
    })
}

/// `draw N cards instead` for a replaced draw.
fn recognize_draw_program(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ReplacementProgramNode> {
    cursor.enter("replacement.program.draw");
    consume_lemma(cursor, VerbLemma::Draw, VerbAgreement::Base)?;
    cursor.enter("replacement.program.draw.count");
    // The program owns the diagnosis of its count: an article (`draw a card
    // instead`) is an atom the numeric child may reject at its own state.
    let mut amount = cursor.clone();
    let count = match recognize_numeric_atom(&mut amount) {
        Ok(NumericAtom::Integer(count)) if count >= 2 => {
            *cursor = amount;
            count
        }
        _ => {
            return Err(cursor.fail("a literal number of cards greater than the one replaced draw"));
        }
    };
    cursor.consume("cards")?;
    Ok(ReplacementProgramNode::Draw { count })
}

/// `[you] draw that many cards plus N instead .` after a replaced draw of one
/// or more cards: the draw event draws N more cards (CR 614.1a). The
/// subject, when written, restates the event's player.
fn recognize_draw_that_many_program(
    cursor: &mut OracleTokenCursor<'_>,
    player: ReplacedEventPlayer,
) -> MachineResult<ReplacementProgramNode> {
    cursor.enter("replacement.program.draw-that-many.subject");
    if player == ReplacedEventPlayer::Controller && word_at(cursor, 0, "you") {
        cursor.consume("you")?;
    }
    consume_lemma(cursor, VerbLemma::Draw, VerbAgreement::Base)?;
    cursor.enter("replacement.program.draw-that-many.count");
    cursor.consume_phrase(&["that", "many", "cards", "plus"])?;
    let additional = match recognize_numeric_atom(cursor)? {
        NumericAtom::Integer(additional) if additional >= 1 => additional,
        _ => return Err(cursor.fail("a positive literal number of additional cards")),
    };
    cursor.enter("replacement.program.draw-that-many.instead");
    cursor.consume_phrase(&["instead", "."])?;
    Ok(ReplacementProgramNode::DrawThatManyPlus { additional })
}

/// `that player skips|they skip|you skip that draw` at the cursor: the
/// replaced draw restated as not happening.
fn skipped_draw_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    (word_at(cursor, 0, "that") && word_at(cursor, 1, "player") && word_at(cursor, 2, "skips"))
        || ((word_at(cursor, 0, "they") || word_at(cursor, 0, "you")) && word_at(cursor, 1, "skip"))
}

/// The event's player named again as the subject of `skip that draw`:
/// `you` for the controller, `that player` or `they` for any other player.
fn recognize_skipped_draw(
    cursor: &mut OracleTokenCursor<'_>,
    player: ReplacedEventPlayer,
) -> MachineResult<()> {
    cursor.enter("replacement.program.skip.subject");
    let agreement = match player {
        ReplacedEventPlayer::Controller => {
            cursor.consume("you")?;
            VerbAgreement::Base
        }
        _ if word_at(cursor, 0, "that") => {
            cursor.consume_phrase(&["that", "player"])?;
            VerbAgreement::ThirdPersonSingular
        }
        _ => {
            cursor.consume("they")?;
            VerbAgreement::Base
        }
    };
    cursor.enter("replacement.program.skip.verb");
    consume_lemma(cursor, VerbLemma::Skip, agreement)?;
    cursor.enter("replacement.program.skip.object");
    cursor.consume_phrase(&["that", "draw"])?;
    Ok(())
}

/// Where the instruction program performed instead of a skipped draw is
/// written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DrawReplacementBody {
    /// No program: the draw only does not happen.
    None,
    /// The program starts at the cursor (`instead PROGRAM`).
    Follows,
    /// `PROGRAM instead . [PROGRAM]`: the program starts at the cursor and
    /// the `instead` at this absolute index closes its first sentence.
    PostposedInstead(usize),
}

/// What a replaced draw becomes: more draws, nothing, or the shared
/// instruction program written after a medial `instead` or before a
/// closing one, possibly offered (`you may`). Returns the program, where
/// its body is written and whether the replacement is optional; for a
/// program body, the cursor is left where it begins.
fn recognize_draw_replacement_body(
    cursor: &mut OracleTokenCursor<'_>,
    player: ReplacedEventPlayer,
) -> MachineResult<(ReplacementProgramNode, DrawReplacementBody, bool)> {
    cursor.enter("replacement.program.optional");
    let optional = word_at(cursor, 0, "you") && word_at(cursor, 1, "may");
    if optional {
        cursor.consume_phrase(&["you", "may"])?;
        // `you may skip that draw instead`: the offered replacement only
        // skips the draw.
        if lemma_at(cursor, VerbLemma::Skip, VerbAgreement::Base) {
            cursor.enter("replacement.program.optional-skip");
            consume_lemma(cursor, VerbLemma::Skip, VerbAgreement::Base)?;
            cursor.consume_phrase(&["that", "draw", "instead", "."])?;
            return Ok((
                ReplacementProgramNode::SkipDraw,
                DrawReplacementBody::None,
                true,
            ));
        }
    }
    let (program, body) = recognize_mandatory_draw_replacement_body(cursor, player, optional)?;
    Ok((program, body, optional))
}

fn recognize_mandatory_draw_replacement_body(
    cursor: &mut OracleTokenCursor<'_>,
    player: ReplacedEventPlayer,
    optional: bool,
) -> MachineResult<(ReplacementProgramNode, DrawReplacementBody)> {
    if word_at(cursor, 0, "instead") {
        cursor.enter("replacement.program.instead");
        cursor.consume("instead")?;
        if skipped_draw_starts(cursor) {
            recognize_skipped_draw(cursor, player)?;
            cursor.enter("replacement.program.skip.connector");
            if cursor.peek() == Some(".") {
                cursor.consume(".")?;
                return Ok((ReplacementProgramNode::SkipDraw, DrawReplacementBody::None));
            }
            cursor.consume("and")?;
        }
        return Ok((
            ReplacementProgramNode::SkipDraw,
            DrawReplacementBody::Follows,
        ));
    }
    if !optional && skipped_draw_starts(cursor) {
        recognize_skipped_draw(cursor, player)?;
        cursor.enter("replacement.program.skip.instead");
        cursor.consume_phrase(&["instead", "."])?;
        return Ok((ReplacementProgramNode::SkipDraw, DrawReplacementBody::None));
    }
    // `draw N cards instead.`: the replaced draw becomes N draws, the
    // static draw-count replacement. An offered draw count is not one.
    if !optional {
        let mut count = cursor.clone();
        if let Ok(program) = recognize_draw_program(&mut count)
            && word_at(&count, 0, "instead")
            && count.peek_ahead(1) == Some(".")
        {
            *cursor = count;
            cursor.enter("replacement.event.instead");
            cursor.consume_phrase(&["instead", "."])?;
            return Ok((program, DrawReplacementBody::None));
        }
    }
    // `PROGRAM instead.`: the `instead` closing the first sentence marks
    // the whole program as performed in place of the draw.
    cursor.enter("replacement.program.postposed-instead");
    let instead = closing_instead_index(cursor).ok_or_else(|| {
        cursor.fail(
            "a replacing program closed by `instead`, `draw N cards instead` or `instead PROGRAM`",
        )
    })?;
    cursor.require(
        instead > cursor.position(),
        "at least one instruction before the closing `instead`",
    )?;
    Ok((
        ReplacementProgramNode::SkipDraw,
        DrawReplacementBody::PostposedInstead(instead),
    ))
}

/// `that mana becomes COLOR instead`: the unspent mana stays as one type.
fn recognize_mana_type_program(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ReplacementProgramNode> {
    cursor.enter("replacement.program.mana-type");
    cursor.consume_phrase(&["that", "mana", "becomes"])?;
    cursor.enter("replacement.program.mana-type.color");
    let symbol = match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
        Some("white") => "W",
        Some("blue") => "U",
        Some("black") => "B",
        Some("red") => "R",
        Some("green") => "G",
        Some("colorless") => "C",
        _ => return Err(cursor.fail("a color or `colorless` naming the retained mana type")),
    };
    let raw = cursor.peek().unwrap_or_default().to_owned();
    cursor.consume(&raw)?;
    Ok(ReplacementProgramNode::ManaBecomes { symbol })
}

/// The source itself as the subject: `this PERMANENT` or its name.
fn source_subject_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_at(cursor, 0, "this")
        || cursor
            .source_names()
            .iter()
            .any(|link| link.token_start == cursor.position())
}

/// Absolute index of the `instead` that closes the sentence at the cursor
/// (`sacrifice a Swamp instead.`), if that sentence ends with one.
fn closing_instead_index(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    let period = (0..)
        .take_while(|offset| cursor.peek_ahead(*offset).is_some())
        .find(|offset| cursor.peek_ahead(*offset) == Some("."))?;
    let instead = period.checked_sub(1)?;
    word_at(cursor, instead, "instead").then_some(cursor.position() + instead)
}

fn consume_negated_do(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    let negated = cursor
        .peek()
        .is_some_and(|raw| raw.replace('\u{2019}', "'").eq_ignore_ascii_case("don't"));
    cursor.require(negated, "`don't`")?;
    let raw = cursor.peek().unwrap_or_default().to_owned();
    cursor.consume(&raw)
}

/// `[you may] COST instead. If you do, put SOURCE onto the battlefield. If
/// you don't, put it into its owner's graveyard.` (CR 614.1c, 614.12): the
/// cost is the shared resolution cost; the two outcome sentences restate the
/// entry the payment allows and the destination it otherwise replaces.
fn recognize_entry_cost_program(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ReplacementProgramNode> {
    cursor.enter("replacement.program.entry-cost");
    let optional = word_at(cursor, 0, "you") && word_at(cursor, 1, "may");
    if optional {
        cursor.consume_phrase(&["you", "may"])?;
    }
    let instead = closing_instead_index(cursor)
        .ok_or_else(|| cursor.fail("a cost written before the `instead` closing its sentence"))?;
    cursor.enter("replacement.program.entry-cost.cost");
    let cost = cursor.bounded(instead, recognize_resolution_cost)?;
    cursor.enter("replacement.program.entry-cost.instead");
    cursor.consume_phrase(&["instead", "."])?;
    cursor.enter("replacement.program.entry-cost.paid");
    cursor.consume_phrase(&["if", "you", "do", ",", "put"])?;
    let names = cursor.source_names().to_vec();
    recognize_source_reference(cursor, &names, None)?;
    cursor.enter("replacement.program.entry-cost.paid.destination");
    cursor.consume_phrase(&["onto", "the", "battlefield", "."])?;
    cursor.enter("replacement.program.entry-cost.declined");
    cursor.consume_phrase(&["if", "you"])?;
    consume_negated_do(cursor)?;
    cursor.enter("replacement.program.entry-cost.declined.destination");
    cursor.consume_phrase(&[",", "put", "it", "into", "its"])?;
    let owner = cursor
        .peek()
        .is_some_and(|raw| raw.replace('\u{2019}', "'").eq_ignore_ascii_case("owner's"));
    cursor.require(
        owner,
        "`owner's` graveyard as the declined entry's destination",
    )?;
    let raw = cursor.peek().unwrap_or_default().to_owned();
    cursor.consume(&raw)?;
    cursor.consume_phrase(&["graveyard", "."])?;
    Ok(ReplacementProgramNode::EntryCost { cost, optional })
}

/// The context of a program performed instead of a replaced draw: the
/// event's player is `that player` (CR 614.1a: the replacement reads the
/// event it replaces).
fn draw_body_context() -> EffectRecognitionContext {
    let mut context = EffectRecognitionContext::default()
        .with_sentence_conditionals()
        .with_unless_frames();
    context.frame.event_player = true;
    context
}

/// The shared instruction program performed instead of a skipped draw, from
/// the cursor to `end` (exclusive). A postposed `instead` closing its first
/// sentence is not an instruction: the program is read over the tokens
/// without it, so its sentences keep one binding scope (`exile the top two
/// cards of your library instead. You may play those cards this turn.`).
fn recognize_draw_body(
    cursor: &mut OracleTokenCursor<'_>,
    end: usize,
    body: DrawReplacementBody,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<EffectProgramNode> {
    cursor.enter("replacement.program.body");
    let context = draw_body_context();
    let DrawReplacementBody::PostposedInstead(instead) = body else {
        return cursor.bounded(end, |cursor| {
            recognize_effect_program_with_context(cursor, name_links, name_failure, &context)
        });
    };
    cursor.require(
        cursor.position() < instead && instead < end,
        "a closing `instead` inside the replacing program",
    )?;
    let mut tokens = cursor.token_slice(0, instead).to_vec();
    tokens.extend_from_slice(cursor.token_slice(instead + 1, end));
    let mut view = cursor.with_tokens(&tokens);
    let program =
        recognize_effect_program_with_context(&mut view, name_links, name_failure, &context)?;
    view.enter("replacement.program.body.complete");
    view.finish()?;
    cursor.advance_to(end)?;
    Ok(program)
}

/// How the replacement is introduced: a printed or created `If`, or a
/// created `The next time` that applies once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReplacementIntroducer {
    If,
    NextTime,
}

fn recognize_event_replacement_until(
    cursor: &mut OracleTokenCursor<'_>,
    commit: &mut CommitPoint,
    end: usize,
    introducer: ReplacementIntroducer,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<EventReplacementNode> {
    cursor.enter("replacement.event.introducer");
    match introducer {
        ReplacementIntroducer::If => cursor.consume("if")?,
        ReplacementIntroducer::NextTime => cursor.consume_phrase(&["the", "next", "time"])?,
    }
    cursor.enter("replacement.event.subject");
    if introducer == ReplacementIntroducer::If && source_subject_starts(cursor) {
        let names = cursor.source_names().to_vec();
        recognize_source_reference(cursor, &names, name_failure)?;
        cursor.consume("would")?;
        cursor.enter("replacement.event.verb");
        consume_lemma(cursor, VerbLemma::Enter, VerbAgreement::Base)?;
        commit.commit();
        if word_at(cursor, 0, "the") {
            cursor.enter("replacement.event.entry.zone");
            cursor.consume_phrase(&["the", "battlefield"])?;
        }
        cursor.enter("replacement.event.separator");
        cursor.consume(",")?;
        let program = recognize_entry_cost_program(cursor)?;
        cursor.enter("replacement.event.complete");
        cursor.require(cursor.position() == end, "end of the replacement")?;
        return Ok(EventReplacementNode {
            event: ReplacedEventNode::SourceEntry,
            program,
            body: None,
            optional: false,
            next_time_only: false,
            condition: None,
        });
    }
    let player = recognize_event_player(cursor)?;
    cursor.consume("would")?;
    cursor.enter("replacement.event.verb");
    let event = if introducer == ReplacementIntroducer::If
        && player == ReplacedEventPlayer::Controller
        && word_at(cursor, 0, "begin")
        && word_at(cursor, 1, "your")
        && word_at(cursor, 2, "turn")
    {
        cursor.enter("replacement.event.turn-beginning");
        cursor.consume_phrase(&["begin", "your", "turn"])?;
        commit.commit();
        ReplacedEventNode::BeginTurn
    } else if introducer == ReplacementIntroducer::If
        && player == ReplacedEventPlayer::Controller
        && word_at(cursor, 0, "lose")
        && word_at(cursor, 1, "unspent")
        && word_at(cursor, 2, "mana")
    {
        consume_lemma(cursor, VerbLemma::Lose, VerbAgreement::Base)?;
        commit.commit();
        cursor.enter("replacement.event.unspent-mana");
        cursor.consume_phrase(&["unspent", "mana"])?;
        ReplacedEventNode::LoseUnspentMana {
            player: LocalPlayerReference::Controller,
        }
    } else if lemma_at(cursor, VerbLemma::Lose, VerbAgreement::Base)
        && word_at(cursor, 1, "the")
        && word_at(cursor, 2, "game")
    {
        // CR 104.3: losing the game is a player event (not life loss).
        consume_lemma(cursor, VerbLemma::Lose, VerbAgreement::Base)?;
        commit.commit();
        cursor.enter("replacement.event.game-loss");
        cursor.consume_phrase(&["the", "game"])?;
        ReplacedEventNode::LoseGame { player }
    } else {
        consume_lemma(cursor, VerbLemma::Draw, VerbAgreement::Base)?;
        commit.commit();
        recognize_draw_event(cursor, player)?
    };
    let next_time_only = introducer == ReplacementIntroducer::NextTime;
    if next_time_only {
        // The next such event this turn (CR 614.1a): the closing lifetime
        // is required; the replacement is used up by that one event.
        cursor.enter("replacement.event.next-time.lifetime");
        cursor.consume_phrase(&["this", "turn"])?;
    }
    // `while CONDITION`: the state the event must happen in, read by the
    // shared static condition grammar up to the clause's comma.
    let condition = if word_at(cursor, 0, "while") {
        cursor.enter("replacement.event.while");
        cursor.require(
            matches!(
                event,
                ReplacedEventNode::Draw { .. } | ReplacedEventNode::BeginTurn
            ) && !next_time_only,
            "a `while` condition on a static replaced draw or turn beginning",
        )?;
        cursor.consume("while")?;
        Some(recognize_static_condition(
            cursor,
            StaticConditionContext {
                source_subject: false,
                name_links,
                name_failure,
            },
        )?)
    } else {
        None
    };
    cursor.enter("replacement.event.separator");
    cursor.consume(",")?;
    let (program, body, optional) = match &event {
        ReplacedEventNode::Draw { .. } => recognize_draw_replacement_body(cursor, player)?,
        ReplacedEventNode::DrawOneOrMore { .. } => (
            recognize_draw_that_many_program(cursor, player)?,
            DrawReplacementBody::None,
            false,
        ),
        ReplacedEventNode::LoseUnspentMana { .. } => {
            let program = recognize_mana_type_program(cursor)?;
            cursor.enter("replacement.event.instead");
            cursor.consume_phrase(&["instead", "."])?;
            (program, DrawReplacementBody::None, false)
        }
        ReplacedEventNode::LoseGame { .. } => {
            let (body, optional) = recognize_performed_instead_body(cursor)?;
            (ReplacementProgramNode::PerformInstead, body, optional)
        }
        ReplacedEventNode::BeginTurn => {
            recognize_offered_turn_skip(cursor)?;
            (
                ReplacementProgramNode::PerformInstead,
                DrawReplacementBody::Follows,
                true,
            )
        }
        ReplacedEventNode::SourceEntry => unreachable!("the source entry returned above"),
    };
    let body = match body {
        DrawReplacementBody::None => None,
        body => Some(recognize_draw_body(
            cursor,
            end,
            body,
            name_links,
            name_failure,
        )?),
    };
    cursor.enter("replacement.event.complete");
    cursor.require(cursor.position() == end, "end of the replacement")?;
    Ok(EventReplacementNode {
        event,
        program,
        body,
        optional,
        next_time_only,
        condition,
    })
}

/// `you may skip that turn instead. If you do,`: the offered skip of the
/// replaced turn (CR 614.10); the cursor is left where the program that
/// follows the skip begins.
fn recognize_offered_turn_skip(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("replacement.program.skip-turn");
    cursor.consume_phrase(&["you", "may"])?;
    consume_lemma(cursor, VerbLemma::Skip, VerbAgreement::Base)?;
    cursor.consume_phrase(&["that", "turn", "instead", "."])?;
    cursor.enter("replacement.program.skip-turn.done");
    cursor.consume_phrase(&["if", "you", "do", ","])
}

/// `["you" "may"] "instead" PROGRAM` or `["you" "may"] PROGRAM "instead" "."
/// [PROGRAM]`: the shared instruction program performed in place of a
/// replaced player event that does not happen (CR 614.1a). Returns where
/// the program is written and whether the replacement is offered; the
/// cursor is left where the program begins.
fn recognize_performed_instead_body(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<(DrawReplacementBody, bool)> {
    cursor.enter("replacement.program.optional");
    let optional = word_at(cursor, 0, "you") && word_at(cursor, 1, "may");
    if optional {
        cursor.consume_phrase(&["you", "may"])?;
    }
    if word_at(cursor, 0, "instead") {
        cursor.enter("replacement.program.instead");
        cursor.consume("instead")?;
        return Ok((DrawReplacementBody::Follows, optional));
    }
    cursor.enter("replacement.program.postposed-instead");
    let instead = closing_instead_index(cursor)
        .ok_or_else(|| cursor.fail("a replacing program after `instead` or closed by `instead`"))?;
    cursor.require(
        instead > cursor.position(),
        "at least one instruction before the closing `instead`",
    )?;
    Ok((DrawReplacementBody::PostposedInstead(instead), optional))
}

/// Reads one complete event replacement ability; `NoMatch` before its
/// subject and event verb are read.
pub(in crate::oracle::canonical) fn try_recognize_event_replacement(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> ChildOutcome<EventReplacementNode> {
    let end = cursor.token_slice(0, usize::MAX).len();
    cursor.transaction(|cursor, commit| {
        recognize_event_replacement_until(
            cursor,
            commit,
            end,
            ReplacementIntroducer::If,
            name_links,
            name_failure,
        )
    })
}

#[cfg(test)]
#[path = "replacement_event_tests.rs"]
mod tests;

/// A replacement effect one sentence of a resolving program creates
/// (CR 611.2a, 614.1a): the shared departure frame, or a quantity
/// replacement after a preposed `Until end of turn,`.
#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) enum CreatedReplacementRuleNode {
    Departure(DepartureReplacementNode),
    Quantity {
        replacement: QuantityReplacementNode,
        lifetime: Option<CreatedRuleLifetime>,
    },
    /// A damage replacement or prevention through this turn
    /// (`damage_replacement.rs`).
    Damage(DamageReplacementNode),
    /// `Until end of turn, if a nontoken creature would enter and it wasn't
    /// cast, exile it instead.`: the shared uncast-entry replacement frame
    /// (`entry_replacement.rs`) created by a resolving program for its
    /// lifetime (CR 611.2a, 614.1c).
    UncastEntry {
        replacement: CreatedEntryReplacementNode,
        lifetime: Option<CreatedRuleLifetime>,
    },
    /// `Until end of turn, if a player taps a nonbasic land for mana, it
    /// produces colorless mana instead of any other type.`: the shared land
    /// mana replacement (`land_mana_replacement.rs`) for its lifetime
    /// (CR 611.2a, 106.8).
    LandMana {
        replacement: LandManaReplacementNode,
        lifetime: Option<CreatedRuleLifetime>,
    },
    /// `Until end of turn, if target player would draw a card, instead that
    /// player skips that draw and you draw a card.`: the shared replaced-draw
    /// frame created by a resolving program for its lifetime (CR 611.2a,
    /// 614.1a, 121.6).
    Draw {
        replacement: EventReplacementNode,
        lifetime: Option<CreatedRuleLifetime>,
    },
}

/// The typed parts of an entry replacement a program creates: the entering
/// object, its cast status and the replacing destination, all bound to the
/// one event object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct CreatedEntryReplacementNode {
    pub event: WouldEnterBattlefieldEventNode,
    pub condition: ObjectCastConditionNode,
    pub replacement: ZoneReplacementNode,
}

impl CreatedReplacementRuleNode {
    /// `dealt damage this way`: the replacement follows the objects an
    /// earlier damage action of the program dealt damage to.
    pub(in crate::oracle::canonical) fn follows_damaged_objects(&self) -> bool {
        matches!(
            self,
            Self::Departure(DepartureReplacementNode {
                subject: DepartureSubjectNode::Objects(objects),
                ..
            }) if objects.damaged_this_way
        )
    }
}

/// Lexical lookahead: a sentence that may open a created replacement.
pub(in crate::oracle::canonical) fn created_replacement_sentence_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    departure_replacement_starts(cursor)
        || created_damage_replacement_starts(cursor)
        || quantity_replacement_sentence_starts(cursor)
        || land_mana_replacement_starts_at(cursor, preposed_end_of_turn_width(cursor))
        || entry_replacement_sentence_starts(cursor)
        || draw_replacement_sentence_starts(cursor)
}

/// Whether `the next time` opens the sentence: a created replacement that
/// applies once (CR 614.1a).
fn next_time_introducer_at(cursor: &OracleTokenCursor<'_>) -> bool {
    word_at(cursor, 0, "the") && word_at(cursor, 1, "next") && word_at(cursor, 2, "time")
}

/// `[Until end of turn,] if PLAYER would draw|lose the game ...` or `the next
/// time PLAYER would draw|lose the game ...` before the sentence's first
/// comma: a replaced player event a program may create.
pub(in crate::oracle::canonical) fn draw_replacement_sentence_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let offset = if next_time_introducer_at(cursor) {
        2
    } else {
        let offset = preposed_end_of_turn_width(cursor);
        if !word_at(cursor, offset, "if") {
            return false;
        }
        offset
    };
    (offset + 1..)
        .take_while(|index| {
            cursor
                .peek_ahead(*index)
                .is_some_and(|raw| raw != "," && raw != ".")
        })
        .any(|index| {
            word_at(cursor, index, "would")
                && (word_at(cursor, index + 1, "draw")
                    || (word_at(cursor, index + 1, "lose")
                        && word_at(cursor, index + 2, "the")
                        && word_at(cursor, index + 3, "game")))
        })
}

/// `[Until end of turn,] if ... would enter ...` before the sentence's first
/// comma after `if`: an entry replacement a program may create.
fn entry_replacement_sentence_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let offset = preposed_end_of_turn_width(cursor);
    if !word_at(cursor, offset, "if") {
        return false;
    }
    (offset + 1..)
        .take_while(|index| {
            cursor
                .peek_ahead(*index)
                .is_some_and(|raw| raw != "," && raw != ".")
        })
        .any(|index| word_at(cursor, index, "would") && word_at(cursor, index + 1, "enter"))
}

/// `if a|an OBJECT would enter [the battlefield] and it wasn't cast, exile
/// it instead`: the shared entry-replacement children, each bound to the
/// event object. The event commits the frame.
fn recognize_created_entry_replacement(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<CreatedEntryReplacementNode> {
    cursor.enter("replacement.created-entry.envelope");
    cursor.consume("if")?;
    let event = super::entry_replacement::recognize_would_enter_battlefield_event(cursor)?;
    let condition =
        super::entry_replacement::recognize_object_not_cast_condition(cursor, event.binding)?;
    let replacement =
        super::entry_replacement::recognize_exile_instead_replacement(cursor, event.binding)?;
    cursor.enter("replacement.created-entry.terminator");
    cursor.consume(".")?;
    cursor.enter("replacement.created-entry.binding-validation");
    cursor.require(
        event.binding == condition.object && event.binding == replacement.object,
        "one event-object binding shared by condition and replacement",
    )?;
    Ok(CreatedEntryReplacementNode {
        event,
        condition,
        replacement,
    })
}

/// `[Until end of turn,] if ... would (be created|be put|create|put|mill) ...`
/// before the sentence's first comma after `if`.
fn quantity_replacement_sentence_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let offset = preposed_end_of_turn_width(cursor);
    if !word_at(cursor, offset, "if") {
        return false;
    }
    (offset + 1..)
        .take_while(|index| {
            cursor
                .peek_ahead(*index)
                .is_some_and(|raw| raw != "," && raw != ".")
        })
        .any(|index| {
            word_at(cursor, index, "would")
                && (word_at(cursor, index + 1, "create")
                    || word_at(cursor, index + 1, "put")
                    || word_at(cursor, index + 1, "mill")
                    || (word_at(cursor, index + 1, "be")
                        && (word_at(cursor, index + 2, "created")
                            || word_at(cursor, index + 2, "put"))))
        })
}

fn preposed_end_of_turn_width(cursor: &OracleTokenCursor<'_>) -> usize {
    super::embedded_delayed_trigger::preposed_lifetime_width(cursor).unwrap_or(0)
}

/// End (exclusive, absolute) of the sentence starting at the cursor.
fn sentence_end(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    (0..)
        .take_while(|offset| cursor.peek_ahead(*offset).is_some())
        .find(|offset| cursor.peek_ahead(*offset) == Some("."))
        .map(|offset| cursor.position() + offset + 1)
}

/// Reads one sentence creating a replacement, through its period; `NoMatch`
/// until the departure frame or the quantity event commits.
pub(in crate::oracle::canonical) fn try_recognize_created_replacement_sentence(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> ChildOutcome<CreatedReplacementRuleNode> {
    match try_recognize_departure_replacement(
        cursor,
        DepartureFrame::Sentence,
        name_links,
        name_failure,
    ) {
        ChildOutcome::Matched(node) => {
            return ChildOutcome::Matched(CreatedReplacementRuleNode::Departure(node));
        }
        ChildOutcome::Committed(failure) => return ChildOutcome::Committed(failure),
        ChildOutcome::NoMatch(_) => {}
    }
    let context = DamageReplacementContext {
        name_links,
        name_failure,
        attachment_word: None,
    };
    match try_recognize_created_damage_replacement(cursor, &context) {
        ChildOutcome::Matched(node) => {
            return ChildOutcome::Matched(CreatedReplacementRuleNode::Damage(node));
        }
        ChildOutcome::Committed(failure) => return ChildOutcome::Committed(failure),
        ChildOutcome::NoMatch(_) => {}
    }
    let checkpoint = cursor.checkpoint();
    if land_mana_replacement_starts_at(cursor, preposed_end_of_turn_width(cursor)) {
        cursor.enter("replacement.created-land-mana.lifetime");
        let lifetime = if preposed_end_of_turn_width(cursor) > 0 {
            match super::embedded_delayed_trigger::recognize_created_rule_lifetime(cursor)
                .and_then(|lifetime| cursor.consume(",").map(|_| lifetime))
            {
                Ok(lifetime) => Some(lifetime),
                Err(failure) => {
                    cursor.rollback(checkpoint);
                    return ChildOutcome::NoMatch(failure);
                }
            }
        } else {
            None
        };
        // `for mana, it produces` commits the frame.
        return match recognize_land_mana_replacement(cursor) {
            Ok(replacement) => ChildOutcome::Matched(CreatedReplacementRuleNode::LandMana {
                replacement,
                lifetime,
            }),
            Err(failure) => {
                cursor.rollback(checkpoint);
                ChildOutcome::Committed(failure)
            }
        };
    }
    if entry_replacement_sentence_starts(cursor) {
        cursor.enter("replacement.created-entry.lifetime");
        let lifetime = if preposed_end_of_turn_width(cursor) > 0 {
            match super::embedded_delayed_trigger::recognize_created_rule_lifetime(cursor)
                .and_then(|lifetime| cursor.consume(",").map(|_| lifetime))
            {
                Ok(lifetime) => Some(lifetime),
                Err(failure) => {
                    cursor.rollback(checkpoint);
                    return ChildOutcome::NoMatch(failure);
                }
            }
        } else {
            None
        };
        // The `would enter` event commits the frame: a failure below is
        // this replacement's own diagnostic.
        return match recognize_created_entry_replacement(cursor) {
            Ok(replacement) => ChildOutcome::Matched(CreatedReplacementRuleNode::UncastEntry {
                replacement,
                lifetime,
            }),
            Err(failure) => {
                cursor.rollback(checkpoint);
                ChildOutcome::Committed(failure)
            }
        };
    }
    if draw_replacement_sentence_starts(cursor) {
        cursor.enter("replacement.created-draw.lifetime");
        let lifetime = if preposed_end_of_turn_width(cursor) > 0 {
            match super::embedded_delayed_trigger::recognize_created_rule_lifetime(cursor)
                .and_then(|lifetime| cursor.consume(",").map(|_| lifetime))
            {
                Ok(lifetime) => Some(lifetime),
                Err(failure) => {
                    cursor.rollback(checkpoint);
                    return ChildOutcome::NoMatch(failure);
                }
            }
        } else {
            None
        };
        let Some(end) = sentence_end(cursor) else {
            let failure = cursor.fail("a sentence closed by a period");
            cursor.rollback(checkpoint);
            return ChildOutcome::NoMatch(failure);
        };
        let introducer = if next_time_introducer_at(cursor) {
            ReplacementIntroducer::NextTime
        } else {
            ReplacementIntroducer::If
        };
        // The `would draw` event commits the frame: a failure below is this
        // replacement's own diagnostic.
        let outcome = cursor.transaction(|cursor, commit| {
            recognize_event_replacement_until(
                cursor,
                commit,
                end,
                introducer,
                name_links,
                name_failure,
            )
        });
        return match outcome {
            ChildOutcome::Matched(replacement) => {
                // `the next time ... this turn`: the closing lifetime the
                // event read; a preposed one is not written with it.
                let lifetime = if replacement.next_time_only {
                    lifetime.or(Some(CreatedRuleLifetime::ThisTurn))
                } else {
                    lifetime
                };
                ChildOutcome::Matched(CreatedReplacementRuleNode::Draw {
                    replacement,
                    lifetime,
                })
            }
            ChildOutcome::Committed(failure) => {
                cursor.rollback(checkpoint);
                ChildOutcome::Committed(failure)
            }
            ChildOutcome::NoMatch(failure) => {
                cursor.rollback(checkpoint);
                ChildOutcome::NoMatch(failure)
            }
        };
    }
    cursor.enter("replacement.created-quantity.lifetime");
    let lifetime = if preposed_end_of_turn_width(cursor) > 0 {
        let lifetime = super::embedded_delayed_trigger::recognize_created_rule_lifetime(cursor)
            .and_then(|lifetime| cursor.consume(",").map(|_| lifetime));
        match lifetime {
            Ok(lifetime) => Some(lifetime),
            Err(failure) => {
                cursor.rollback(checkpoint);
                return ChildOutcome::NoMatch(failure);
            }
        }
    } else {
        None
    };
    let Some(end) = sentence_end(cursor) else {
        let failure = cursor.fail("a sentence closed by a period");
        cursor.rollback(checkpoint);
        return ChildOutcome::NoMatch(failure);
    };
    let mut claimed = true;
    let result = cursor.bounded(end, |cursor| {
        match try_recognize_quantity_replacement(cursor) {
            QuantityReplacementRecognition::Parsed(node) => Ok(node),
            QuantityReplacementRecognition::Failed(failure) => Err(failure),
            QuantityReplacementRecognition::NotClaimed => {
                claimed = false;
                Err(cursor.fail("a quantity replacement event"))
            }
        }
    });
    match result {
        Ok(replacement) => ChildOutcome::Matched(CreatedReplacementRuleNode::Quantity {
            replacement,
            lifetime,
        }),
        Err(failure) => {
            cursor.rollback(checkpoint);
            if claimed {
                ChildOutcome::Committed(failure)
            } else {
                ChildOutcome::NoMatch(failure)
            }
        }
    }
}
