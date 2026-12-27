//! Program control over bound sets and repeated processes (CR 608.2c).
//!
//! ```text
//! PlayerIteration := "for" "each" Population ","            BODY "."
//! Population      := "player" | "opponent" | "other" "player"
//! MemberIteration := "for" "each" "of" SetAnaphor ","       BODY "."
//! CollectionIteration := "for" "each" ObjectQuery ","       BODY "."
//!                        (BODY names the member: `that NOUN`, or
//!                         its subject is `its controller|owner`)
//! SetAnaphor      := "them" | "those" NOUN-PHRASE
//! RepeatProcess   := "repeat" "this" "process" [Bound]
//!                  | "repeat" "the" "following" "process" Amount "times"
//! Bound           := "once" | "twice" | Amount "more" "times" | "any" "number" "of" "times"
//! ```
//!
//! The introducers are structural: the sequence owns the sentence whose
//! actions form the body, and the body's references (`that player`,
//! `that opponent`, `they`, `that creature`, `it`) name the member being
//! iterated. Each frame is a typed range of the program; the lowering wraps
//! the range into the shared `forEachPlayer` / `forEachObject` loops. A
//! repeated process is an ordinary instruction of the program whose
//! performance asks the runtime to perform the process again; the process
//! itself is the program read before it, never guessed from the text.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    ActionResultReference, NumericExpression, ObjectPredicate, ObjectQueryNode,
    ObjectSubjectAntecedent, PermanentCountMeasure, PermanentEffectReference, TargetBinding,
    TargetSelector,
};

/// The population a `For each PLAYER,` frame iterates in turn order
/// (CR 101.4, 102.2, 102.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum IterationPopulation {
    /// `each player`: every player still in the game.
    Players,
    /// `each opponent`: the opponents of the ability's controller.
    Opponents,
    /// `each other player`: every player but the ability's controller.
    OtherPlayers,
    /// `each other player` after an event that records one player
    /// (`Whenever a player casts ..., for each other player, ...`): every
    /// player but the event's player (CR 102.1, 603.2).
    PlayersOtherThanEventPlayer,
}

/// What one iteration frame ranges over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum IterationDomain {
    /// `For each opponent, ...`: the body names the member as `that
    /// player`, `that opponent` or `they`.
    Players(IterationPopulation),
    /// `For each of them, ...` / `For each of those creatures, ...`: the
    /// objects one plural target slot of the program declared (CR 115.1).
    /// The body names the member as `that creature` or `it`.
    DeclaredObjects(TargetBinding),
    /// `For each creature token you control, create a token that's a copy
    /// of that creature.`: the battlefield permanents a query denotes as
    /// the frame begins (CR 608.2c). The body names the member as `that
    /// NOUN`, read through the loop variable `member` (the program position
    /// the frame was opened at, kept when the frame is shifted so the
    /// member's binding stays the one its readers were given).
    Collection {
        member: usize,
        objects: super::ObjectQueryNode,
        exclude_source: bool,
    },
}

/// One distributive frame over the actions `first_effect..end_effect` of a
/// program: the body sentence is performed once per member, in turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct IterationFrameNode {
    pub first_effect: usize,
    pub end_effect: usize,
    pub domain: IterationDomain,
}

impl IterationFrameNode {
    /// The same frame over a sequence whose actions are shifted by `offset`.
    pub(in crate::oracle::canonical) fn shifted(self, offset: usize) -> Self {
        let domain = match self.domain {
            IterationDomain::DeclaredObjects(binding) => {
                IterationDomain::DeclaredObjects(TargetBinding {
                    effect_index: binding.effect_index + offset,
                    ..binding
                })
            }
            players => players,
        };
        Self {
            first_effect: self.first_effect + offset,
            end_effect: self.end_effect + offset,
            domain,
        }
    }
}

/// The index space of a collection iteration's loop variable: the member
/// of `For each OBJECTS,` is read as the one object of the frame, keyed
/// `ITERATION_MEMBER_OFFSET + member`, disjoint from every action index and
/// from the outcome producer space (`PRIOR_STEP_RESULT_OFFSET`). It is
/// lowered directly to the loop's binding (`iteration_member_binding`).
pub(in crate::oracle::canonical) const ITERATION_MEMBER_OFFSET: usize = 1 << 22;

