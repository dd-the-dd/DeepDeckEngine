use super::super::{MachineResult, OracleTokenCursor};
use super::EffectDurationNode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EffectDurationState {
    Boundary,
    PointOrPossessor,
    Relation,
    Next,
    Unit,
    Complete,
}

/// Recognizes the canonical turn-structure duration of a continuous effect:
/// `until end of turn` / `this turn` (cleanup, CR 514.2), `until end of
/// combat` / `this combat` (end of combat, CR 511.3), `until your next turn`
/// (CR 611.2a), `until [the beginning of] your next upkeep` (CR 503.1), or a
/// watched window. One reader serves the trailing (postposed) form and the
/// preposed `Until DURATION,` introducer. Effect-specific parents retain
/// ownership of the modifier or continuous effect to which this duration
/// applies, and refuse a window their runtime cannot end.
pub(in crate::oracle::canonical) fn recognize_effect_duration(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<EffectDurationNode> {
    let mut state = EffectDurationState::Boundary;
    let mut duration = None;
    loop {
        state = match state {
            EffectDurationState::Boundary => {
                cursor.enter("duration.until-end-of-turn.boundary");
                match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
                    Some("until") => {
                        cursor.consume("until")?;
                        EffectDurationState::PointOrPossessor
                    }
                    Some("this") => {
                        cursor.consume("this")?;
                        duration = Some(EffectDurationNode::UntilEndOfCurrentTurn);
                        EffectDurationState::Unit
                    }
                    // CR 611.2b: `for as long as STATE`, a duration bounded
                    // by a watched state instead of a turn boundary.
                    Some("for") if source_control_duration_starts(cursor) => {
                        return recognize_condition_duration(cursor);
                    }
                    _ => {
                        return Err(cursor.fail(
                            "`this turn`, a duration beginning with `until`, or `for as long as`",
                        ));
                    }
                }
            }
            EffectDurationState::PointOrPossessor => {
                cursor.enter("duration.point-or-possessor");
                match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
                    Some("end") => {
                        cursor.consume("end")?;
                        duration = Some(EffectDurationNode::UntilEndOfCurrentTurn);
                        EffectDurationState::Relation
                    }
                    Some("your") => {
                        cursor.consume("your")?;
                        duration = Some(EffectDurationNode::UntilNextTurn {
                            player: super::LocalPlayerReference::Controller,
                        });
                        EffectDurationState::Next
                    }
                    // `until the beginning of your next upkeep` (CR 503.1):
                    // only an upkeep has a stated beginning here.
                    Some("the") if next_upkeep_beginning_starts(cursor) => {
                        cursor.consume_phrase(&["the", "beginning", "of", "your"])?;
                        duration = Some(EffectDurationNode::UntilNextUpkeep {
                            player: super::LocalPlayerReference::Controller,
                        });
                        EffectDurationState::Next
                    }
                    // `until SOURCE leaves the battlefield` as the window of
                    // a continuous effect (CR 611.2b): the effect lasts while
                    // that source object stays on the battlefield, the same
                    // watched window as `for as long as SOURCE remains on the
                    // battlefield`. A one-shot exile reads the same words as
                    // its returning event (`zone_change_until.rs`).
                    _ if source_departure_window_starts(cursor) => {
                        cursor.enter("duration.until-source-leaves.source");
                        let names = cursor.source_names().to_vec();
                        read_duration_source(cursor, &names, None)?;
                        cursor.enter("duration.until-source-leaves.event");
                        cursor.consume_phrase(&["leaves", "the", "battlefield"])?;
                        return Ok(EffectDurationNode::WhileSourceOnBattlefield);
                    }
                    _ => return Err(cursor.fail("`end` or the controller possessive `your`")),
                }
            }
            EffectDurationState::Relation => {
                cursor.enter("duration.until-end-of-turn.relation");
                cursor.consume("of")?;
                EffectDurationState::Unit
            }
            EffectDurationState::Next => {
                cursor.enter("duration.until-next-turn.next");
                cursor.consume("next")?;
                EffectDurationState::Unit
            }
            EffectDurationState::Unit => {
                cursor.enter("duration.until-end-of-turn.unit");
                duration = Some(read_duration_unit(cursor, duration)?);
                EffectDurationState::Complete
            }
            EffectDurationState::Complete => {
                cursor.enter("duration.complete");
                return cursor.require_value(duration, "a populated effect duration");
            }
        };
    }
}

