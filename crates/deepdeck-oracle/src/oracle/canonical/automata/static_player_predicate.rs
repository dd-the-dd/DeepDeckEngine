//! Player subjects and player predicates of the static frame (CR 604.1,
//! 611.3): the continuous effects a static ability applies to players.
//!
//! ```text
//! PlayerSubject := "you" | PlayerSet | ATTACHED NOUN "'s" "controller"
//! PossessiveSubject := ("your" | PlayerSet "'s") -- `each opponent's`
//!                    | "the" "chosen" "player's" -- stored as the source entered
//! PlayerSet     := shared player population (`players`, `each player`,
//!                  `your opponents`, `each opponent`, `each of your opponents`)
//! Predicate     := HAVE PLAYER-KEYWORD-LIST
//!                | PROHIBITION Action ("or" Action)*
//!                | PLAY "with" POSSESSIVE ("hand" | "hands") "revealed"
//!                | PLAY "with" "the" "top" "card" "of" POSSESSIVE
//!                  ("library" | "libraries") "revealed"
//!                | "may play an additional land on each of" POSSESSIVE "turns"
//!                | SKIP POSSESSIVE ("draw" | "untap") ("step" | "steps")
//! Possessed     := "maximum hand size is" (N | ("increased" | "reduced") "by" N)
//! Action        := "gain life" | "lose the game" | "win the game"
//!                | "play lands" | "draw cards"
//!                | "cast" SPELL-COLLECTION [CastWindow]
//!                | "cast more than" N SPELL-COLLECTION "each turn"
//!                | "activate abilities" ["of" OBJECT-COLLECTION]
//!                | "draw more than" N ("card" | "cards") "each turn"
//!                | "untap more than" N OBJECT-COLLECTION "during" POSSESSIVE
//!                  "untap" ("step" | "steps")
//! CastWindow    := "during combat" | "during your turn"
//! ```
//!
//! The subject is the shared player population, read once; every predicate
//! of the list applies to that population. Each action is an independent
//! typed child under one prohibition word: `can't gain life or pay life`
//! reads both actions or fails on the second, it never drops one. Spell and
//! object qualifiers are the shared object-collection grammar.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    NumericAtom, ObjectQueryNode, PlayerSetReferenceNode, SpellCastQueryNode,
    recognize_numeric_atom, recognize_object_collection, recognize_player_set_reference,
    recognize_spell_cast_collection,
};

/// The players a static player predicate applies to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum StaticPlayerSubjectNode {
    /// `you`: the ability's controller.
    You,
    /// A shared player population.
    Players(PlayerSetReferenceNode),
    /// `enchanted creature's controller` (CR 303.4, 301.5): the controller of
    /// the permanent the source is attached to.
    AttachedPermanentController,
    /// `the chosen player`: the player the source stored as it entered (CR
    /// 614.12).
    StoredPlayer,
}

/// Grammatical number of a player subject, for verb agreement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PlayerSubjectNumber {
    /// `you` and plural populations take the base form (`you have`).
    Base,
    /// `each opponent`, `each player`, `enchanted creature's controller`.
    ThirdPersonSingular,
}

/// A read player subject with the number its verbs agree with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct StaticPlayerSubjectReading {
    pub subject: StaticPlayerSubjectNode,
    pub number: PlayerSubjectNumber,
    /// The subject was possessive (`your`, `each opponent's`): a possessed
    /// player characteristic follows.
    pub possessive: bool,
}

/// A keyword a player can have (CR 702.11d hexproof, 702.18d shroud).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum PlayerKeywordNode {
    Hexproof,
    Shroud,
}

/// When a spell-casting prohibition applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CastWindowNode {
    /// `during combat` (CR 506.1).
    Combat,
    /// `during your turn`: the ability controller's turn.
    ControllerTurn,
}

