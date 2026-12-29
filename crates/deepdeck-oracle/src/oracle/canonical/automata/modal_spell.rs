//! The modal container (CR 700.2): a header frame that owns the mode count
//! and the bullet boundaries, and one body slot per mode that delegates to
//! the shared effect program.
//!
//! ```text
//! ModalBody   := Header Mode{2,}
//! Header      := "choose" ModeCount [Qualifier] ("—" | "." [RepeatPermission])
//! Qualifier   := "at" "random"                     (CR 700.2: the game picks)
//!              | "that" ("hasn't" | "has" "not") "been" "chosen" ["this" "turn"]
//! ModeCount   := Number                       exactly N
//!              | Number "or" "both"           one or both (two modes)
//!              | Number "or" "more"           N or more
//!              | "up" "to" Number             zero to N
//!              | "any" "number"               zero to every mode
//! RepeatPermission := "you may choose the same mode more than once" "."   (CR 700.2d)
//!              | "each mode must target a different player" "."
//!              | "if" Condition ["as" "you" "cast" "this" "spell"] ","
//!                ["you" "may"] "choose" UpgradedCount "instead" "."
//! UpgradedCount := "both" | Number | "one" "or" "more" | "any" "number"
//! Mode        := "•" [FlavorWord "—"] EffectProgram
//!
//! SpreeBody   := "Spree" [Reminder] SpreeMode{2,}                    (CR 702.172)
//! SpreeMode   := "+" ManaCost "—" EffectProgram
//!
//! TieredBody  := "Tiered" [Reminder] TieredMode{2,}                  (CR 702.183)
//! TieredMode  := "•" Label "—" ManaCost "—" EffectProgram
//!
//! PawprintBody := "choose" "up" "to" Number "{P}" "worth" "of" "modes" "."
//!                 [RepeatPermission] PawprintMode{2,}               (CR 700.2i)
//! PawprintMode := "{P}"+ "—" EffectProgram
//! ```
//!
//! A pawprint mode's symbols are its weight in the header's budget: the
//! chosen modes (with repetition when permitted) must total no more pawprint
//! symbols than the budget (CR 700.2i). `{P}` is not a cost, mana, counter
//! or resource (CR 107.18); the weight has no other rules meaning.
//!
//! A Spree mode's cost is an additional cost paid only when that mode is
//! chosen (CR 702.172a); the `+` marker has no other rules meaning (CR
//! 702.172b).
//!
//! Commitment is structural: a body is modal only when it starts with
//! `choose` and contains a mode bullet. `a`/`an` are articles, never a mode
//! count (`choose a creature` is an instruction). A mode-history constraint
//! (`that hasn't been chosen [this turn]`) and a random pick (`at random`)
//! are typed attributes of the mode choice, separate from its count; any
//! other qualifier (`that wasn't chosen during your last combat`) fails in
//! its own state. A conditional count upgrade is a permission (`you may
//! choose both instead`: a larger maximum) or an instruction (`choose both
//! instead`: the minimum rises too).
use crate::oracle::syntax::{NameResolutionFailure, ResolvedNameLink};

use super::super::{MachineResult, OracleTokenCursor, parse_number_word};
use super::{
    ConditionNode, EffectProgramNode, EffectRecognitionContext, ManaCostNode,
    SentenceConditionContext, rebase_machine_failure, rebase_name_failure, rebase_name_link,
    recognize_effect_program_with_context, recognize_mana_cost,
    recognize_postposed_sentence_condition,
};

const MODE_BULLET: &str = "\u{2022}";
const HEADER_DASH: &str = "\u{2014}";

#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) struct EffectSequenceModalNode {
    pub cardinality: ModalCardinalityNode,
    /// Every printed mode is one shared effect program.
    pub modes: Vec<EffectProgramNode>,
    /// Spree (CR 702.172a): the additional cost of each mode, in mode order.
    /// Empty for a bulleted modal ability.
    pub mode_costs: Vec<ManaCostNode>,
    /// Pawprint modes (CR 700.2i): the budget of pawprint symbols and each
    /// mode's symbol count, in mode order. `None` for every other container.
    pub pawprint: Option<PawprintBudgetNode>,
    /// `If CONDITION, you may choose both instead.`: a larger maximum the
    /// chooser may use when the condition holds as the modes are chosen
    /// (CR 700.2, 601.2b). A mandatory upgrade (`choose both instead`)
    /// raises the minimum too.
    pub upgrade: Option<ModeCountUpgradeNode>,
    /// Who picks the modes: the controller, or the game at random.
    pub chooser: ModeChooserNode,
    /// `that hasn't been chosen [this turn]`: the modes this ability of the
    /// same object already chose are not available.
    pub history: Option<ModeHistoryNode>,
}

/// `Choose up to N {P} worth of modes` (CR 700.2i): the chosen modes'
/// pawprint symbols total at most `budget`; `weights[i]` is the symbol count
/// printed before mode `i + 1`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct PawprintBudgetNode {
    pub budget: u32,
    pub weights: Vec<u32>,
}

/// Who picks the modes of a modal ability (CR 700.2). `choose one at
/// random` leaves the pick to the game among the modes that can be chosen;
/// the controller still makes every other declaration of the picked mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ModeChooserNode {
    #[default]
    Controller,
    Random,
    /// `An opponent chooses one —`: an opponent of the controller's choice
    /// picks the modes (CR 700.2e); the controller still makes every other
    /// declaration of the picked modes.
    Opponent,
}