/// Reads an effect duration a whole-turn consumer can end: `until end of
/// turn` / `this turn` or `until your next turn`. Consumers whose runtime
/// keeps only a turn lifetime read their window here, so a combat, upkeep or
/// watched window fails explicitly instead of reaching their lowering.
pub(in crate::oracle::canonical) fn recognize_whole_turn_duration(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<EffectDurationNode> {
    let duration = recognize_effect_duration(cursor)?;
    cursor.enter("duration.whole-turn");
    cursor.require(
        matches!(
            duration,
            EffectDurationNode::UntilEndOfCurrentTurn | EffectDurationNode::UntilNextTurn { .. }
        ),
        "a whole-turn duration (`until end of turn`, `this turn`, `until your next turn`)",
    )?;
    Ok(duration)
}

/// The unit closing a turn-structure duration. The window read so far
/// (`this` / `end of` → the current turn's end, `your next` → the
/// controller's next turn) is completed by its unit word:
///
/// - `turn` keeps that window;
/// - `combat` after `this` / `end of` is the end of this turn's combat
///   (CR 511.3);
/// - `upkeep` after `your next` is that player's next upkeep (CR 503.1).
///   `the beginning of your next` admits only `upkeep`.
fn read_duration_unit(
    cursor: &mut OracleTokenCursor<'_>,
    window: Option<EffectDurationNode>,
) -> MachineResult<EffectDurationNode> {
    let window = cursor.require_value(window, "a duration window before its unit")?;
    let unit = cursor.peek().map(str::to_ascii_lowercase);
    let completed = match (unit.as_deref(), window) {
        (Some("turn"), window @ EffectDurationNode::UntilEndOfCurrentTurn)
        | (Some("turn"), window @ EffectDurationNode::UntilNextTurn { .. }) => window,
        (Some("combat"), EffectDurationNode::UntilEndOfCurrentTurn) => {
            EffectDurationNode::UntilEndOfCombat
        }
        (Some("upkeep"), EffectDurationNode::UntilNextTurn { player })
        | (Some("upkeep"), EffectDurationNode::UntilNextUpkeep { player }) => {
            EffectDurationNode::UntilNextUpkeep { player }
        }
        (_, EffectDurationNode::UntilEndOfCurrentTurn) => {
            return Err(cursor.fail("the unit `turn` or `combat`"));
        }
        (_, EffectDurationNode::UntilNextUpkeep { .. }) => {
            return Err(cursor.fail("the unit `upkeep` after `the beginning of your next`"));
        }
        _ => return Err(cursor.fail("the unit `turn` or `upkeep`")),
    };
    let word = unit.unwrap_or_default();
    cursor.consume(&word)?;
    Ok(completed)
}

/// Whether `the beginning of your next upkeep` stands at the cursor, after
/// `until`. Lexical only.
fn next_upkeep_beginning_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    ["the", "beginning", "of", "your", "next", "upkeep"]
        .iter()
        .enumerate()
        .all(|(offset, word)| {
            cursor
                .peek_ahead(offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
}

/// Whether the preposed current-turn window `This turn,` stands at the
/// cursor (CR 611.2a): the sentence-initial form of a trailing `this turn`.
/// Lexical only; `this turn's`, `this turn` without its comma and `This
/// NOUN` (a source reference) are not it.
pub(in crate::oracle::canonical) fn preposed_this_turn_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("this"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("turn"))
        && cursor.peek_ahead(2) == Some(",")
}

/// Reads the preposed `This turn,` window and its comma: the duration that
/// ends with the cleanup step of the current turn (CR 514.2, 611.2a), the
/// same node a trailing `this turn` or `until end of turn` produces.
pub(in crate::oracle::canonical) fn recognize_preposed_this_turn(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<EffectDurationNode> {
    cursor.enter("duration.preposed-this-turn");
    cursor.require(
        preposed_this_turn_starts(cursor),
        "the preposed window `This turn,`",
    )?;
    cursor.consume_phrase(&["this", "turn", ","])?;
    Ok(EffectDurationNode::UntilEndOfCurrentTurn)
}

/// Whether the preposed window `During that turn,` stands at the cursor
/// (CR 500.7, 611.2a). Lexical only: which turn `that turn` names is
/// resolved by the program lowering, never guessed here.
pub(in crate::oracle::canonical) fn preposed_created_turn_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    ["during", "that", "turn"]
        .iter()
        .enumerate()
        .all(|(offset, word)| {
            cursor
                .peek_ahead(offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
        && cursor.peek_ahead(3) == Some(",")
}

/// Reads the preposed `During that turn,` window and its comma: the whole
/// extra turn an earlier action of the same program created. The program
/// lowering binds that antecedent and fails explicitly without one.
pub(in crate::oracle::canonical) fn recognize_preposed_created_turn(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<EffectDurationNode> {
    cursor.enter("duration.preposed-created-turn");
    cursor.require(
        preposed_created_turn_starts(cursor),
        "the preposed window `During that turn,`",
    )?;
    cursor.consume_phrase(&["during", "that", "turn", ","])?;
    Ok(EffectDurationNode::DuringCreatedTurn)
}

/// The token width of `for the rest|remainder of the game` at the cursor
/// (CR 611.2a), without consuming. Lexical only.
pub(in crate::oracle::canonical) fn rest_of_game_width(
    cursor: &OracleTokenCursor<'_>,
) -> Option<usize> {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    (word(0, "for")
        && word(1, "the")
        && (word(2, "rest") || word(2, "remainder"))
        && word(3, "of")
        && word(4, "the")
        && word(5, "game"))
    .then_some(6)
}

/// Reads `for the rest|remainder of the game`: a lifetime that lasts as long
/// as the game (CR 611.2a). The consumer decides whether its rule can last
/// that long; the node it maps to is its own.
pub(in crate::oracle::canonical) fn recognize_rest_of_game(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<()> {
    cursor.enter("duration.rest-of-game");
    cursor.require(
        rest_of_game_width(cursor).is_some(),
        "`for the rest of the game` or `for the remainder of the game`",
    )?;
    let noun = if cursor
        .peek_ahead(2)
        .is_some_and(|raw| raw.eq_ignore_ascii_case("remainder"))
    {
        "remainder"
    } else {
        "rest"
    };
    cursor.consume_phrase(&["for", "the", noun, "of", "the", "game"])
}

/// The lifetime adverbs of a continuous change, written between the subject
/// and its verb. `perpetually` (Alchemy digital rules) is the one such
/// adverb: the change belongs to the card and follows it across zone
/// changes. It is a duration of the same slot as `until end of turn`, so
/// one clause states at most one of them.
const LIFETIME_ADVERBS: &[(&str, EffectDurationNode)] =
    &[("perpetually", EffectDurationNode::Perpetual)];

/// Whether a pre-verb lifetime adverb stands at the cursor. Lexical only: it
/// commits nothing, and the subject before it decides whether its predicate
/// can bear a lifetime.
pub(in crate::oracle::canonical) fn lifetime_adverb_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    lifetime_adverb_at(cursor, 0).is_some()
}

/// The lifetime adverb `offset` tokens ahead, if one stands there.
pub(in crate::oracle::canonical) fn lifetime_adverb_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<EffectDurationNode> {
    let raw = cursor.peek_ahead(offset)?;
    LIFETIME_ADVERBS
        .iter()
        .find(|(word, _)| raw.eq_ignore_ascii_case(word))
        .map(|(_, duration)| duration.clone())
}

/// Reads the pre-verb lifetime adverb (`SUBJECT perpetually VERBs ...`) as
/// the clause's duration. `supplied` is a duration the clause already has (a
/// sentence-level preposed window, or the lifetime the chain's first
/// predicate stated): a different one is a conflict, the same one restated
/// before a coordinated verb (`gets +1/+1 and perpetually gains ...`) is
/// the same lifetime.
pub(in crate::oracle::canonical) fn recognize_lifetime_adverb(
    cursor: &mut OracleTokenCursor<'_>,
    supplied: Option<&EffectDurationNode>,
) -> MachineResult<EffectDurationNode> {
    cursor.enter("duration.lifetime-adverb");
    let lifetime = lifetime_adverb_at(cursor, 0)
        .ok_or_else(|| cursor.fail("a lifetime adverb (`perpetually`)"))?;
    cursor.require(
        supplied.is_none_or(|supplied| *supplied == lifetime),
        "one duration for the clause: no lifetime adverb under another window",
    )?;
    cursor.advance_to(cursor.position() + 1)?;
    cursor.enter("duration.lifetime-adverb.verb");
    // A lifetime is never stated twice in a row, nor ends a clause.
    cursor.require(
        cursor.peek().is_some_and(|raw| {
            !matches!(raw, "." | ";" | ",") && lifetime_adverb_at(cursor, 0).is_none()
        }),
        "the verb the lifetime adverb scopes",
    )?;
    Ok(lifetime)
}

/// The lemmas whose change a lifetime can scope: the characteristic, stat
/// and ability verbs (`gets`, `gains`, `becomes`, `loses`, the stative
/// `has`), in either finite number. Lexical lookahead after the adverb; the
/// predicate frame proves the clause.
const LIFETIME_PREDICATE_LEMMAS: &[super::VerbLemma] = &[
    super::VerbLemma::Get,
    super::VerbLemma::Gain,
    super::VerbLemma::Become,
    super::VerbLemma::Lose,
    super::VerbLemma::Have,
];

/// Whether a verb a lifetime can scope stands at the cursor (after the
/// adverb was read).
pub(in crate::oracle::canonical) fn lifetime_predicate_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    use super::{VerbForm, is_verb_form};
    cursor.peek().is_some_and(|raw| {
        LIFETIME_PREDICATE_LEMMAS.iter().any(|lemma| {
            is_verb_form(raw, *lemma, VerbForm::ThirdPersonSingular)
                || is_verb_form(raw, *lemma, VerbForm::Base)
        })
    })
}

/// The permission-window superset of `recognize_effect_duration`: it also reads
/// `until [the] end of your next turn`. A parent that needs the wider window asks
/// for it explicitly; no existing reader changes its accepted language.
pub(in crate::oracle::canonical) fn recognize_play_window_duration(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<EffectDurationNode> {
    cursor.enter("duration.play-window.boundary");
    let checkpoint = cursor.checkpoint();
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("until"))
    {
        cursor.consume("until")?;
        let article = cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("the"));
        if article {
            cursor.consume("the")?;
        }
        if cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("end"))
        {
            cursor.consume_phrase(&["end", "of"])?;
            cursor.enter("duration.play-window.possessor");
            if cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("your"))
            {
                cursor.consume_phrase(&["your", "next", "turn"])?;
                return Ok(EffectDurationNode::UntilEndOfNextTurn {
                    player: super::LocalPlayerReference::Controller,
                });
            }
            if cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("combat"))
            {
                cursor.consume("combat")?;
                return Ok(EffectDurationNode::UntilEndOfCombat);
            }
            cursor.consume("turn")?;
            return Ok(EffectDurationNode::UntilEndOfCurrentTurn);
        }
        cursor.rollback(checkpoint);
    }
    recognize_effect_duration(cursor)
}

/// A continuous-effect action owns exactly one duration. A sentence-level
/// preposed duration (`Until end of turn, X and Y.`, CR 611.2a) is supplied by
/// the enclosing sequence and replaces the trailing reader; a second trailing
/// duration on the same action is a conflict and is rejected.
pub(in crate::oracle::canonical) fn recognize_trailing_or_supplied_duration(
    cursor: &mut OracleTokenCursor<'_>,
    supplied: Option<&EffectDurationNode>,
) -> MachineResult<EffectDurationNode> {
    match supplied {
        Some(duration) => {
            cursor.require(
                !effect_duration_starts(cursor),
                "no second duration after a sentence-level preposed duration",
            )?;
            Ok(duration.clone())
        }
        // A clause that ends without a duration states none: the effect
        // lasts indefinitely (CR 611.2a). Each lowering decides whether its
        // primitive has an indefinite form.
        None if cursor
            .peek()
            .is_none_or(|raw| matches!(raw, "." | ";" | "(")) =>
        {
            cursor.enter("duration.indefinite");
            Ok(EffectDurationNode::Indefinite)
        }
        None => recognize_effect_duration(cursor),
    }
}

/// The trailing duration of the first predicate of a verb chain (`target
/// creature gets -2/-0 and loses flying until end of turn`, CR 611.2a): one
/// trailing duration scopes every coordinated predicate of the same
/// subject. At `and` followed by a chained `lose` or `become` predicate the
/// first predicate states no duration of its own yet: it is read as
/// indefinite here and the sequence gives it the chain's trailing duration
/// once the chained predicate has read it (a chain that ends without one
/// stays indefinite, CR 611.2a). Anywhere else this is
/// `recognize_trailing_or_supplied_duration`.
pub(in crate::oracle::canonical) fn recognize_chainable_trailing_duration(
    cursor: &mut OracleTokenCursor<'_>,
    supplied: Option<&EffectDurationNode>,
) -> MachineResult<EffectDurationNode> {
    if supplied.is_none() && chained_predicate_follows(cursor) {
        cursor.enter("duration.verb-chain.deferred");
        return Ok(EffectDurationNode::Indefinite);
    }
    recognize_trailing_or_supplied_duration(cursor, supplied)
}

/// `and` followed by a third-person `loses` / `becomes` / `has` (or the base
/// form after a plural subject) continuing the same subject. The stative
/// `has` is a grant only with a stated window (`gets +2/+2 and has trample
/// for as long as this creature remains tapped`); the grant reader refuses
/// it without one.
pub(in crate::oracle::canonical) fn chained_predicate_follows(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    use super::{VerbForm, VerbLemma, is_verb_form};
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("and"))
        && cursor.peek_ahead(1).is_some_and(|raw| {
            [VerbLemma::Lose, VerbLemma::Become].iter().any(|lemma| {
                is_verb_form(raw, *lemma, VerbForm::ThirdPersonSingular)
                    || is_verb_form(raw, *lemma, VerbForm::Base)
            })
        })
        || (cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("and"))
            && super::stative_grant_window_follows(cursor, 1))
        // `get +2/+0 and gain all creature types until end of turn`: the
        // chained subtype change (CR 205.3m) states the chain's duration.
        || (cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("and"))
            && super::become_types::creature_types_gain_at(cursor, 1))
}