/// The index space of the plural result of a battlefield move: `Return all
/// artifact cards from your graveyard to the battlefield. They gain haste`.
/// Every permanent the move put onto the battlefield is a new object (CR
/// 400.7) the move itself finds; the card lowering binds them all under the
/// program's one moved-onto-battlefield binding. Disjoint from every action
/// index, from the outcome producer space and from loop variables.
pub(in crate::oracle::canonical) const MOVED_ONTO_BATTLEFIELD_SET: usize = 1 << 21;

/// The plural reference to every permanent the preceding move put onto the
/// battlefield.
pub(in crate::oracle::canonical) fn moved_onto_battlefield_set_reference()
-> PermanentEffectReference {
    PermanentEffectReference::ActionResult(ActionResultReference {
        effect_index: MOVED_ONTO_BATTLEFIELD_SET,
        permanent: true,
    })
}

/// The index space of the objects an action on a battlefield collection
/// acted on (`Gain control of all creatures target opponent controls until
/// end of turn. Untap those creatures.`, CR 608.2c): the collection as the
/// action at `AFFECTED_COLLECTION_OFFSET + i` found it, recorded once as
/// that action begins. The action may change what its own query tests (a
/// gain of control changes the controller a `target opponent controls`
/// query reads, CR 108.4), so a later `those creatures` names the recorded
/// members, never the query read again. Disjoint from every action index
/// (below `1 << 20`), from the outcome producer space
/// (`PRIOR_STEP_RESULT_OFFSET`, up to `1 << 21`), from the moved and
/// event sets (`1 << 21`, `(1 << 21) + 1`) and from loop variables
/// (`ITERATION_MEMBER_OFFSET`).
pub(in crate::oracle::canonical) const AFFECTED_COLLECTION_OFFSET: usize = 3 << 20;

/// The plural reference to the members of the collection action
/// `effect_index` acted on.
pub(in crate::oracle::canonical) fn affected_collection_reference(
    effect_index: usize,
) -> PermanentEffectReference {
    PermanentEffectReference::ActionResult(ActionResultReference {
        effect_index: AFFECTED_COLLECTION_OFFSET + effect_index,
        permanent: true,
    })
}

/// The producing action a reference names, when it is the recorded members
/// of a collection an action acted on (`affected_collection_reference`).
pub(in crate::oracle::canonical) fn affected_collection_producer(
    reference: PermanentEffectReference,
) -> Option<usize> {
    match reference {
        PermanentEffectReference::ActionResult(result) => result
            .effect_index
            .checked_sub(AFFECTED_COLLECTION_OFFSET)
            .filter(|producer| *producer < ITERATION_MEMBER_OFFSET - AFFECTED_COLLECTION_OFFSET),
        _ => None,
    }
}

/// The singular reference the body of a collection iteration reads for its
/// member: a battlefield permanent while the pass is performed.
pub(in crate::oracle::canonical) fn collection_member_reference(
    member: usize,
) -> PermanentEffectReference {
    PermanentEffectReference::ActionResult(ActionResultReference {
        effect_index: ITERATION_MEMBER_OFFSET + member,
        permanent: true,
    })
}

/// The loop variable a reference names, when it is the member of a
/// collection iteration.
pub(in crate::oracle::canonical) fn iteration_member_of(
    reference: PermanentEffectReference,
) -> Option<usize> {
    match reference {
        PermanentEffectReference::ActionResult(result) => {
            result.effect_index.checked_sub(ITERATION_MEMBER_OFFSET)
        }
        _ => None,
    }
}

/// The runtime binding a collection iteration rebinds to each member in
/// turn (`forEachObject.bind`).
pub(in crate::oracle::canonical) fn iteration_member_binding(member: usize) -> String {
    format!("iteratedMember{member}")
}