/// One player action a static prohibition forbids.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ProhibitedPlayerActionNode {
    /// CR 119.8.
    GainLife,
    /// CR 104.3.
    LoseGame,
    /// CR 104.2: `win the game`.
    WinGame,
    /// CR 121.1: `draw cards`, every draw of the player.
    DrawCards,
    /// CR 305.1.
    PlayLands,
    /// `play lands|land cards from graveyards` (CR 305.1, 400.1): only a
    /// land played from that zone is prohibited.
    PlayLandsFrom(super::CardZoneName),
    /// CR 701.23: `search libraries` (any library).
    SearchLibraries,
    /// `pay life to cast spells or [to] activate abilities [that aren't mana
    /// abilities]` (CR 118.3, 119.4).
    PayLifeForSpellsAndAbilities { mana_abilities: bool },
    /// `cast SPELLS [during …]`; a bare `spells` has no qualifier.
    CastSpells {
        spells: SpellCastQueryNode,
        window: Option<CastWindowNode>,
    },
    /// `cast more than N SPELLS each turn`.
    CastMoreThan {
        maximum: i64,
        spells: SpellCastQueryNode,
    },
    /// `activate abilities [of OBJECTS]` (CR 602): activated abilities that
    /// aren't mana abilities unless the text says otherwise.
    ActivateAbilities { sources: Option<ObjectQueryNode> },
    /// `draw more than N cards each turn` (CR 121.2).
    DrawMoreThan { maximum: i64 },
    /// `untap more than N OBJECTS during POSSESSIVE untap step` (CR 502.3).
    UntapMoreThan {
        maximum: i64,
        objects: ObjectQueryNode,
    },
    /// `attack with OBJECTS` / `block with OBJECTS` (CR 508.1a, 509.1a): the
    /// players can't declare those objects, which they control, as
    /// attackers or blockers.
    CombatWith {
        block: bool,
        objects: ObjectQueryNode,
    },
}

/// A change to a player's maximum hand size (CR 402.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum HandSizeChangeNode {
    Set(i64),
    /// A signed adjustment: `increased by N` (+N) or `reduced by N` (-N).
    Adjust(i64),
}

/// One continuous predicate of a player subject.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum StaticPlayerPredicateNode {
    HasKeywords(Vec<PlayerKeywordNode>),
    Prohibited(Vec<ProhibitedPlayerActionNode>),
    /// `play with their hands revealed` (CR 402.3 exception).
    PlayWithHandsRevealed,
    /// `play with the top card of their libraries revealed` (CR 401.2
    /// exception): each player's own top card is public.
    PlayWithLibraryTopRevealed,
    MaximumHandSize(HandSizeChangeNode),
    /// `may play an additional land on each of their turns` (CR 305.2).
    AdditionalLandPlay {
        count: i64,
    },
    /// `skip your draw step` (CR 500.11).
    SkipDrawStep,
    /// `skip your untap step` (CR 500.11, 502).
    SkipUntapStep,
    /// CR 503: the affected players' upkeep steps don't happen (CR 500.11).
    SkipUpkeepStep,
    /// CR 704.5a: the affected players don't lose for 0 or less life.
    NoLifeTotalLoss,
    /// `don't lose unspent [COLOR] mana as steps and phases end` (CR 500.4,
    /// 106.4): the affected players' pools keep the mana of these symbols
    /// (`W`, `U`, `B`, `R`, `G`, `C`) as each step and phase ends.
    RetainUnspentMana {
        symbols: Vec<&'static str>,
    },
    /// `can cast spells only TIMING`: every spell the affected players cast
    /// keeps to one timing window (CR 101.2: a restriction on casting).
    CastOnly(CastTimingNode),
}

/// The window a `can cast spells only ...` restriction keeps casting to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum CastTimingNode {
    /// `any time they could cast a sorcery` (CR 307.1): during a main phase
    /// of the player's own turn while the stack is empty.
    SorceryTiming,
    /// `during their own turns`, `during your turn` (CR 500): during a turn
    /// of the casting player.
    OwnTurns,
}

fn word_is(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor.peek_ahead(offset).is_some_and(|raw| {
        raw.replace('\u{2019}', "'")
            .eq_ignore_ascii_case(&expected.replace('\u{2019}', "'"))
    })
}

fn consume_current(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    let raw = cursor
        .peek()
        .ok_or_else(|| cursor.fail("a token"))?
        .to_string();
    cursor.consume(&raw)
}

/// `can't` / `cannot` at `offset`.
pub(in crate::oracle::canonical) fn player_prohibition_word_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> bool {
    word_is(cursor, offset, "can't") || word_is(cursor, offset, "cannot")
}