/// Whether the cursor stands on a written duration introducer that excludes
/// a second, sentence-level one: `until` or `for as long as`. Lexical only;
/// it commits nothing and says nothing about the window being supported.
pub(in crate::oracle::canonical) fn effect_duration_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("until"))
        || source_control_duration_starts(cursor)
}

/// `for as long as STATE` as an effect duration (CR 611.2b). The state is
/// one of the ability source's observable states, read by the shared
/// source-state grammar (`you control SOURCE`, `SOURCE remains tapped`,
/// `SOURCE remains on the battlefield`); the source is the shared current-
/// object reference resolved against the names the parent published on the
/// cursor. The one state of the affected object read here is a counter on
/// it (`it has a flood counter on it`, `recognize_affected_counter_duration`).
/// Any other state of another object (`it remains exiled`) is not a watched
/// window: it fails with its own state instead of being read as one.
pub(in crate::oracle::canonical) fn recognize_condition_duration(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<EffectDurationNode> {
    if affected_counter_duration_starts(cursor) {
        return recognize_affected_counter_duration(cursor);
    }
    cursor.enter("duration.while-condition.subject");
    let subject = cursor.peek_ahead(4).map(str::to_ascii_lowercase);
    let names = cursor.source_names().to_vec();
    let source_subject = matches!(subject.as_deref(), Some("you" | "this"))
        || names
            .iter()
            .any(|link| link.token_start == cursor.position() + 4);
    if !source_subject {
        cursor.consume_phrase(&["for", "as", "long", "as"])?;
        return Err(cursor.fail(
            "the ability's own source as the watched object (`you control SOURCE`, `SOURCE remains tapped|on the battlefield`)",
        ));
    }
    recognize_source_state_duration(cursor, &names, None).map(SourceStateDuration::effect_duration)
}

/// `SOURCE leaves the battlefield` after `until`: the source is `this NOUN`
/// or a name the parent linked to the source. Lexical lookahead only; the
/// shared source reference proves it.
fn source_departure_window_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let names = cursor.source_names();
    let source_width = if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("this"))
    {
        Some(2)
    } else {
        names
            .iter()
            .find(|link| link.token_start == cursor.position())
            .map(|link| link.token_end.saturating_sub(link.token_start))
    };
    source_width.is_some_and(|width| {
        cursor
            .peek_ahead(width)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("leaves"))
    })
}