/// Whether the sentence at the cursor names the member of an iteration
/// over objects of `predicate` with a demonstrative nominal (`that
/// creature`, `that creature's toughness`, `that permanent`) or as the
/// object a token copies (`a copy of it`). Lexical
/// lookahead over the one sentence (outside quoted abilities); it proves no
/// binding: the body's reference resolver binds the member.
fn sentence_names_member(cursor: &OracleTokenCursor<'_>, predicate: &ObjectPredicate) -> bool {
    // `For each creature, its controller sacrifices it ...`: the body's
    // performer is the member's player (CR 108.3, 109.4), so the possessive
    // `its` of the subject can only name the member being iterated.
    if member_player_performer_at(cursor) {
        return true;
    }
    let mut quoted = false;
    let mut offset = 0;
    while let Some(raw) = cursor.peek_ahead(offset) {
        match raw {
            "\"" => quoted = !quoted,
            "\u{201C}" => quoted = true,
            "\u{201D}" => quoted = false,
            "." if !quoted => return false,
            _ if !quoted && raw.eq_ignore_ascii_case("that") => {
                if cursor
                    .peek_ahead(offset + 1)
                    .is_some_and(|noun| super::member_nominal_names(noun, predicate))
                {
                    return true;
                }
            }
            // `For each token you control that entered this turn, create a
            // token that's a copy of it.`: the copied object is the member.
            _ if !quoted
                && (raw.eq_ignore_ascii_case("copy") || raw.eq_ignore_ascii_case("copies"))
                && word_at(cursor, offset + 1, "of")
                && word_at(cursor, offset + 2, "it") =>
            {
                return true;
            }
            _ => {}
        }
        offset += 1;
    }
    false
}

/// `its controller|owner` heading the body of a preposed `For each
/// OBJECTS,` (`For each creature, its controller sacrifices ...`, `For each
/// attacking creature, its owner puts it ...`): the subject of the body is
/// the player related to the member. Lexical lookahead only; the shared
/// object-related player reader binds the member once the frame installs it
/// (`install_collection_member`).
fn member_player_performer_at(cursor: &OracleTokenCursor<'_>) -> bool {
    word_at(cursor, 0, "its") && (word_at(cursor, 1, "controller") || word_at(cursor, 1, "owner"))
}

/// The frame of a preposed `For each OBJECTS,` whose sentence names its
/// member (CR 608.2c): the count it read is a count of battlefield
/// permanents, iterated one pass per object instead of scaling the
/// sentence's action. Any other count, or a sentence that never names the
/// member, stays the preposed multiplier.
pub(in crate::oracle::canonical) fn collection_iteration_domain(
    cursor: &OracleTokenCursor<'_>,
    count: &NumericExpression,
    member: usize,
) -> Option<IterationDomain> {
    let NumericExpression::PermanentCount(count) = count else {
        return None;
    };
    if count.measure != PermanentCountMeasure::Objects {
        return None;
    }
    let objects = ObjectQueryNode {
        predicate: count.predicate.clone(),
        controller: count.controller,
        exclude_source: count.exclude_source,
    };
    (objects.denotes_battlefield_permanents() && sentence_names_member(cursor, &objects.predicate))
        .then(|| IterationDomain::Collection {
            member,
            objects,
            exclude_source: count.exclude_source,
        })
}

/// The binding environment of an action inside `For each OBJECTS, ...`:
/// the member is the nearest singular object antecedent of the body (`that
/// creature`, `it`, `its power`), registered with the iterated query as its
/// selector; no object an earlier action selected or moved is nearer.
pub(in crate::oracle::canonical) fn install_collection_member(
    cursor: &mut OracleTokenCursor<'_>,
    domain: &IterationDomain,
) {
    let IterationDomain::Collection {
        member, objects, ..
    } = domain
    else {
        return;
    };
    let mut environment = super::installed_binding_environment(cursor);
    environment.object = Some(ObjectSubjectAntecedent {
        reference: collection_member_reference(*member),
        selector: Some(TargetSelector::Object(objects.predicate.clone())),
    });
    environment.object_producer = Some(super::ObjectProducer::IterationMember);
    environment.local_object_scope = true;
    environment.result_object = None;
    cursor.replace_binding_environment(Some(std::sync::Arc::new(environment)));
}

/// Which process a repetition names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum RepeatedProcess {
    /// `repeat this process`: the program read before the instruction,
    /// performed again while this instruction is reached. `additional`
    /// bounds the extra performances (`once`, `X more times`); without a
    /// bound only the program's own conditions end the repetition.
    Preceding {
        additional: Option<NumericExpression>,
    },
    /// `repeat the following process N times`: the rest of the program,
    /// performed `times` times in a row.
    Following { times: NumericExpression },
}

/// The instruction `repeat this process` (CR 608.2c): a step of the
/// program, so a conditional or an outcome connector may govern it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct RepeatProcessNode {
    pub process: RepeatedProcess,
    /// `until A or B have been put into their graveyard this way[,
    /// whichever comes first]`: the stop of the repetition, read after
    /// every performance over what all performances so far put there.
    pub until: Option<RepeatUntilNode>,
}