/// A player subject at the cursor and its token width, without consuming.
/// `you control` belongs to the control-change frame, `you may` to the
/// optional permission frame; neither is a player-predicate subject here.
pub(in crate::oracle::canonical) fn static_player_subject_width(
    cursor: &OracleTokenCursor<'_>,
) -> Option<(StaticPlayerSubjectNode, usize)> {
    if word_is(cursor, 0, "you") {
        return Some((StaticPlayerSubjectNode::You, 1));
    }
    if word_is(cursor, 0, "each")
        && word_is(cursor, 1, "of")
        && word_is(cursor, 2, "your")
        && word_is(cursor, 3, "opponents")
    {
        return Some((
            StaticPlayerSubjectNode::Players(PlayerSetReferenceNode::OpponentsOfAbilityController),
            4,
        ));
    }
    if (word_is(cursor, 0, "enchanted") || word_is(cursor, 0, "equipped"))
        && cursor.peek_ahead(1).is_some_and(|raw| {
            let raw = raw.replace('\u{2019}', "'").to_ascii_lowercase();
            raw == "creature's" || raw == "permanent's"
        })
        && word_is(cursor, 2, "controller")
    {
        return Some((StaticPlayerSubjectNode::AttachedPermanentController, 3));
    }
    let mut trial = cursor.clone();
    let players = recognize_player_set_reference(&mut trial).ok()?;
    Some((
        StaticPlayerSubjectNode::Players(players),
        trial.position() - cursor.position(),
    ))
}

/// A possessive player subject (`your`, `each opponent's`, `each player's`)
/// followed by a possessed player characteristic this frame reads.
pub(in crate::oracle::canonical) fn static_player_possessive_width(
    cursor: &OracleTokenCursor<'_>,
) -> Option<(StaticPlayerSubjectNode, usize)> {
    static_player_possessive_before(cursor, |offset| {
        word_is(cursor, offset, "maximum")
            && word_is(cursor, offset + 1, "hand")
            && word_is(cursor, offset + 2, "size")
    })
}

/// A possessive player subject (`your`, `each opponent's`, `each
/// player's`) before the possessed player characteristic `possessed_at`
/// recognizes at a token offset (`maximum hand size`, `life total`): the
/// one possessive reader of static player characteristics. Returns the
/// subject and the width of the possessive.
pub(in crate::oracle::canonical) fn static_player_possessive_before(
    cursor: &OracleTokenCursor<'_>,
    possessed_at: impl Fn(usize) -> bool,
) -> Option<(StaticPlayerSubjectNode, usize)> {
    if word_is(cursor, 0, "your") && possessed_at(1) {
        return Some((StaticPlayerSubjectNode::You, 1));
    }
    if super::chosen_player_starts(cursor, true) && possessed_at(3) {
        return Some((StaticPlayerSubjectNode::StoredPlayer, 3));
    }
    if word_is(cursor, 0, "each") && possessed_at(2) {
        let population = match cursor
            .peek_ahead(1)
            .map(|raw| raw.replace('\u{2019}', "'").to_ascii_lowercase())
            .as_deref()
        {
            Some("opponent's") => PlayerSetReferenceNode::OpponentsOfAbilityController,
            Some("player's") => PlayerSetReferenceNode::EachPlayer,
            _ => return None,
        };
        return Some((StaticPlayerSubjectNode::Players(population), 2));
    }
    None
}

/// Whether a player predicate this frame owns starts at the cursor: the
/// commit point of the player subject. Other verbs after a player subject
/// (`you may`, `you control`, `each player sacrifices`) stay with their
/// readers.
pub(in crate::oracle::canonical) fn static_player_predicate_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    (word_is(cursor, 0, "have") || word_is(cursor, 0, "has"))
        || player_prohibition_word_at(cursor, 0)
        || cast_only_starts(cursor)
        || ((word_is(cursor, 0, "play") || word_is(cursor, 0, "plays"))
            && word_is(cursor, 1, "with")
            && (((word_is(cursor, 2, "their") || word_is(cursor, 2, "your"))
                && (word_is(cursor, 3, "hand") || word_is(cursor, 3, "hands")))
                || (word_is(cursor, 2, "the")
                    && word_is(cursor, 3, "top")
                    && word_is(cursor, 4, "card"))))
        || (word_is(cursor, 0, "may")
            && word_is(cursor, 1, "play")
            && word_is(cursor, 3, "additional")
            && word_is(cursor, 4, "land"))
        || ((word_is(cursor, 0, "skip") || word_is(cursor, 0, "skips"))
            && (word_is(cursor, 2, "draw")
                || word_is(cursor, 2, "untap")
                || word_is(cursor, 2, "upkeep")))
        // `don't lose the game`, `don't lose unspent [COLOR] mana`.
        || ((word_is(cursor, 0, "don't") || word_is(cursor, 0, "doesn't"))
            && word_is(cursor, 1, "lose")
            && ((word_is(cursor, 2, "the") && word_is(cursor, 3, "game"))
                || word_is(cursor, 2, "unspent")))
        || word_is(cursor, 0, "maximum")
}