/// `for as long as it|that NOUN has` at the cursor: a state of the affected
/// object rather than of the source. Lexical lookahead only.
fn affected_counter_duration_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    let word = |offset: usize, expected: &str| {
        cursor
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
    };
    source_control_duration_starts(cursor)
        && ((word(4, "it") && word(5, "has")) || (word(4, "that") && word(6, "has")))
}

/// `for as long as it|that NOUN has a|an COUNTER counter on it` (CR 611.2b,
/// 122.1): the affected object keeps at least one counter of that kind. The
/// written object is an anaphor (`it`, or `that` and a registered object
/// nominal), never a new object: the consumer watches the object its effect
/// changes, and a preposed window is checked against the clause it scopes
/// (`sequence.rs`). The counter name is the shared opaque counter reader's.
fn recognize_affected_counter_duration(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<EffectDurationNode> {
    cursor.enter("duration.while-affected-object.introducer");
    cursor.consume_phrase(&["for", "as", "long", "as"])?;
    cursor.enter("duration.while-affected-object.subject");
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("it"))
    {
        cursor.consume("it")?;
    } else {
        cursor.consume("that")?;
        cursor.enter("duration.while-affected-object.nominal");
        cursor.require(
            cursor.peek_token().is_some_and(|token| {
                token.token_type != "possessiveTypeWord"
                    && crate::oracle::characteristic_vocabulary::lookup_object_selector_lexeme(
                        &token.raw,
                    )
                    .is_some()
            }),
            "a registered object nominal naming the affected object (`that creature`)",
        )?;
        cursor.advance_to(cursor.position() + 1)?;
    }
    cursor.enter("duration.while-affected-object.state");
    cursor.consume("has")?;
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("an"))
    {
        cursor.consume("an")?;
    } else {
        cursor.consume("a")?;
    }
    cursor.enter("duration.while-affected-object.counter");
    let counter = super::recognize_counter_name(cursor)?;
    cursor.consume("counter")?;
    cursor.enter("duration.while-affected-object.location");
    cursor.consume_phrase(&["on", "it"])?;
    Ok(EffectDurationNode::WhileAffectedObjectHasCounter(counter))
}