/// One stop of a repetition, counted over the cards the process put into
/// the zone so far (CR 608.2c): `a creature card` (at least one card the
/// query admits) or `X cards` (at least that many cards).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum RepeatStopNode {
    Matching(ObjectPredicate),
    Count(NumericExpression),
}

/// `until STOP [or STOP] have|has been put into POSSESSOR graveyard this
/// way`: the stops, any one of which ends the repetition (`whichever comes
/// first`), over the cards the repeated process put into a graveyard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct RepeatUntilNode {
    pub stops: Vec<RepeatStopNode>,
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

/// The population and token width of `for each opponent|player|other
/// player ,` at the cursor. Lexical lookahead only.
pub(in crate::oracle::canonical) fn player_iteration_population_at(
    cursor: &OracleTokenCursor<'_>,
) -> Option<(IterationPopulation, usize)> {
    if !(word_at(cursor, 0, "for") && word_at(cursor, 1, "each")) {
        return None;
    }
    let (population, width) = if word_at(cursor, 2, "opponent") {
        (IterationPopulation::Opponents, 3)
    } else if word_at(cursor, 2, "player") {
        (IterationPopulation::Players, 3)
    } else if word_at(cursor, 2, "other") && word_at(cursor, 3, "player") {
        (IterationPopulation::OtherPlayers, 4)
    } else {
        return None;
    };
    word_at(cursor, width, ",").then_some((population, width + 1))
}

/// Reads `for each opponent|player|other player ,` and returns the
/// population; the parent owns the body sentence that follows.
pub(in crate::oracle::canonical) fn recognize_player_iteration_introducer(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<IterationPopulation> {
    cursor.enter("sequence.for-each-player.population");
    let (population, width) = player_iteration_population_at(cursor)
        .ok_or_else(|| cursor.fail("`for each player|opponent|other player ,`"))?;
    // `each other player` names the complement of the event's player when
    // the enclosing trigger binds one (the shared `each other player`
    // population reader), otherwise of the ability's controller.
    let population = match population {
        IterationPopulation::OtherPlayers => match super::each_other_player_population(cursor) {
            (super::PlayerSetReferenceNode::PlayersOtherThanEventPlayer, _) => {
                IterationPopulation::PlayersOtherThanEventPlayer
            }
            _ => IterationPopulation::OtherPlayers,
        },
        population => population,
    };
    let end = cursor.position() + width - 1;
    cursor.advance_to(end)?;
    cursor.enter("sequence.for-each-player.separator");
    cursor.consume(",")?;
    Ok(population)
}

/// `for each of them|those ... ,` at the cursor: the partitive determiner
/// over a set the program bound. Lexical lookahead only.
pub(in crate::oracle::canonical) fn member_iteration_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    word_at(cursor, 0, "for")
        && word_at(cursor, 1, "each")
        && word_at(cursor, 2, "of")
        && (word_at(cursor, 3, "them") || word_at(cursor, 3, "those"))
}

/// The set anaphor a member iteration names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum IteratedSetAnaphor {
    /// `them`: the set itself.
    Pronoun,
    /// `those NOUNS`: the set, asserted to have the nominal's predicate.
    Nominal(super::ObjectPredicate),
}