/// Reads the player subject at the cursor: a possessive subject, `you`,
/// an attached permanent's controller, `each of your opponents`, or the
/// shared player population.
pub(in crate::oracle::canonical) fn recognize_static_player_subject(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<StaticPlayerSubjectReading> {
    cursor.enter("static.player.subject");
    let number = if word_is(cursor, 0, "each")
        || super::chosen_player_starts(cursor, true)
        || word_is(cursor, 0, "enchanted")
        || word_is(cursor, 0, "equipped")
    {
        PlayerSubjectNumber::ThirdPersonSingular
    } else {
        PlayerSubjectNumber::Base
    };
    if let Some((subject, width)) = static_player_possessive_width(cursor) {
        // The possessive token (`your`, `opponent's`) is the subject.
        for _ in 0..width {
            consume_current(cursor)?;
        }
        return Ok(StaticPlayerSubjectReading {
            subject,
            number,
            possessive: true,
        });
    }
    let subject = match static_player_subject_width(cursor) {
        // The shared population reader owns its own forms and states.
        Some((StaticPlayerSubjectNode::Players(_), _)) if !word_is(cursor, 1, "of") => {
            StaticPlayerSubjectNode::Players(recognize_player_set_reference(cursor)?)
        }
        Some((subject, width)) => {
            for _ in 0..width {
                consume_current(cursor)?;
            }
            subject
        }
        None => {
            return Err(cursor.fail(
                "a player subject: `you`, a player population, or an attached permanent's controller",
            ));
        }
    };
    Ok(StaticPlayerSubjectReading {
        subject,
        number,
        possessive: false,
    })
}

fn consume_agreeing_verb(
    cursor: &mut OracleTokenCursor<'_>,
    number: PlayerSubjectNumber,
    base: &str,
    third_person: &str,
) -> MachineResult<()> {
    let expected = match number {
        PlayerSubjectNumber::Base => base,
        PlayerSubjectNumber::ThirdPersonSingular => third_person,
    };
    cursor.require(
        word_is(cursor, 0, expected),
        "a player-predicate verb agreeing in number with its player subject",
    )?;
    consume_current(cursor)
}

fn consume_possessive(
    cursor: &mut OracleTokenCursor<'_>,
    subject: StaticPlayerSubjectNode,
) -> MachineResult<()> {
    let expected = match subject {
        StaticPlayerSubjectNode::You => "your",
        _ => "their",
    };
    cursor.require(
        word_is(cursor, 0, expected),
        "the possessive agreeing with the player subject (`your` or `their`)",
    )?;
    consume_current(cursor)
}

fn recognize_positive_literal(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<i64> {
    match recognize_numeric_atom(cursor)? {
        NumericAtom::Integer(value) if value > 0 => Ok(value),
        _ => Err(cursor.fail("a positive literal quantity")),
    }
}

/// Reads one player predicate. After a possessive subject (`your maximum
/// hand size`) only a possessed characteristic can follow.
pub(in crate::oracle::canonical) fn recognize_static_player_predicate(
    cursor: &mut OracleTokenCursor<'_>,
    reading: StaticPlayerSubjectReading,
) -> MachineResult<StaticPlayerPredicateNode> {
    let StaticPlayerSubjectReading {
        subject,
        number,
        possessive,
    } = reading;
    if possessive {
        cursor.enter("static.player.hand-size");
        cursor.consume_phrase(&["maximum", "hand", "size", "is"])?;
        if word_is(cursor, 0, "increased") || word_is(cursor, 0, "reduced") {
            let increase = word_is(cursor, 0, "increased");
            consume_current(cursor)?;
            cursor.consume("by")?;
            let amount = recognize_positive_literal(cursor)?;
            return Ok(StaticPlayerPredicateNode::MaximumHandSize(
                HandSizeChangeNode::Adjust(if increase { amount } else { -amount }),
            ));
        }
        let value = match recognize_numeric_atom(cursor)? {
            NumericAtom::Integer(value) if value >= 0 => value,
            _ => return Err(cursor.fail("a fixed nonnegative maximum hand size")),
        };
        return Ok(StaticPlayerPredicateNode::MaximumHandSize(
            HandSizeChangeNode::Set(value),
        ));
    }
    cursor.enter("static.player.predicate");
    if cast_only_starts(cursor) {
        return recognize_cast_timing_restriction(cursor, subject)
            .map(StaticPlayerPredicateNode::CastOnly);
    }
    if word_is(cursor, 0, "have") || word_is(cursor, 0, "has") {
        consume_agreeing_verb(cursor, number, "have", "has")?;
        return recognize_player_keyword_list(cursor);
    }
    if player_prohibition_word_at(cursor, 0) {
        consume_current(cursor)?;
        return recognize_prohibited_player_actions(cursor, subject)
            .map(StaticPlayerPredicateNode::Prohibited);
    }
    if word_is(cursor, 0, "play") || word_is(cursor, 0, "plays") {
        cursor.enter("static.player.revealed-hands");
        consume_agreeing_verb(cursor, number, "play", "plays")?;
        cursor.consume("with")?;
        if word_is(cursor, 0, "the") {
            // CR 401.2: the top card of each affected player's own library.
            cursor.enter("static.player.revealed-library-top");
            cursor.consume_phrase(&["the", "top", "card", "of"])?;
            consume_possessive(cursor, subject)?;
            cursor.require(
                word_is(cursor, 0, "library") || word_is(cursor, 0, "libraries"),
                "`library` or `libraries`",
            )?;
            consume_current(cursor)?;
            cursor.consume("revealed")?;
            return Ok(StaticPlayerPredicateNode::PlayWithLibraryTopRevealed);
        }
        consume_possessive(cursor, subject)?;
        cursor.require(
            word_is(cursor, 0, "hand") || word_is(cursor, 0, "hands"),
            "`hand` or `hands`",
        )?;
        consume_current(cursor)?;
        cursor.consume("revealed")?;
        return Ok(StaticPlayerPredicateNode::PlayWithHandsRevealed);
    }
    if word_is(cursor, 0, "may") {
        cursor.enter("static.player.additional-land");
        cursor.consume_phrase(&["may", "play"])?;
        let count = recognize_positive_literal(cursor)?;
        cursor.consume("additional")?;
        cursor.consume(if count == 1 { "land" } else { "lands" })?;
        cursor.consume_phrase(&["on", "each", "of"])?;
        consume_possessive(cursor, subject)?;
        cursor.consume("turns")?;
        return Ok(StaticPlayerPredicateNode::AdditionalLandPlay { count });
    }
    if word_is(cursor, 0, "skip") || word_is(cursor, 0, "skips") {
        cursor.enter("static.player.skip-step");
        consume_agreeing_verb(cursor, number, "skip", "skips")?;
        consume_possessive(cursor, subject)?;
        let skipped = if word_is(cursor, 0, "untap") {
            StaticPlayerPredicateNode::SkipUntapStep
        } else if word_is(cursor, 0, "upkeep") {
            StaticPlayerPredicateNode::SkipUpkeepStep
        } else {
            cursor.require(word_is(cursor, 0, "draw"), "a draw, untap or upkeep step")?;
            StaticPlayerPredicateNode::SkipDrawStep
        };
        consume_current(cursor)?;
        cursor.require(
            word_is(cursor, 0, "step") || word_is(cursor, 0, "steps"),
            "`step` or `steps`",
        )?;
        consume_current(cursor)?;
        return Ok(skipped);
    }
    if word_is(cursor, 0, "don't") || word_is(cursor, 0, "doesn't") {
        // CR 704.5a: one loss condition is waived; every other one applies.
        consume_agreeing_verb(cursor, number, "don't", "doesn't")?;
        if word_is(cursor, 1, "unspent") {
            return recognize_retained_unspent_mana(cursor);
        }
        cursor.enter("static.player.waived-loss");
        cursor.consume_phrase(&["lose", "the", "game", "for", "having"])?;
        cursor.enter("static.player.waived-loss.condition");
        let is_zero = matches!(recognize_numeric_atom(cursor)?, NumericAtom::Integer(0));
        cursor.require(is_zero, "the life-total loss condition `0 or less life`")?;
        cursor.consume_phrase(&["or", "less", "life"])?;
        return Ok(StaticPlayerPredicateNode::NoLifeTotalLoss);
    }
    Err(cursor.fail(
        "a player predicate: `have` a keyword, `can't` an action, `play with hands` or `the top card` `revealed`, an additional land play, a skipped draw, untap or upkeep step, or `don't lose the game for having 0 or less life`",
    ))
}

/// `lose unspent [COLOR] mana as steps and phases end`, after the negated
/// auxiliary (CR 500.4, 106.4). Without a color every type of mana is kept,
/// colorless included; a color keeps only its own symbol.
fn recognize_retained_unspent_mana(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<StaticPlayerPredicateNode> {
    cursor.enter("static.player.retained-mana");
    cursor.consume_phrase(&["lose", "unspent"])?;
    let symbols = match cursor
        .peek()
        .and_then(crate::oracle::characteristic_vocabulary::lookup_card_color)
    {
        Some(color) => {
            consume_current(cursor)?;
            vec![color.ir_symbol()]
        }
        None => vec!["W", "U", "B", "R", "G", "C"],
    };
    cursor.enter("static.player.retained-mana.timing");
    cursor.consume_phrase(&["mana", "as", "steps", "and", "phases", "end"])?;
    Ok(StaticPlayerPredicateNode::RetainUnspentMana { symbols })
}

/// `can cast spells only`. Lexical lookahead only.
fn cast_only_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_is(cursor, 0, "can")
        && word_is(cursor, 1, "cast")
        && word_is(cursor, 2, "spells")
        && word_is(cursor, 3, "only")
}

/// `can cast spells only (any time PRONOUN could cast a sorcery | during
/// POSSESSIVE own turns | during your turn)`. The pronoun and the possessive
/// restate the player subject (`they`/`their` for a population, `you`/`your`
/// for you); any other window is not read and fails at its first word.
fn recognize_cast_timing_restriction(
    cursor: &mut OracleTokenCursor<'_>,
    subject: StaticPlayerSubjectNode,
) -> MachineResult<CastTimingNode> {
    cursor.enter("static.player.cast-timing");
    cursor.consume_phrase(&["can", "cast", "spells", "only"])?;
    let you = subject == StaticPlayerSubjectNode::You;
    if word_is(cursor, 0, "any") {
        // CR 307.1: the timing of a sorcery.
        cursor.enter("static.player.cast-timing.sorcery");
        cursor.consume_phrase(&["any", "time"])?;
        cursor.consume(if you { "you" } else { "they" })?;
        cursor.consume_phrase(&["could", "cast", "a", "sorcery"])?;
        return Ok(CastTimingNode::SorceryTiming);
    }
    cursor.enter("static.player.cast-timing.own-turns");
    cursor.consume("during")?;
    consume_possessive(cursor, subject)?;
    if word_is(cursor, 0, "own") {
        cursor.consume("own")?;
    }
    cursor.require(
        word_is(cursor, 0, "turn") || word_is(cursor, 0, "turns"),
        "`turn` or `turns` of the casting player",
    )?;
    consume_current(cursor)?;
    Ok(CastTimingNode::OwnTurns)
}

/// `hexproof`, `shroud`, `hexproof and shroud`.
fn recognize_player_keyword_list(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<StaticPlayerPredicateNode> {
    cursor.enter("static.player.keywords");
    let mut keywords = Vec::new();
    loop {
        let keyword = if word_is(cursor, 0, "hexproof") {
            PlayerKeywordNode::Hexproof
        } else if word_is(cursor, 0, "shroud") {
            PlayerKeywordNode::Shroud
        } else {
            return Err(cursor.fail(
                "a keyword a player can have that the engine applies to players (hexproof or shroud)",
            ));
        };
        consume_current(cursor)?;
        keywords.push(keyword);
        if word_is(cursor, 0, "and")
            && (word_is(cursor, 1, "hexproof") || word_is(cursor, 1, "shroud"))
        {
            cursor.consume("and")?;
            continue;
        }
        return Ok(StaticPlayerPredicateNode::HasKeywords(keywords));
    }
}

/// `A [, B] or C` after `can't`: the coordinated prohibited actions of one
/// player subject. Each coordinated action is read by the same child and must
/// be supported; an unread action is never dropped. The static frame and a
/// resolving effect's player prohibition share this reader.
pub(in crate::oracle::canonical) fn recognize_prohibited_player_actions(
    cursor: &mut OracleTokenCursor<'_>,
    subject: StaticPlayerSubjectNode,
) -> MachineResult<Vec<ProhibitedPlayerActionNode>> {
    let mut actions = vec![recognize_prohibited_player_action(cursor, subject)?];
    while word_is(cursor, 0, "or") || (word_is(cursor, 0, ",") && word_is(cursor, 1, "or")) {
        cursor.enter("static.player.prohibition.connector");
        if word_is(cursor, 0, ",") {
            consume_current(cursor)?;
        }
        cursor.consume("or")?;
        actions.push(recognize_prohibited_player_action(cursor, subject)?);
    }
    Ok(actions)
}

fn recognize_prohibited_player_action(
    cursor: &mut OracleTokenCursor<'_>,
    subject: StaticPlayerSubjectNode,
) -> MachineResult<ProhibitedPlayerActionNode> {
    cursor.enter("static.player.prohibition.action");
    if word_is(cursor, 0, "gain") && word_is(cursor, 1, "life") {
        cursor.consume_phrase(&["gain", "life"])?;
        return Ok(ProhibitedPlayerActionNode::GainLife);
    }
    if word_is(cursor, 0, "lose") && word_is(cursor, 1, "the") && word_is(cursor, 2, "game") {
        cursor.consume_phrase(&["lose", "the", "game"])?;
        return Ok(ProhibitedPlayerActionNode::LoseGame);
    }
    if word_is(cursor, 0, "win") && word_is(cursor, 1, "the") && word_is(cursor, 2, "game") {
        cursor.consume_phrase(&["win", "the", "game"])?;
        return Ok(ProhibitedPlayerActionNode::WinGame);
    }
    // `draw cards`: every draw; `draw more than N cards` is the quota.
    if word_is(cursor, 0, "draw") && word_is(cursor, 1, "cards") {
        cursor.consume_phrase(&["draw", "cards"])?;
        return Ok(ProhibitedPlayerActionNode::DrawCards);
    }
    if word_is(cursor, 0, "search") {
        // The searched zone is stated: a bare `search` has no object.
        cursor.enter("static.player.prohibition.search");
        cursor.consume("search")?;
        cursor.require(
            word_is(cursor, 0, "libraries"),
            "the searched zone of a search prohibition (`libraries`)",
        )?;
        consume_current(cursor)?;
        return Ok(ProhibitedPlayerActionNode::SearchLibraries);
    }
    if word_is(cursor, 0, "pay") && word_is(cursor, 1, "life") {
        cursor.enter("static.player.prohibition.pay-life");
        cursor.consume_phrase(&["pay", "life", "to", "cast", "spells", "or"])?;
        if word_is(cursor, 0, "to") {
            cursor.consume("to")?;
        }
        cursor.consume_phrase(&["activate", "abilities"])?;
        let mana_abilities = !word_is(cursor, 0, "that");
        if !mana_abilities {
            cursor.consume_phrase(&["that", "aren't", "mana", "abilities"])?;
        }
        return Ok(ProhibitedPlayerActionNode::PayLifeForSpellsAndAbilities { mana_abilities });
    }
    let land_cards = word_is(cursor, 1, "land") && word_is(cursor, 2, "cards");
    if word_is(cursor, 0, "play") && (word_is(cursor, 1, "lands") || land_cards) {
        cursor.consume("play")?;
        if land_cards {
            cursor.consume_phrase(&["land", "cards"])?;
        } else {
            cursor.consume("lands")?;
        }
        if word_is(cursor, 0, "from") {
            // CR 400.1: the zone the land would be played from.
            cursor.enter("static.player.prohibition.play-lands.zone");
            cursor.consume("from")?;
            cursor.require(
                word_is(cursor, 0, "graveyards"),
                "the zone lands are played from (`graveyards`)",
            )?;
            consume_current(cursor)?;
            return Ok(ProhibitedPlayerActionNode::PlayLandsFrom(
                super::CardZoneName::Graveyard,
            ));
        }
        return Ok(ProhibitedPlayerActionNode::PlayLands);
    }
    if word_is(cursor, 0, "cast") {
        cursor.consume("cast")?;
        if word_is(cursor, 0, "more") && word_is(cursor, 1, "than") {
            cursor.enter("static.player.prohibition.cast-quota");
            cursor.consume_phrase(&["more", "than"])?;
            let maximum = recognize_positive_literal(cursor)?;
            let spells = recognize_spell_cast_collection(cursor)?;
            cursor.require(
                spells.caster.is_none(),
                "an unqualified spell collection; the prohibited players are its casters",
            )?;
            cursor.enter("static.player.prohibition.cast-quota.period");
            cursor.consume_phrase(&["each", "turn"])?;
            return Ok(ProhibitedPlayerActionNode::CastMoreThan { maximum, spells });
        }
        cursor.enter("static.player.prohibition.cast-spells");
        // `that player` inside the spell collection of a population
        // (`Each opponent can't cast ... the number of lands that player
        // controls`) names the member who would cast the spell (CR 101.2):
        // the acting player of this prohibition. A single subject (`you`)
        // distributes over no one, so `that player` keeps no antecedent.
        // `you can't cast additional spells this turn` (CR 101.2): the
        // prohibition starts now, so the spells already cast this turn are
        // the ones the others are additional to.
        let additional = word_is(cursor, 0, "additional");
        if additional {
            consume_current(cursor)?;
        }
        let spells = if matches!(subject, StaticPlayerSubjectNode::Players(_)) {
            super::read_with_acting_player(cursor, super::recognize_prohibited_spell_collection)?
        } else {
            recognize_spell_cast_collection(cursor)?
        };
        cursor.require(
            spells.caster.is_none(),
            "an unqualified spell collection; the prohibited players are its casters",
        )?;
        if additional {
            cursor.enter("static.player.prohibition.cast-additional.lifetime");
            cursor.require(
                word_is(cursor, 0, "this") && word_is(cursor, 1, "turn"),
                "`this turn` after a prohibition of additional spells",
            )?;
        }
        let window = recognize_optional_cast_window(cursor)?;
        return Ok(ProhibitedPlayerActionNode::CastSpells { spells, window });
    }
    if word_is(cursor, 0, "activate") && word_is(cursor, 1, "abilities") {
        cursor.enter("static.player.prohibition.activation");
        cursor.consume_phrase(&["activate", "abilities"])?;
        let sources = if word_is(cursor, 0, "of") {
            cursor.consume("of")?;
            let objects = recognize_object_collection(cursor)?;
            cursor.require(
                objects.controller.is_none() && !objects.exclude_source,
                "an activation source collection without a controller relation or source exclusion",
            )?;
            Some(objects)
        } else {
            None
        };
        return Ok(ProhibitedPlayerActionNode::ActivateAbilities { sources });
    }
    if word_is(cursor, 0, "draw") && word_is(cursor, 1, "more") {
        cursor.enter("static.player.prohibition.draw-quota");
        cursor.consume_phrase(&["draw", "more", "than"])?;
        let maximum = recognize_positive_literal(cursor)?;
        cursor.consume(if maximum == 1 { "card" } else { "cards" })?;
        cursor.consume_phrase(&["each", "turn"])?;
        return Ok(ProhibitedPlayerActionNode::DrawMoreThan { maximum });
    }
    if word_is(cursor, 0, "untap") && word_is(cursor, 1, "more") {
        cursor.enter("static.player.prohibition.untap-quota");
        cursor.consume_phrase(&["untap", "more", "than"])?;
        let maximum = recognize_positive_literal(cursor)?;
        let objects = recognize_object_collection(cursor)?;
        cursor.require(
            objects.controller.is_none() && !objects.exclude_source,
            "an untapped object collection without its own controller relation",
        )?;
        cursor.enter("static.player.prohibition.untap-quota.step");
        cursor.consume("during")?;
        consume_possessive(cursor, subject)?;
        cursor.consume("untap")?;
        cursor.require(
            word_is(cursor, 0, "step") || word_is(cursor, 0, "steps"),
            "`step` or `steps`",
        )?;
        consume_current(cursor)?;
        return Ok(ProhibitedPlayerActionNode::UntapMoreThan { maximum, objects });
    }
    if (word_is(cursor, 0, "attack") || word_is(cursor, 0, "block")) && word_is(cursor, 1, "with") {
        cursor.enter("static.player.prohibition.combat-objects");
        let block = word_is(cursor, 0, "block");
        cursor.consume(if block { "block" } else { "attack" })?;
        cursor.consume("with")?;
        let objects = recognize_object_collection(cursor)?;
        cursor.require(
            objects.controller.is_none() && !objects.exclude_source,
            "a combatant collection without its own controller relation; the prohibited players control it",
        )?;
        return Ok(ProhibitedPlayerActionNode::CombatWith { block, objects });
    }
    Err(cursor.fail(
        "a prohibited player action: gain life, lose or win the game, play lands, search libraries, draw cards, pay life to cast spells or activate abilities, cast spells, activate abilities, draw or untap more than N, attack or block with OBJECTS",
    ))
}

/// `during combat` / `during your turn` after a cast prohibition. Any other
/// `during` is left to the parent's trailing condition.
fn recognize_optional_cast_window(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<CastWindowNode>> {
    if word_is(cursor, 0, "during") && word_is(cursor, 1, "combat") {
        cursor.enter("static.player.prohibition.cast-window");
        cursor.consume_phrase(&["during", "combat"])?;
        return Ok(Some(CastWindowNode::Combat));
    }
    if word_is(cursor, 0, "during")
        && word_is(cursor, 1, "your")
        && word_is(cursor, 2, "turn")
        && !word_is(cursor, 3, ",")
    {
        cursor.enter("static.player.prohibition.cast-window");
        cursor.consume_phrase(&["during", "your", "turn"])?;
        return Ok(Some(CastWindowNode::ControllerTurn));
    }
    Ok(None)
}

#[cfg(test)]
#[path = "static_player_predicate_tests.rs"]
mod tests;