/// Whether the cursor stands on `for as long as`.
pub(in crate::oracle::canonical) fn source_control_duration_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    ["for", "as", "long", "as"]
        .iter()
        .enumerate()
        .all(|(offset, word)| {
            cursor
                .peek_ahead(offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
}

/// Reads `for as long as you control SOURCE` (CR 611.2b). The source is
/// the shared current-object reference; other `for as long as` conditions
/// remain unsupported with a structured failure.
pub(in crate::oracle::canonical) fn recognize_source_control_duration(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[crate::oracle::syntax::ResolvedNameLink],
    name_failure: Option<&crate::oracle::syntax::NameResolutionFailure>,
) -> MachineResult<EffectDurationNode> {
    cursor.enter("duration.while-source-controlled.introducer");
    cursor.consume_phrase(&["for", "as", "long", "as"])?;
    cursor.enter("duration.while-source-controlled.condition");
    cursor.consume_phrase(&["you", "control"])?;
    cursor.enter("duration.while-source-controlled.source");
    let source = super::recognize_source_reference(cursor, name_links, name_failure)?;
    cursor.require(
        source == super::LocalObjectReference::SourceSelf,
        "the current source object",
    )?;
    Ok(EffectDurationNode::WhileSourceControlled)
}

/// What a `for as long as` duration watches about the ability's own source
/// (CR 611.2b). The effect ends the first time the state stops holding and
/// never starts if it does not hold when the effect would begin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum SourceStateDuration {
    /// `for as long as you control SOURCE`.
    Controlled,
    /// `for as long as SOURCE remains tapped`.
    RemainsTapped,
    /// `for as long as SOURCE remains on the battlefield`.
    RemainsOnBattlefield,
}

/// `for as long as (you control SOURCE | SOURCE remains (tapped | on the
/// battlefield))`. The source is the shared current-object reference; the
/// state is one of the source's own observable states. Any other condition
/// (`that creature has a counter on it`, `it remains exiled`) fails here with
/// a structured state instead of being read as a different duration.
pub(in crate::oracle::canonical) fn recognize_source_state_duration(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[crate::oracle::syntax::ResolvedNameLink],
    name_failure: Option<&crate::oracle::syntax::NameResolutionFailure>,
) -> MachineResult<SourceStateDuration> {
    cursor.enter("duration.while-source.introducer");
    cursor.consume_phrase(&["for", "as", "long", "as"])?;
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("you"))
    {
        cursor.enter("duration.while-source-controlled.condition");
        cursor.consume_phrase(&["you", "control"])?;
        read_duration_source(cursor, name_links, name_failure)?;
        return Ok(SourceStateDuration::Controlled);
    }
    read_source_remains_state(cursor, name_links, name_failure)
}