/// Reads `for each of them|those NOUNS ,`. The set is resolved by the parent
/// against the program's bound set; this child only reads the anaphor.
pub(in crate::oracle::canonical) fn recognize_member_iteration_introducer(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<IteratedSetAnaphor> {
    cursor.enter("sequence.for-each-member.partitive");
    cursor.consume_phrase(&["for", "each", "of"])?;
    cursor.enter("sequence.for-each-member.set");
    let anaphor = if word_at(cursor, 0, "them") {
        cursor.consume("them")?;
        IteratedSetAnaphor::Pronoun
    } else {
        cursor.consume("those")?;
        // The nominal ends at the introducer's comma.
        let end = (0..)
            .take_while(|offset| cursor.peek_ahead(*offset).is_some())
            .find(|offset| cursor.peek_ahead(*offset) == Some(","))
            .map(|offset| cursor.position() + offset)
            .ok_or_else(|| cursor.fail("a comma closing the iterated set"))?;
        cursor.enter("sequence.for-each-member.nominal");
        let query = cursor.bounded(end, super::recognize_object_query)?;
        cursor.require(
            query.controller.is_none(),
            "an unscoped nominal restating the iterated set",
        )?;
        IteratedSetAnaphor::Nominal(query.predicate)
    };
    cursor.enter("sequence.for-each-member.separator");
    cursor.consume(",")?;
    Ok(anaphor)
}

/// True when `asserted` names objects the declared selector's predicate
/// guarantees: the same predicate, or one operand of its intersection.
pub(in crate::oracle::canonical) fn nominal_restates_selector(
    selector: &super::TargetSelector,
    asserted: &super::ObjectPredicate,
) -> bool {
    fn contains(container: &super::ObjectPredicate, member: &super::ObjectPredicate) -> bool {
        container == member
            || matches!(
                container,
                super::ObjectPredicate::Intersection(operands)
                    if operands.iter().any(|operand| contains(operand, member))
            )
    }
    match selector {
        super::TargetSelector::Object(predicate)
        | super::TargetSelector::ControlledObject { predicate, .. } => {
            contains(predicate, asserted)
        }
        _ => false,
    }
}

/// `repeat this process` / `repeat the following process` at the cursor.
pub(in crate::oracle::canonical) fn repeat_process_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    (word_at(cursor, 0, "repeats") && word_at(cursor, 1, "this") && word_at(cursor, 2, "process"))
        || word_at(cursor, 0, "repeat")
            && ((word_at(cursor, 1, "this") && word_at(cursor, 2, "process"))
                || (word_at(cursor, 1, "the")
                    && word_at(cursor, 2, "following")
                    && word_at(cursor, 3, "process")))
}

/// The offset of the word `word` after an amount at the cursor, inside the
/// current clause, reading at most three amount tokens (`X`, `two`, `that
/// many`).
fn amount_end(cursor: &OracleTokenCursor<'_>, word: &str) -> Option<usize> {
    (1..=3)
        .take_while(|offset| {
            cursor
                .peek_ahead(offset - 1)
                .is_some_and(|raw| !matches!(raw, "." | "," | ";" | ":" | "("))
        })
        .find(|offset| word_at(cursor, *offset, word))
}

fn bounded_amount(
    cursor: &mut OracleTokenCursor<'_>,
    offset: usize,
) -> MachineResult<NumericExpression> {
    let end = cursor.position() + offset;
    cursor.bounded(end, |amount| {
        super::recognize_numeric_expression(amount, None)
    })
}