/// The player subject of a modal header (`An opponent chooses one —`), as
/// a token width and its chooser. `None` when the header starts with the
/// controller's own `choose`.
fn mode_chooser_subject(cursor: &OracleTokenCursor<'_>) -> Option<(usize, ModeChooserNode)> {
    (word_at(cursor, 0, "an") && word_at(cursor, 1, "opponent") && word_at(cursor, 2, "chooses"))
        .then_some((3, ModeChooserNode::Opponent))
}

/// `target opponent chooses`: a mode chooser that is itself a target.
fn target_mode_chooser_subject(cursor: &OracleTokenCursor<'_>) -> bool {
    word_at(cursor, 0, "target") && word_at(cursor, 1, "opponent") && word_at(cursor, 2, "chooses")
}

/// `choose one that hasn't been chosen [this turn]`: a mode this ability of
/// the same object already chose (since that object became that object, CR
/// 400.7, or during this turn) cannot be chosen again. When no mode is
/// left, no mode can be chosen: a triggered ability is removed (CR 603.3c)
/// and an activated ability cannot be activated (CR 601.2b, 602.2b).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ModeHistoryNode {
    SourceObject,
    SourceObjectThisTurn,
}

/// A conditional change of the mode count. `maximum` is resolved against
/// the printed modes and always exceeds the header's maximum; `minimum` is
/// the header's own for a permission (`you may choose both instead`) or an
/// open count, and the upgraded exact count for an instruction (`choose
/// both instead`).
#[derive(Clone, Debug)]
pub(in crate::oracle::canonical) struct ModeCountUpgradeNode {
    pub condition: ConditionNode,
    pub minimum: u32,
    pub maximum: u32,
}

/// The printed count of a mode-count upgrade, before the modes are counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UpgradedModeCount {
    Exactly(u32),
    /// `one or more`, `any number`: up to every mode, at least the header's.
    OneOrMore,
}

/// A read mode-count upgrade: its condition, printed count, and whether the
/// count is an instruction (`choose both instead`) or a permission.
struct ReadModeCountUpgrade {
    condition: ConditionNode,
    count: UpgradedModeCount,
    mandatory: bool,
}