/// `SOURCE remains (tapped | on the battlefield)` after its introducer.
fn read_source_remains_state(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[crate::oracle::syntax::ResolvedNameLink],
    name_failure: Option<&crate::oracle::syntax::NameResolutionFailure>,
) -> MachineResult<SourceStateDuration> {
    cursor.enter("duration.while-source.source");
    read_duration_source(cursor, name_links, name_failure)?;
    cursor.enter("duration.while-source.state");
    cursor.consume("remains")?;
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("tapped"))
    {
        cursor.consume("tapped")?;
        return Ok(SourceStateDuration::RemainsTapped);
    }
    cursor.consume_phrase(&["on", "the", "battlefield"])?;
    Ok(SourceStateDuration::RemainsOnBattlefield)
}

/// `for as long as STATE [and STATE]` over the ability's own source (CR
/// 611.2b): one watched source state, or the conjunction of a control state
/// and a remains state (`for as long as you control SOURCE and SOURCE
/// remains tapped`). The conjoined window ends the first time any of its
/// states stops holding (`EffectDurationNode::WhileAll`). A second state of
/// the same kind, or a conjunct the shared source-state grammar does not
/// read, fails here instead of being dropped.
pub(in crate::oracle::canonical) fn recognize_source_state_window(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[crate::oracle::syntax::ResolvedNameLink],
    name_failure: Option<&crate::oracle::syntax::NameResolutionFailure>,
) -> MachineResult<EffectDurationNode> {
    let first = recognize_source_state_duration(cursor, name_links, name_failure)?;
    if first != SourceStateDuration::Controlled || !source_remains_conjunct_follows(cursor) {
        return Ok(first.effect_duration());
    }
    cursor.enter("duration.while-source.conjunction");
    cursor.consume("and")?;
    let second = read_source_remains_state(cursor, name_links, name_failure)?;
    Ok(EffectDurationNode::WhileAll(vec![
        first.effect_duration(),
        second.effect_duration(),
    ]))
}