/// Reads one repetition instruction. Every bound or qualifier this reader
/// does not type (`for each opponent`, `for an enchantment`, `except ...`,
/// `until ...`) fails here explicitly.
pub(in crate::oracle::canonical) fn recognize_repeat_process(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<RepeatProcessNode> {
    cursor.enter("effect.repeat-process.verb");
    // `then repeats this process`: the finite form after the performer of
    // the process (`Target opponent mills a card, then repeats ...`).
    if word_at(cursor, 0, "repeats") {
        cursor.consume("repeats")?;
        cursor.require(
            word_at(cursor, 0, "this") && word_at(cursor, 1, "process"),
            "`repeats this process` after the performer of the process",
        )?;
    } else {
        cursor.consume("repeat")?;
    }
    if word_at(cursor, 0, "the") {
        cursor.enter("effect.repeat-process.following");
        cursor.consume_phrase(&["the", "following", "process"])?;
        cursor.enter("effect.repeat-process.following.times");
        let offset = amount_end(cursor, "times")
            .ok_or_else(|| cursor.fail("an amount followed by `times`"))?;
        let times = bounded_amount(cursor, offset)?;
        cursor.consume("times")?;
        cursor.enter("effect.repeat-process.following.terminator");
        cursor.require(
            cursor.peek() == Some("."),
            "the sentence end before the following process",
        )?;
        return Ok(RepeatProcessNode {
            process: RepeatedProcess::Following { times },
            until: None,
        });
    }
    cursor.enter("effect.repeat-process.anaphor");
    cursor.consume_phrase(&["this", "process"])?;
    if word_at(cursor, 0, "until") {
        let until = recognize_repeat_until(cursor)?;
        cursor.enter("effect.repeat-process.complete");
        cursor.require(
            matches!(cursor.peek(), None | Some(".")),
            "the sentence end after the repetition's stop",
        )?;
        return Ok(RepeatProcessNode {
            process: RepeatedProcess::Preceding { additional: None },
            until: Some(until),
        });
    }
    cursor.enter("effect.repeat-process.bound");
    let additional = if word_at(cursor, 0, "once") {
        cursor.consume("once")?;
        Some(NumericExpression::from(1))
    } else if word_at(cursor, 0, "twice") {
        cursor.consume("twice")?;
        Some(NumericExpression::from(2))
    } else if let Some(offset) =
        amount_end(cursor, "more").filter(|offset| word_at(cursor, offset + 1, "times"))
    {
        let amount = bounded_amount(cursor, offset)?;
        cursor.consume_phrase(&["more", "times"])?;
        Some(amount)
    } else {
        // `any number of times` states the unbounded repetition explicitly:
        // the process is performed again each time its repetition step is
        // reached (an enclosing `you may` asks before each one).
        if word_at(cursor, 0, "any") {
            cursor.consume_phrase(&["any", "number", "of", "times"])?;
        }
        None
    };
    cursor.enter("effect.repeat-process.complete");
    cursor.require(
        matches!(cursor.peek(), None | Some(".") | Some("(")),
        "the end of the repetition: `once`, `N more times`, or the sentence end",
    )?;
    Ok(RepeatProcessNode {
        process: RepeatedProcess::Preceding { additional },
        until: None,
    })
}

/// The offset of the token ending one stop of an `until` list: its `or`,
/// or the `have|has` of the shared result clause. Lexical lookahead only.
fn repeat_stop_end(cursor: &OracleTokenCursor<'_>) -> Option<usize> {
    (0..16)
        .take_while(|offset| {
            cursor
                .peek_ahead(*offset)
                .is_some_and(|raw| !matches!(raw, "." | "," | ";"))
        })
        .find(|offset| {
            *offset > 0
                && (word_at(cursor, *offset, "or")
                    || word_at(cursor, *offset, "have")
                    || word_at(cursor, *offset, "has"))
        })
}

/// `until STOP [or STOP] have|has been put into their|your graveyard this
/// way[, whichever comes first]`. A stop is `a|an CARD QUERY` or `AMOUNT
/// cards`; the result clause names the graveyard the repeated process puts
/// cards into. Another result (`exiled this way`) fails here explicitly.
fn recognize_repeat_until(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<RepeatUntilNode> {
    cursor.enter("effect.repeat-process.until");
    cursor.consume("until")?;
    let mut stops = Vec::new();
    loop {
        cursor.enter("effect.repeat-process.until.stop");
        let end = repeat_stop_end(cursor)
            .ok_or_else(|| cursor.fail("a stop ended by `or` or `have been put`"))?;
        let stop = if word_at(cursor, 0, "a") || word_at(cursor, 0, "an") {
            let article = cursor.peek().unwrap_or("a").to_owned();
            cursor.consume(&article)?;
            let end = cursor.position() + end - 1;
            let query = cursor.bounded(end, super::recognize_object_query)?;
            cursor.require(
                query.controller.is_none()
                    && !query.exclude_source
                    && query.predicate.is_in_domain(super::ObjectKind::Card),
                "an unscoped card query as a stop of the repetition",
            )?;
            RepeatStopNode::Matching(query.predicate)
        } else {
            let offset = amount_end(cursor, "cards")
                .ok_or_else(|| cursor.fail("`AMOUNT cards` as a stop of the repetition"))?;
            let amount = bounded_amount(cursor, offset)?;
            cursor.consume("cards")?;
            RepeatStopNode::Count(amount)
        };
        stops.push(stop);
        if word_at(cursor, 0, "or") {
            cursor.consume("or")?;
            continue;
        }
        break;
    }
    cursor.enter("effect.repeat-process.until.result");
    let auxiliary = if word_at(cursor, 0, "has") {
        "has"
    } else {
        "have"
    };
    cursor.consume(auxiliary)?;
    cursor.consume_phrase(&["been", "put", "into"])?;
    if word_at(cursor, 0, "their") {
        cursor.consume("their")?;
    } else {
        cursor.consume("your")?;
    }
    cursor.consume_phrase(&["graveyard", "this", "way"])?;
    if word_at(cursor, 0, ",") {
        cursor.enter("effect.repeat-process.until.whichever");
        cursor.require(
            stops.len() > 1,
            "`whichever comes first` after several stops",
        )?;
        cursor.consume_phrase(&[",", "whichever", "comes", "first"])?;
    }
    Ok(RepeatUntilNode { stops })
}

#[cfg(test)]
#[path = "program_iteration_tests.rs"]
mod tests;