impl EffectSequenceModalNode {
    pub(in crate::oracle::canonical) fn action_count(&self) -> usize {
        self.modes.iter().map(EffectProgramNode::action_count).sum()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ModalCardinalityNode {
    pub minimum: u32,
    pub maximum: u32,
    pub allow_repeated: bool,
    /// `Each mode must target a different player.`: the chosen modes' player
    /// targets are pairwise different (CR 115.3, 700.2).
    pub distinct_players: bool,
}

/// The printed mode count of a modal header, before the modes are counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum ModeCountNode {
    Exactly(u32),
    OneOrBoth,
    AtLeast(u32),
    UpTo(u32),
    AnyNumber,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct ModalHeaderNode {
    pub count: ModeCountNode,
    /// CR 700.2d: `You may choose the same mode more than once.`
    pub allow_repeated: bool,
    pub chooser: ModeChooserNode,
    pub history: Option<ModeHistoryNode>,
    pub distinct_players: bool,
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

/// Structural markers of a modal body: the `choose` head and at least one
/// mode bullet in the same body. Nothing is consumed.
pub(in crate::oracle::canonical) fn modal_body_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    (word_at(cursor, 0, "choose")
        || mode_chooser_subject(cursor).is_some()
        || target_mode_chooser_subject(cursor))
        && cursor
            .token_slice(cursor.position(), usize::MAX)
            .iter()
            .any(|token| token.raw == MODE_BULLET)
}

fn recognize_mode_count_number(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<u32> {
    let raw = cursor
        .peek()
        .ok_or_else(|| cursor.fail("a positive mode-count number"))?
        .to_string();
    // `a`/`an` are articles; parse_number_word reads them as one.
    cursor.require(
        !raw.eq_ignore_ascii_case("a") && !raw.eq_ignore_ascii_case("an"),
        "a mode-count number word, not an article",
    )?;
    let count = parse_number_word(&raw)
        .and_then(|value| u32::try_from(value).ok())
        .filter(|value| *value > 0)
        .ok_or_else(|| cursor.fail("a positive mode-count number"))?;
    cursor.consume(&raw)?;
    Ok(count)
}

fn recognize_mode_count(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<ModeCountNode> {
    cursor.enter("modal.header.mode-count");
    if word_at(cursor, 0, "up") {
        cursor.consume("up")?;
        cursor.consume("to")?;
        return Ok(ModeCountNode::UpTo(recognize_mode_count_number(cursor)?));
    }
    if word_at(cursor, 0, "any") {
        cursor.consume("any")?;
        cursor.consume("number")?;
        return Ok(ModeCountNode::AnyNumber);
    }
    let count = recognize_mode_count_number(cursor)?;
    if !word_at(cursor, 0, "or") {
        return Ok(ModeCountNode::Exactly(count));
    }
    cursor.enter("modal.header.mode-count-extension");
    cursor.consume("or")?;
    if word_at(cursor, 0, "both") {
        cursor.consume("both")?;
        cursor.require(count == 1, "`one or both`")?;
        return Ok(ModeCountNode::OneOrBoth);
    }
    if word_at(cursor, 0, "more") {
        cursor.consume("more")?;
        return Ok(ModeCountNode::AtLeast(count));
    }
    Err(cursor.fail("`or both` or `or more`"))
}

/// CR 700.2d's instruction, read word by word after the header's period.
const REPEAT_PERMISSION: [&str; 9] = [
    "you", "may", "choose", "the", "same", "mode", "more", "than", "once",
];

/// The relation between the chosen modes' targets, after the header's period.
const DISTINCT_PLAYERS: [&str; 7] = ["each", "mode", "must", "target", "a", "different", "player"];

/// Reads `choose MODECOUNT —` (or `choose MODECOUNT. You may choose the same
/// mode more than once.`) up to the first mode bullet.
pub(in crate::oracle::canonical) fn recognize_modal_header(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<ModalHeaderNode> {
    recognize_modal_header_with_sentence(cursor, &mut |_| Ok(false))
}

/// The same header, where the parent may own one sentence between the
/// header's period and the first bullet (`Choose one. Activate only as a
/// sorcery.`, CR 602.5b). `header_sentence` reads that sentence when it
/// recognizes its introducer and returns `true`; otherwise it consumes
/// nothing and returns `false`, and the period keeps its CR 700.2d reading.
pub(in crate::oracle::canonical) fn recognize_modal_header_with_sentence(
    cursor: &mut OracleTokenCursor<'_>,
    header_sentence: &mut dyn FnMut(&mut OracleTokenCursor<'_>) -> MachineResult<bool>,
) -> MachineResult<ModalHeaderNode> {
    cursor.enter("modal.header.action");
    let subject = mode_chooser_subject(cursor);
    if let Some((width, _)) = subject {
        cursor.enter("modal.header.chooser");
        cursor.advance_to(cursor.position() + width)?;
    } else if target_mode_chooser_subject(cursor) {
        // CR 601.2b-c: the modes are chosen before any target is; a target
        // player who chooses the modes has no declaration order.
        cursor.enter("modal.header.chooser.target");
        return Err(
            cursor.fail("a mode chooser that is not a target (CR 601.2b: modes precede targets)")
        );
    } else {
        cursor.consume("choose")?;
    }
    let count = recognize_mode_count(cursor)?;
    let (chooser, history) = recognize_mode_choice_qualifier(cursor, count)?;
    let chooser = match subject {
        Some((_, delegated)) => {
            cursor.enter("modal.header.chooser.qualifier");
            cursor.require(
                chooser == ModeChooserNode::Controller && history.is_none(),
                "modes an opponent chooses without `at random` or a mode history",
            )?;
            delegated
        }
        None => chooser,
    };
    cursor.enter("modal.header.terminator");
    let mut distinct_players = false;
    let allow_repeated = if cursor.peek() == Some(HEADER_DASH) {
        cursor.consume(HEADER_DASH)?;
        false
    } else if cursor.peek() == Some(".") {
        cursor.consume(".")?;
        cursor.enter("modal.header.parent-sentence");
        // `Choose one. • ...`: the period closes the header like a dash.
        if cursor.peek() == Some(MODE_BULLET) {
            false
        } else if header_sentence(cursor)? {
            // `If you descended this turn, you may choose both instead. (You
            // descended if ...)`: a reminder after the header's own sentence
            // restates a rule and has no rules meaning (CR 207.2).
            if cursor.peek() == Some("(") {
                cursor.enter("modal.header.sentence-reminder");
                super::skip_balanced_parenthetical(cursor)?;
            }
            false
        } else if DISTINCT_PLAYERS
            .iter()
            .enumerate()
            .all(|(offset, word)| word_at(cursor, offset, word))
        {
            cursor.enter("modal.header.distinct-players");
            cursor.advance_to(cursor.position() + DISTINCT_PLAYERS.len())?;
            cursor.consume(".")?;
            distinct_players = true;
            false
        } else {
            cursor.enter("modal.header.repeat-permission");
            cursor.require(
                REPEAT_PERMISSION
                    .iter()
                    .enumerate()
                    .all(|(offset, word)| word_at(cursor, offset, word)),
                "the same-mode permission (CR 700.2d); a conditional mode-count upgrade is not lowered",
            )?;
            cursor.advance_to(cursor.position() + REPEAT_PERMISSION.len())?;
            cursor.consume(".")?;
            true
        }
    } else {
        return Err(cursor.fail("an em dash or period closing the modal header"));
    };
    cursor.require(
        !(allow_repeated && (history.is_some() || chooser != ModeChooserNode::Controller)),
        "a repeatable mode choice made by the controller without a mode history",
    )?;
    cursor.enter("modal.header.first-mode");
    cursor.require(
        cursor.peek() == Some(MODE_BULLET),
        "a bulleted mode after the modal header",
    )?;
    Ok(ModalHeaderNode {
        count,
        allow_repeated,
        chooser,
        history,
        distinct_players,
    })
}

/// The lowercase word at `offset`, with a typographic apostrophe read as `'`.
fn normalized_word_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> String {
    cursor
        .peek_ahead(offset)
        .unwrap_or("")
        .to_ascii_lowercase()
        .replace('\u{2019}', "'")
}

/// `at random` (CR 700.2: the game picks the modes) or `that hasn't been
/// chosen [this turn]` (the mode history of this ability of this object)
/// after the mode count. Nothing is consumed when neither starts; any other
/// `that ...` qualifier fails in its own state. Both read an exact count.
fn recognize_mode_choice_qualifier(
    cursor: &mut OracleTokenCursor<'_>,
    count: ModeCountNode,
) -> MachineResult<(ModeChooserNode, Option<ModeHistoryNode>)> {
    cursor.enter("modal.header.qualifier");
    if word_at(cursor, 0, "at") && word_at(cursor, 1, "random") {
        cursor.enter("modal.header.qualifier.random");
        cursor.require(
            matches!(count, ModeCountNode::Exactly(_)),
            "an exact mode count picked at random",
        )?;
        cursor.consume_phrase(&["at", "random"])?;
        return Ok((ModeChooserNode::Random, None));
    }
    if !word_at(cursor, 0, "that") {
        return Ok((ModeChooserNode::Controller, None));
    }
    cursor.enter("modal.header.qualifier.history");
    const WINDOW: &str =
        "`that hasn't been chosen [this turn]`; another mode-history window is not read";
    let negation = if normalized_word_at(cursor, 1) == "hasn't" {
        1
    } else if word_at(cursor, 1, "has") && word_at(cursor, 2, "not") {
        2
    } else {
        return Err(cursor.fail(WINDOW));
    };
    cursor.require(
        word_at(cursor, 1 + negation, "been") && word_at(cursor, 2 + negation, "chosen"),
        WINDOW,
    )?;
    cursor.require(
        matches!(count, ModeCountNode::Exactly(_)),
        "an exact mode count restricted by the mode history",
    )?;
    cursor.advance_to(cursor.position() + 3 + negation)?;
    let history = if word_at(cursor, 0, "this") && word_at(cursor, 1, "turn") {
        cursor.consume_phrase(&["this", "turn"])?;
        ModeHistoryNode::SourceObjectThisTurn
    } else {
        ModeHistoryNode::SourceObject
    };
    Ok((ModeChooserNode::Controller, Some(history)))
}

/// Resolves the printed count against the printed modes (CR 700.2). A
/// count that cannot be bounded with repetition is an explicit failure.
fn resolve_cardinality(
    cursor: &OracleTokenCursor<'_>,
    header: ModalHeaderNode,
    mode_count: usize,
) -> MachineResult<ModalCardinalityNode> {
    let modes = u32::try_from(mode_count).map_err(|_| cursor.fail("a bounded mode count"))?;
    cursor.require(modes >= 2, "two or more printed modes (CR 700.2)")?;
    let repeated = header.allow_repeated;
    let (minimum, maximum) = match header.count {
        ModeCountNode::Exactly(count) => {
            cursor.require(
                repeated || modes >= count,
                "enough distinct modes for the exact modal cardinality",
            )?;
            (count, count)
        }
        ModeCountNode::OneOrBoth => {
            cursor.require(modes == 2, "`one or both` over exactly two modes")?;
            (1, 2)
        }
        ModeCountNode::UpTo(count) => (0, if repeated { count } else { count.min(modes) }),
        ModeCountNode::AtLeast(count) => {
            cursor.require(modes >= count, "enough modes for `N or more`")?;
            (count, modes)
        }
        ModeCountNode::AnyNumber => (0, modes),
    };
    cursor.require(
        !repeated
            || matches!(
                header.count,
                ModeCountNode::Exactly(_) | ModeCountNode::UpTo(_)
            ),
        "a bounded mode count for repeatable modes",
    )?;
    Ok(ModalCardinalityNode {
        minimum,
        maximum,
        allow_repeated: repeated,
        distinct_players: header.distinct_players,
    })
}

/// Recognizes a modal envelope with the default recognition context.
pub(in crate::oracle::canonical) fn recognize_effect_sequence_modal(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<EffectSequenceModalNode> {
    recognize_effect_sequence_modal_with_context(
        cursor,
        name_links,
        name_failure,
        &EffectRecognitionContext::default(),
    )
}

/// The modes of a modal ability whose parent owns a recognition context:
/// a triggered ability's modes read the bindings its event publishes (the
/// frame, the observed object, the source attachment), like its program.
/// The parent owns only the header and bullet boundaries; every mode body
/// is the shared effect program.
pub(in crate::oracle::canonical) fn recognize_effect_sequence_modal_with_context(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<EffectSequenceModalNode> {
    recognize_effect_sequence_modal_with_header_sentence(
        cursor,
        name_links,
        name_failure,
        context,
        &mut |_| Ok(false),
    )
}

/// The modal envelope of a parent that owns one header sentence (an
/// activated ability's `Activate only ...` restriction, CR 602.5b): the
/// header, the parent's sentence, then the shared mode bodies.
pub(in crate::oracle::canonical) fn recognize_effect_sequence_modal_with_header_sentence(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
    header_sentence: &mut dyn FnMut(&mut OracleTokenCursor<'_>) -> MachineResult<bool>,
) -> MachineResult<EffectSequenceModalNode> {
    let mut upgrade = None;
    let header = recognize_modal_header_with_sentence(cursor, &mut |cursor| {
        if header_sentence(cursor)? {
            return Ok(true);
        }
        if !word_at(cursor, 0, "if") {
            return Ok(false);
        }
        upgrade = Some(recognize_mode_count_upgrade(
            cursor,
            name_links,
            name_failure,
            context,
        )?);
        Ok(true)
    })?;

    let mut modes = Vec::new();
    while cursor.peek() == Some(MODE_BULLET) {
        cursor.enter("modal.effect-sequence.mode-marker");
        cursor.consume(MODE_BULLET)?;
        // CR 207.2d: a flavor word (`Pray for Protection —`) labels the mode
        // and has no rules meaning; the mode body starts after its dash.
        let label_width =
            flavor_word_label_width(cursor.token_slice(cursor.position(), usize::MAX));
        if label_width > 0 {
            cursor.enter("modal.effect-sequence.mode-flavor-word");
            cursor.advance_to(cursor.position() + label_width + 1)?;
        }
        modes.push(recognize_mode_program(
            cursor,
            name_links,
            name_failure,
            context,
            |tokens, offset| tokens[offset].raw == MODE_BULLET,
        )?);
    }

    cursor.enter("modal.effect-sequence.complete");
    let cardinality = resolve_cardinality(cursor, header, modes.len())?;
    let upgrade = match upgrade {
        Some(read) => {
            let maximum =
                resolve_upgraded_maximum(cursor, header, cardinality, read.count, modes.len())?;
            // An instructed exact count (`choose both instead`) is also the
            // minimum; `one or more` / `any number` keep the header's.
            let minimum = match (read.mandatory, read.count) {
                (true, UpgradedModeCount::Exactly(count)) => count,
                _ => cardinality.minimum,
            };
            Some(ModeCountUpgradeNode {
                condition: read.condition,
                minimum,
                maximum,
            })
        }
        None => None,
    };
    cursor.require(
        upgrade.is_none()
            || (header.chooser == ModeChooserNode::Controller && header.history.is_none()),
        "a mode-count upgrade of modes the controller chooses without a mode history",
    )?;
    cursor.finish()?;
    Ok(EffectSequenceModalNode {
        cardinality,
        modes,
        mode_costs: Vec::new(),
        pawprint: None,
        upgrade,
        chooser: header.chooser,
        history: header.history,
    })
}

/// The timing words of a mode-count condition: stated `as you cast this
/// spell`, it is evaluated when the modes are chosen (CR 601.2b), the only
/// time the header's count is ever read.
const CAST_TIMING: [&str; 5] = ["as", "you", "cast", "this", "spell"];

/// Reads `If CONDITION [as you cast this spell], [you may] choose COUNT
/// instead.` after the header's period. The condition is the shared
/// sentence-condition program, bounded to its own tokens; an instructed
/// upgrade (`choose both instead`) raises the minimum too.
fn recognize_mode_count_upgrade(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
) -> MachineResult<ReadModeCountUpgrade> {
    cursor.enter("modal.header.upgrade.condition");
    let start = cursor.position();
    let tokens = cursor.token_slice(start, usize::MAX);
    let comma = tokens
        .iter()
        .take_while(|token| token.raw != "." && token.raw != MODE_BULLET)
        .position(|token| token.raw == ",")
        .ok_or_else(|| cursor.fail("a comma closing the mode-count condition"))?;
    let timed = comma > CAST_TIMING.len()
        && CAST_TIMING.iter().enumerate().all(|(offset, word)| {
            tokens[comma - CAST_TIMING.len() + offset]
                .raw
                .eq_ignore_ascii_case(word)
        });
    let end = start
        + if timed {
            comma - CAST_TIMING.len()
        } else {
            comma
        };
    let links = name_links
        .iter()
        .filter_map(|link| rebase_name_link(link, start, end))
        .collect::<Vec<_>>();
    let failure = name_failure.and_then(|failure| rebase_name_failure(failure, start, end));
    let mut condition_cursor =
        OracleTokenCursor::new("modal-mode-count-condition", cursor.token_slice(start, end));
    let condition = recognize_postposed_sentence_condition(
        &mut condition_cursor,
        &SentenceConditionContext {
            name_links: &links,
            name_failure: failure.as_ref(),
            effects: context,
            card_target: None,
            card_focus: false,
            departed_targets: &[],
        },
    )
    .and_then(|condition| {
        condition_cursor.enter("modal.header.upgrade.condition-complete");
        condition_cursor.finish()?;
        Ok(condition)
    })
    .map_err(|failure| rebase_machine_failure(failure, start))?;
    cursor.advance_to(start + comma + 1)?;
    cursor.enter("modal.header.upgrade.permission");
    let mandatory = !(word_at(cursor, 0, "you") && word_at(cursor, 1, "may"));
    if !mandatory {
        cursor.consume_phrase(&["you", "may"])?;
    }
    cursor.require(
        word_at(cursor, 0, "choose"),
        "`[you may] choose COUNT instead`",
    )?;
    cursor.consume("choose")?;
    cursor.enter("modal.header.upgrade.count");
    let count = if word_at(cursor, 0, "both") {
        cursor.consume("both")?;
        UpgradedModeCount::Exactly(2)
    } else if word_at(cursor, 0, "one") && word_at(cursor, 1, "or") && word_at(cursor, 2, "more") {
        cursor.consume_phrase(&["one", "or", "more"])?;
        UpgradedModeCount::OneOrMore
    } else if word_at(cursor, 0, "any") && word_at(cursor, 1, "number") {
        // `any number` of the modes after a header of one: one or more.
        cursor.consume_phrase(&["any", "number"])?;
        UpgradedModeCount::OneOrMore
    } else {
        UpgradedModeCount::Exactly(recognize_mode_count_number(cursor)?)
    };
    cursor.enter("modal.header.upgrade.terminator");
    cursor.consume("instead")?;
    cursor.consume(".")?;
    Ok(ReadModeCountUpgrade {
        condition,
        count,
        mandatory,
    })
}

/// The upgraded maximum against the printed modes: `both` names two modes,
/// `one or more` every mode. It must exceed the header's own count, which
/// must be an exact count without repetition.
fn resolve_upgraded_maximum(
    cursor: &OracleTokenCursor<'_>,
    header: ModalHeaderNode,
    cardinality: ModalCardinalityNode,
    count: UpgradedModeCount,
    mode_count: usize,
) -> MachineResult<u32> {
    let modes = u32::try_from(mode_count).map_err(|_| cursor.fail("a bounded mode count"))?;
    cursor.require(
        matches!(header.count, ModeCountNode::Exactly(_)) && !header.allow_repeated,
        "an exact, non-repeating header count before a mode-count upgrade",
    )?;
    let maximum = match count {
        UpgradedModeCount::Exactly(count) => count,
        UpgradedModeCount::OneOrMore => modes,
    };
    cursor.require(
        maximum <= modes && maximum > cardinality.maximum,
        "an upgraded mode count above the header's and within the printed modes",
    )?;
    Ok(maximum)
}

/// Reads one mode body from the cursor up to the next mode marker (as
/// `is_marker` decides) or the end, as one complete shared effect program on
/// a bounded subcursor with rebased name links.
fn recognize_mode_program(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
    context: &EffectRecognitionContext,
    is_marker: impl Fn(&[crate::oracle::model::RecognizedEntity], usize) -> bool,
) -> MachineResult<EffectProgramNode> {
    let mode_start = cursor.position();
    let remaining = cursor.token_slice(mode_start, usize::MAX);
    let mode_end = mode_start
        + (0..remaining.len())
            .find(|offset| is_marker(remaining, *offset))
            .unwrap_or(remaining.len());
    cursor.enter("modal.effect-sequence.mode-body");
    cursor.require(mode_end > mode_start, "a nonempty modal effect program")?;
    let mode_links = name_links
        .iter()
        .filter_map(|link| rebase_name_link(link, mode_start, mode_end))
        .collect::<Vec<_>>();
    let mode_failure =
        name_failure.and_then(|failure| rebase_name_failure(failure, mode_start, mode_end));
    let mut mode_cursor = OracleTokenCursor::new(
        "modal-effect-sequence-mode",
        cursor.token_slice(mode_start, mode_end),
    );
    // The event's `that many` quantity reaches every mode.
    mode_cursor.set_event_numeric_binding(cursor.event_numeric_binding());
    // Every mode is lowered by the shared modal lowering, which owns its
    // `unless` frames (CR 118.12).
    let mode = recognize_effect_program_with_context(
        &mut mode_cursor,
        &mode_links,
        mode_failure.as_ref(),
        // A mode is one effect program: its sentence conditionals (`Draw a
        // card if you control an equipped creature.`) are its own (CR 608.2c).
        // Every mode is lowered by the shared sequence lowering, whose
        // zone-change lowerer projects a spell/permanent return target
        // (CR 115.1): `Return target spell or creature to its owner's hand`.
        &context
            .clone()
            .with_unless_frames()
            .with_sentence_conditionals()
            .with_zone_change_domains(super::ZoneChangeDomains::SpellOrBattlefield),
    )
    .and_then(|mode| {
        mode_cursor.enter("modal.effect-sequence.mode-complete");
        mode_cursor.finish()?;
        Ok(mode)
    })
    .map_err(|failure| rebase_machine_failure(failure, mode_start))?;
    cursor.advance_to(mode_end)?;
    Ok(mode)
}

/// A Spree mode marker: `+` followed by the mode's mana cost.
fn spree_marker_at(tokens: &[crate::oracle::model::RecognizedEntity], offset: usize) -> bool {
    tokens[offset].raw == "+"
        && tokens
            .get(offset + 1)
            .is_some_and(|token| token.token_type == "manaSymbol")
}

/// Structural markers of a Spree body: the `Spree` keyword and a `+ COST`
/// mode marker. Nothing is consumed.
pub(in crate::oracle::canonical) fn spree_body_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let tokens = cursor.token_slice(cursor.position(), usize::MAX);
    word_at(cursor, 0, "spree") && (0..tokens.len()).any(|offset| spree_marker_at(tokens, offset))
}

/// `Spree (reminder) + COST — MODE + COST — MODE ...`: one or more modes
/// (CR 702.172a), each with its own additional cost.
pub(in crate::oracle::canonical) fn recognize_spree_modal(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<EffectSequenceModalNode> {
    let context = EffectRecognitionContext::default();
    cursor.enter("modal.spree.keyword");
    cursor.consume("spree")?;
    if cursor.peek() == Some("(") {
        // CR 207.2: the reminder restates CR 702.172a and has no rules meaning.
        cursor.enter("modal.spree.reminder");
        cursor.consume("(")?;
        let mut depth = 1usize;
        while depth > 0 {
            match cursor.peek() {
                None => return Err(cursor.fail("a closing parenthesis for the Spree reminder")),
                Some("(") => depth += 1,
                Some(")") => depth -= 1,
                Some(_) => {}
            }
            cursor.advance_to(cursor.position() + 1)?;
        }
    }
    let mut modes = Vec::new();
    let mut mode_costs = Vec::new();
    while cursor.peek() == Some("+") {
        cursor.enter("modal.spree.mode-marker");
        cursor.consume("+")?;
        mode_costs.push(recognize_mana_cost(cursor)?);
        cursor.enter("modal.spree.mode-dash");
        cursor.consume(HEADER_DASH)?;
        modes.push(recognize_mode_program(
            cursor,
            name_links,
            name_failure,
            &context,
            spree_marker_at,
        )?);
    }
    cursor.enter("modal.spree.complete");
    let cardinality = resolve_cardinality(
        cursor,
        ModalHeaderNode {
            count: ModeCountNode::AtLeast(1),
            allow_repeated: false,
            chooser: ModeChooserNode::Controller,
            history: None,
            distinct_players: false,
        },
        modes.len(),
    )?;
    cursor.finish()?;
    Ok(EffectSequenceModalNode {
        cardinality,
        modes,
        mode_costs,
        pawprint: None,
        upgrade: None,
        chooser: ModeChooserNode::Controller,
        history: None,
    })
}

/// A Tiered mode marker: a bullet, the mode's label, an em dash and the
/// mode's mana cost.
fn tiered_marker_at(tokens: &[crate::oracle::model::RecognizedEntity], offset: usize) -> bool {
    if tokens[offset].raw != MODE_BULLET {
        return false;
    }
    let label = flavor_word_label_width(&tokens[offset + 1..]);
    label > 0
        && tokens
            .get(offset + 1 + label + 1)
            .is_some_and(|token| token.token_type == "manaSymbol")
}

/// Structural markers of a Tiered body: the `Tiered` keyword and a `• LABEL
/// — COST —` mode marker. Nothing is consumed.
pub(in crate::oracle::canonical) fn tiered_body_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let tokens = cursor.token_slice(cursor.position(), usize::MAX);
    word_at(cursor, 0, "tiered") && (0..tokens.len()).any(|offset| tiered_marker_at(tokens, offset))
}

/// `Tiered (reminder) • LABEL — COST — MODE ...` (CR 702.183a): the caster
/// chooses exactly one mode and pays that mode's cost as an additional cost
/// to cast the spell. The label names the mode and has no rules meaning
/// (CR 207.2d); the reminder restates the keyword (CR 207.2). The mode costs
/// are the Spree container's per-mode additional costs (`mode_costs`).
pub(in crate::oracle::canonical) fn recognize_tiered_modal(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<EffectSequenceModalNode> {
    let context = EffectRecognitionContext::default();
    cursor.enter("modal.tiered.keyword");
    cursor.consume("tiered")?;
    if cursor.peek() == Some("(") {
        cursor.enter("modal.tiered.reminder");
        cursor.consume_phrase(&["(", "choose", "one", "additional", "cost", ".", ")"])?;
    }
    let mut modes = Vec::new();
    let mut mode_costs = Vec::new();
    while cursor.peek() == Some(MODE_BULLET) {
        cursor.enter("modal.tiered.mode-marker");
        cursor.require(
            tiered_marker_at(cursor.token_slice(0, usize::MAX), cursor.position()),
            "a Tiered mode `• LABEL — COST — EFFECT`",
        )?;
        cursor.consume(MODE_BULLET)?;
        let label = flavor_word_label_width(cursor.token_slice(cursor.position(), usize::MAX));
        cursor.advance_to(cursor.position() + label)?;
        cursor.consume(HEADER_DASH)?;
        cursor.enter("modal.tiered.mode-cost");
        mode_costs.push(recognize_mana_cost(cursor)?);
        cursor.enter("modal.tiered.mode-dash");
        cursor.consume(HEADER_DASH)?;
        modes.push(recognize_mode_program(
            cursor,
            name_links,
            name_failure,
            &context,
            |tokens, offset| tokens[offset].raw == MODE_BULLET,
        )?);
    }
    cursor.enter("modal.tiered.complete");
    let cardinality = resolve_cardinality(
        cursor,
        ModalHeaderNode {
            count: ModeCountNode::Exactly(1),
            allow_repeated: false,
            chooser: ModeChooserNode::Controller,
            history: None,
            distinct_players: false,
        },
        modes.len(),
    )?;
    cursor.finish()?;
    Ok(EffectSequenceModalNode {
        cardinality,
        modes,
        mode_costs,
        pawprint: None,
        upgrade: None,
        chooser: ModeChooserNode::Controller,
        history: None,
    })
}

/// The pawprint symbol (CR 107.18).
const PAWPRINT: &str = "{P}";

fn is_pawprint(token: &crate::oracle::model::RecognizedEntity) -> bool {
    token.raw.eq_ignore_ascii_case(PAWPRINT)
}

/// The number of pawprint symbols of a mode marker at `offset` (a run of
/// `{P}` closed by an em dash that does not continue an earlier run), or
/// zero when no marker starts there.
fn pawprint_marker_weight(
    tokens: &[crate::oracle::model::RecognizedEntity],
    offset: usize,
) -> usize {
    if offset > 0 && is_pawprint(&tokens[offset - 1]) {
        return 0;
    }
    let weight = tokens[offset..]
        .iter()
        .take_while(|token| is_pawprint(token))
        .count();
    if weight > 0
        && tokens
            .get(offset + weight)
            .is_some_and(|token| token.raw == HEADER_DASH)
    {
        weight
    } else {
        0
    }
}

fn pawprint_marker_at(tokens: &[crate::oracle::model::RecognizedEntity], offset: usize) -> bool {
    pawprint_marker_weight(tokens, offset) > 0
}

/// Structural markers of a pawprint body: the `choose` head, a `{P} worth
/// of modes` budget and a pawprint mode marker. Nothing is consumed.
pub(in crate::oracle::canonical) fn pawprint_body_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let tokens = cursor.token_slice(cursor.position(), usize::MAX);
    word_at(cursor, 0, "choose")
        && tokens.windows(3).any(|window| {
            is_pawprint(&window[0])
                && window[1].raw.eq_ignore_ascii_case("worth")
                && window[2].raw.eq_ignore_ascii_case("of")
        })
        && (0..tokens.len()).any(|offset| pawprint_marker_at(tokens, offset))
}

/// `Choose up to N {P} worth of modes. [You may choose the same mode more
/// than once.] {P}+ — MODE ...` (CR 700.2i). Each mode's pawprint symbols
/// are its weight; a mode heavier than the whole budget could never be
/// chosen and fails explicitly. The modes are the shared effect program.
pub(in crate::oracle::canonical) fn recognize_pawprint_modal(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[ResolvedNameLink],
    name_failure: Option<&NameResolutionFailure>,
) -> MachineResult<EffectSequenceModalNode> {
    let context = EffectRecognitionContext::default();
    cursor.enter("modal.pawprint.header");
    cursor.consume("choose")?;
    cursor.enter("modal.pawprint.budget");
    cursor.require(
        word_at(cursor, 0, "up") && word_at(cursor, 1, "to"),
        "`up to N {P} worth of modes` (CR 700.2i)",
    )?;
    cursor.consume_phrase(&["up", "to"])?;
    let budget = recognize_mode_count_number(cursor)?;
    cursor.enter("modal.pawprint.budget-symbol");
    cursor.require(
        cursor.peek_token().is_some_and(is_pawprint),
        "the pawprint symbol {P} after the budget",
    )?;
    cursor.advance_to(cursor.position() + 1)?;
    cursor.consume_phrase(&["worth", "of", "modes", "."])?;
    cursor.enter("modal.pawprint.repeat-permission");
    let allow_repeated = REPEAT_PERMISSION
        .iter()
        .enumerate()
        .all(|(offset, word)| word_at(cursor, offset, word));
    if allow_repeated {
        cursor.advance_to(cursor.position() + REPEAT_PERMISSION.len())?;
        cursor.consume(".")?;
    }
    cursor.enter("modal.pawprint.first-mode");
    cursor.require(
        pawprint_marker_at(cursor.token_slice(0, usize::MAX), cursor.position()),
        "a pawprint mode marker (`{P} —`) after the header",
    )?;
    let mut modes = Vec::new();
    let mut weights = Vec::new();
    while pawprint_marker_at(cursor.token_slice(0, usize::MAX), cursor.position()) {
        cursor.enter("modal.pawprint.mode-weight");
        let weight = pawprint_marker_weight(cursor.token_slice(0, usize::MAX), cursor.position());
        let weight = u32::try_from(weight).map_err(|_| cursor.fail("a bounded mode weight"))?;
        cursor.require(
            weight <= budget,
            "a pawprint mode whose symbols fit the budget (CR 700.2i)",
        )?;
        cursor.advance_to(cursor.position() + weight as usize)?;
        cursor.consume(HEADER_DASH)?;
        weights.push(weight);
        modes.push(recognize_mode_program(
            cursor,
            name_links,
            name_failure,
            &context,
            pawprint_marker_at,
        )?);
    }
    cursor.enter("modal.pawprint.complete");
    // Every mode weighs at least one symbol, so no selection holds more
    // modes than the budget (CR 700.2i); without repetition, no more than
    // the printed modes.
    let cardinality = resolve_cardinality(
        cursor,
        ModalHeaderNode {
            count: ModeCountNode::UpTo(budget),
            allow_repeated,
            chooser: ModeChooserNode::Controller,
            history: None,
            distinct_players: false,
        },
        modes.len(),
    )?;
    cursor.finish()?;
    Ok(EffectSequenceModalNode {
        cardinality,
        modes,
        mode_costs: Vec::new(),
        pawprint: Some(PawprintBudgetNode { budget, weights }),
        upgrade: None,
        chooser: ModeChooserNode::Controller,
        history: None,
    })
}

/// Width of a mode's leading flavor-word label: a short run of words closed
/// by an em dash before any punctuation of the mode's own text. Zero when the
/// mode starts directly with its effect.
fn flavor_word_label_width(tokens: &[crate::oracle::model::RecognizedEntity]) -> usize {
    const MAXIMUM_LABEL_WORDS: usize = 6;
    let width = tokens
        .iter()
        .take(MAXIMUM_LABEL_WORDS + 1)
        .take_while(|token| token.raw.chars().next().is_some_and(char::is_alphanumeric))
        .count();
    if width > 0
        && width <= MAXIMUM_LABEL_WORDS
        && tokens
            .get(width)
            .is_some_and(|token| token.raw == HEADER_DASH)
    {
        width
    } else {
        0
    }
}

#[cfg(test)]
#[path = "modal_spell_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "modal_mode_count_upgrade_tests.rs"]
mod mode_count_upgrade_tests;