/// `and SOURCE remains` at the cursor, with the source written as `this
/// NOUN` or a name the parent linked to the source. Lexical lookahead only;
/// the shared source reference proves it.
fn source_remains_conjunct_follows(cursor: &OracleTokenCursor<'_>) -> bool {
    if !cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("and"))
    {
        return false;
    }
    let start = cursor.position() + 1;
    let width = if cursor
        .peek_ahead(1)
        .is_some_and(|raw| raw.eq_ignore_ascii_case("this"))
    {
        Some(2)
    } else {
        cursor
            .source_names()
            .iter()
            .find(|link| link.token_start == start)
            .map(|link| link.token_end.saturating_sub(link.token_start))
    };
    width.is_some_and(|width| {
        cursor
            .peek_ahead(1 + width)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("remains"))
    })
}

impl SourceStateDuration {
    /// The continuous-effect duration of this window.
    pub(in crate::oracle::canonical) fn effect_duration(self) -> EffectDurationNode {
        match self {
            Self::Controlled => EffectDurationNode::WhileSourceControlled,
            Self::RemainsTapped => EffectDurationNode::WhileSourceTapped,
            Self::RemainsOnBattlefield => EffectDurationNode::WhileSourceOnBattlefield,
        }
    }
}

fn read_duration_source(
    cursor: &mut OracleTokenCursor<'_>,
    name_links: &[crate::oracle::syntax::ResolvedNameLink],
    name_failure: Option<&crate::oracle::syntax::NameResolutionFailure>,
) -> MachineResult<()> {
    cursor.enter("duration.while-source.source");
    let source = super::recognize_source_reference(cursor, name_links, name_failure)?;
    cursor.require(
        source == super::LocalObjectReference::SourceSelf,
        "the current source object",
    )
}

#[cfg(test)]
#[path = "duration_tests.rs"]
mod tests;
