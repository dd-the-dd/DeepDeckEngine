//! Static continuous-effect frame (CR 611.3, 604.1):
//!
//! ```text
//! Static    := [ability word "—"] [("as long as" Condition | TurnCondition) ","]
//!              (Subjects Predicates Sentence* | "you control" AttachedObject
//!               | "all creatures able to block" Subject "do so")
//!              [keyword reminder]
//! Subjects  := Subject (("," | "and" | ", and") Subject)*
//! Subject   := source reference | "equipped creature" | "enchanted" PERMANENT
//!            | ATTACHED NOUN "'s" (possessed predicate) | player subject
//!            | ["each" | "all"] ["other"] permanent collection
//! Predicates:= Predicate (("and" | "," ["and"]) Predicate)* [Gate] "."
//! Sentence  := ("It" | "They" | "It's" | "Its" | "Otherwise," PRONOUN)
//!              Predicates           -- a continuation of the same subject
//! Gate      := "as long as" Condition | "if" Condition | "unless" Condition
//!            | TurnCondition
//! TurnCondition := "during your turn" | "during turns other than yours"
//! Predicate := ("get" | "gets") signed P/T delta ["instead"]
//!            | ("have" | "has") keyword list
//!            | ("is" | "are") (type change | COLOR list | "all colors" | "colorless"
//!                            | characteristic complement)
//!              -- `a 3/3 black Ooze creature. It's still a land.`, `1/1
//!              -- creatures that are still lands`, `a creature with base
//!              -- power and toughness 5/5 in addition to its other types`:
//!              -- the shared characteristic-change complement (CR 205.1b)
//!            | ("isn't" | "aren't") "a" CARD-TYPE | shared combat clause
//!            | ("enter" | "enters") ("tapped" | "with" N "additional" COUNTER "counter(s) on them")
//!            | ("doesn't" | "don't") "untap during" OWNER "untap step"
//!            | ("loses" | "lose") "all abilities"
//!            | "can attack as though" PRONOUN "didn't have defender"
//!            | "can be blocked as though" PRONOUN "didn't have" LANDWALK
//!            | ("assigns" | "assign") "combat damage equal to" PRONOUN
//!              "toughness rather than" PRONOUN "power"
//!            | "can't have counters put on" PRONOUN
//!            | POSSESSIVE "activated abilities can't be activated"
//!              ["unless they're mana abilities"]
//!            | "all creatures able to block" PRONOUN "do so"
//! ```
//!
//! A player subject (`you`, `players`, `each opponent`, an attached
//! permanent's controller) takes the shared player predicates
//! (`static_player_predicate`): keywords, prohibitions, revealed hands, hand
//! size, additional land plays and skipped steps.
//!
//! A turn condition (CR 611.3a) is a continuously evaluated condition on the
//! turn's active player; it gates the whole ability like `as long as`.
//! Combat restrictions and requirements reuse the shared combat-clause child
//! (CR 508.1c-d, 509.1b-c) for any subject.
//!
//! Predicates are joined by `and`, or by a serial comma before a predicate
//! verb. The copula's number must agree with the subject (`each land is`,
//! `lands are`); the shared type-change child then reads the same number.
//! Coordinated subjects keep their own qualifiers and share the predicate
//! list: each predicate lowers once per subject.
//!
//! `as long as` (CR 611.3a) gates the whole static ability with one shared
//! Boolean condition that the engine re-evaluates continuously; it lowers to
//! the static rule's `condition`, never to a per-predicate approximation.
//! When continuation sentences follow, each sentence gates its own
//! modifiers: `Otherwise` applies while the previous condition is false,
//! and `instead` suspends the replaced modifier while its condition holds.
//!
//! Every slot is filled by an existing shared child (source reference, object
//! collection, signed P/T delta, keyword list). Each predicate lowers to one
//! battlefield-active modifier the engine already executes. Adding a subject
//! form or a predicate verb extends this frame once for every combination.
use super::super::*;
use crate::oracle::card_structure::static_ability_source_face;
use crate::oracle::characteristic_vocabulary::{
    AcceptedForms, lookup_landwalk_word, lookup_permanent_card_type,
};
use crate::oracle::syntax::AbilityInput;

pub(in crate::oracle::canonical) enum StaticContinuousParseAttempt {
    Parsed(CanonicalRuleDraft),
    /// The frame committed (a complete subject followed by a continuous
    /// predicate verb) and then failed. Callers keep trying later readers and
    /// surface this failure only when no reader claims the ability.
    Rejected(MachineFailure),
    NotClaimed,
}

/// Late adapter: specific static families keep priority, and any shape this
/// frame cannot fully consume is left to the following native readers so
/// their diagnostics are preserved. Nothing is accepted partially.
pub(in crate::oracle::canonical) fn try_parse_static_continuous_effect(
    input: &AbilityInput<'_>,
) -> StaticContinuousParseAttempt {
    // A permanent face, or a command-zone face whose statics card
    // composition gives the command zone as zone of function (CR 113.6).
    if !static_ability_source_face(input.face_type_line) {
        return StaticContinuousParseAttempt::NotClaimed;
    }
    // CR 105.2c: a subject naming cards outside the battlefield reaches
    // every zone; its own frame lowers the card-population colour effect.
    if cross_zone_color_subject_starts(&OracleTokenCursor::new("cross-zone-color", input.tokens)) {
        return parse_cross_zone_color_static(input);
    }
    let mut cursor = OracleTokenCursor::new("static-continuous-effect", input.tokens);
    let mut committed = false;
    let mut zone_of_function = None;
    match read_static_continuous_effect(&mut cursor, input, &mut committed, &mut zone_of_function) {
        Ok((modifiers, condition)) => {
            let trace = cursor
                .transitions()
                .iter()
                .map(|transition| transition.state)
                .collect::<Vec<_>>()
                .join(" -> ");
            let mut rule = json!({
                "kind": "staticAbility",
                "source": self_ref(),
                "activeWhile": active_while_static_zone(zone_of_function),
                "modifiers": modifiers,
            });
            if let Some(condition) = &condition {
                rule["condition"] = lower_condition(condition);
            }
            // CR 702.103b: an attachment subject read on a bestow face waits
            // for card composition to prove that face's bestow keyword.
            if attachment_subject_source(input.face_type_line, false, true)
                == Some(AttachmentSubjectSource::Bestow)
                && value_mentions_attached_permanent(&rule["modifiers"])
            {
                rule[BESTOW_SUBJECT_DIRECTIVE] = json!("bestow");
            }
            StaticContinuousParseAttempt::Parsed(draft(
                rule,
                &[
                    "Read the affected objects with the shared source/attachment/collection subject",
                    "Read each continuous predicate with the shared P/T delta or keyword-list child",
                    "Lower each predicate to one battlefield-active modifier on the same objects",
                    &trace,
                ],
            ))
        }
        Err(failure) if committed => StaticContinuousParseAttempt::Rejected(failure),
        Err(_) => StaticContinuousParseAttempt::NotClaimed,
    }
}

/// The leading gates of a static ability (CR 611.3a, 113.6): any number of
/// `during …` turn conditions and `as long as …` conditions, each closed by
/// its comma, joined by `and`. `as long as SOURCE is in your graveyard`
/// declares the source's zone of function instead of a condition the engine
/// evaluates on the battlefield.
#[derive(Clone, Debug, Default)]
pub(in crate::oracle::canonical) struct LeadingStaticCondition {
    pub condition: Option<StaticConditionNode>,
    /// The static zone of function (`graveyard`, `commandZoneOrBattlefield`)
    /// the condition declares.
    pub zone_of_function: Option<&'static str>,
}

/// Reads every leading gate of a static ability with its comma. A failure
/// after `as long as`, `during` or (when the caller admits it) `if` is
/// committed: the frame owns the gate.
pub(in crate::oracle::canonical) fn read_leading_static_conditions(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
    committed: &mut bool,
    allow_if: bool,
) -> MachineResult<LeadingStaticCondition> {
    let mut conditions = Vec::new();
    let mut zone_of_function = None;
    loop {
        if cursor
            .peek()
            .is_some_and(|raw| raw.eq_ignore_ascii_case("during"))
        {
            // `during` introduces a turn condition of the whole static ability.
            *committed = true;
        }
        if let Some(turn_condition) = recognize_optional_turn_condition(cursor)? {
            conditions.push(turn_condition);
        } else if as_long_as_starts(cursor) {
            cursor.enter("static.continuous.leading-condition");
            cursor.consume_phrase(&["as", "long", "as"])?;
            *committed = true;
            if let Some((zone, width)) = source_zone_of_function_declaration_at(
                cursor,
                input.name_links,
                input.name_resolution_failure,
            )
            .and_then(|(zone, width)| Some((zone.static_zone()?, width)))
            .filter(|(_, width)| {
                cursor
                    .peek_ahead(*width)
                    .is_some_and(|raw| raw == "," || raw.eq_ignore_ascii_case("and"))
            }) {
                // CR 113.6: the parent declares the source's zone of
                // function (`this card is in your graveyard`, `NAME is in
                // the command zone or on the battlefield`); the engine reads
                // the static ability only while the card is in that zone.
                cursor.enter("static.continuous.leading-condition.zone-of-function");
                cursor.require(
                    zone_of_function.is_none(),
                    "one zone of function for the static ability",
                )?;
                cursor.advance_to(cursor.position() + width)?;
                zone_of_function = Some(zone);
                if word_in(cursor.peek(), &["and"]) {
                    cursor.consume("and")?;
                } else {
                    cursor.enter("static.continuous.leading-condition.separator");
                    cursor.consume(",")?;
                    continue;
                }
            }
            // `it` before the subject is not yet bound to the source.
            conditions.push(recognize_static_condition_for(
                cursor,
                condition_context(input, false),
                condition_subject(input, false, false),
            )?);
        } else if allow_if && word_in(cursor.peek(), &["if"]) {
            // `If CONDITION, BODY` of a static body (the caller excluded a
            // replaced event `if … would`): the same continuously
            // evaluated gate as `as long as`.
            cursor.enter("static.continuous.leading-condition");
            cursor.consume("if")?;
            *committed = true;
            conditions.push(recognize_static_condition_for(
                cursor,
                condition_context(input, false),
                condition_subject(input, false, false),
            )?);
        } else {
            break;
        }
        cursor.enter("static.continuous.leading-condition.separator");
        cursor.consume(",")?;
    }
    let condition = match conditions.len() {
        0 => None,
        1 => conditions.pop(),
        _ => Some(BooleanConditionNode::And(conditions)),
    };
    Ok(LeadingStaticCondition {
        condition,
        zone_of_function,
    })
}

/// The `activeWhile` of a static rule functioning from `zone` (CR 113.6).
pub(in crate::oracle::canonical) fn active_while_static_zone(zone: Option<&str>) -> Value {
    match zone {
        None => active_while_battlefield(),
        Some(zone) => json!({
            "kind": "inZone",
            "object": self_ref(),
            "zone": { "kind": zone },
        }),
    }
}

fn read_static_continuous_effect(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
    committed: &mut bool,
    zone_of_function: &mut Option<&'static str>,
) -> MachineResult<(Vec<Value>, Option<StaticConditionNode>)> {
    recognize_optional_ability_word_envelope(cursor)?;
    let leading = read_leading_static_conditions(cursor, input, committed, false)?;
    *zone_of_function = leading.zone_of_function;
    let condition = leading.condition;
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("you"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("control"))
    {
        let modifier = read_player_control(cursor, input, committed)?;
        cursor.require(
            condition.is_none(),
            "an unconditional control-changing static ability",
        )?;
        return Ok((vec![modifier], None));
    }
    if word_in(cursor.peek(), &["untap"]) {
        // `Untap OBJECTS during each other player's untap step.` (CR 502.3)
        let modifier = read_other_player_untap_sentence(cursor, input, committed)?;
        return Ok((vec![modifier], condition));
    }
    if block_requirement_sentence_starts(cursor) {
        // `All creatures able to block SUBJECT do so.` (CR 509.1c): the
        // subject is read after the requirement's blockers.
        let modifier = read_block_requirement_sentence(cursor, input, committed)?;
        return Ok((vec![modifier], condition));
    }
    if legend_rule_waiver_starts(cursor) {
        // `The "legend rule" doesn't apply [to OBJECTS].` (CR 704.5j).
        let modifier = read_legend_rule_waiver(cursor, committed)?;
        cursor.enter("static.continuous.legend-rule.terminator");
        cursor.consume(".")?;
        cursor.enter("static.continuous.complete");
        cursor.finish()?;
        return Ok((vec![modifier], condition));
    }
    if combat_participant_limit_starts(cursor) {
        // `No more than N creatures can attack|block each combat.`
        let modifier = read_combat_participant_limit(cursor, committed)?;
        cursor.enter("static.continuous.combat-limit.terminator");
        cursor.consume(".")?;
        cursor.enter("static.continuous.complete");
        cursor.finish()?;
        return Ok((vec![modifier], condition));
    }
    if imperative_player_predicate_starts(cursor) {
        // `Play with the top card of your library revealed.` / `Skip your
        // draw step.`: an imperative rule of the ability's controller, the
        // implied subject `you` (CR 604.1).
        let reading = StaticPlayerSubjectReading {
            subject: StaticPlayerSubjectNode::You,
            number: PlayerSubjectNumber::Base,
            possessive: false,
        };
        return read_player_predicates(cursor, input, reading, condition, committed);
    }
    let subjects = read_static_subject_list(cursor, input, condition.as_ref())?;
    if let [subject] = subjects.as_slice() {
        return read_subject_predicates(cursor, input, subject, condition, committed);
    }
    // Coordinated subjects share one predicate list and form one continuous
    // effect over the union of their populations (CR 604.1, 611.3): an object
    // in two subjects is affected once. Subjects of one selector shape merge
    // into one population whose filter is the disjunction of the branches;
    // other subjects lower separately only when their populations are
    // provably disjoint.
    cursor.enter("static.continuous.subject.union");
    let subjects = merge_coordinated_object_subjects(subjects);
    if let [subject] = subjects.as_slice() {
        return read_subject_predicates(cursor, input, subject, condition, committed);
    }
    // Overlapping object subjects (`Skeletons you control and other Zombies
    // you control`, `this creature and land creatures you control`) form one
    // union population: an object in two members is one affected object.
    let subjects = if coordinated_subjects_disjoint(&subjects) {
        subjects
    } else {
        unite_overlapping_object_subjects(subjects)
    };
    if let [subject] = subjects.as_slice() {
        return read_subject_predicates(cursor, input, subject, condition, committed);
    }
    cursor.require(
        coordinated_subjects_disjoint(&subjects),
        "coordinated subjects forming one population or provably disjoint populations",
    )?;
    let start = cursor.clone();
    let mut end: Option<OracleTokenCursor<'_>> = None;
    let mut modifiers = Vec::new();
    let mut shared_condition = None;
    for subject in &subjects {
        let mut trial = start.clone();
        let (subject_modifiers, subject_condition) =
            read_subject_predicates(&mut trial, input, subject, condition.clone(), committed)?;
        match end.as_ref().map(OracleTokenCursor::position) {
            None => {
                shared_condition = subject_condition;
                end = Some(trial);
            }
            Some(first_end) => {
                trial.enter("static.continuous.subject.coordination");
                trial.require(
                    first_end == trial.position() && shared_condition == subject_condition,
                    "coordinated subjects sharing one predicate list and one condition",
                )?;
            }
        }
        modifiers.extend(subject_modifiers);
    }
    *cursor = end.expect("a coordinated subject list has at least one subject");
    Ok((modifiers, shared_condition))
}

/// Merges the coordinated `permanents` subjects that differ only by their
/// filter (`Goblins you control and Elementals you control`) into one
/// collection whose filter is the disjunction of the branch filters. Every
/// other relation (controller, ownership, source exclusion) must be equal, so
/// each branch keeps its own local qualifiers inside its filter.
fn merge_coordinated_object_subjects(subjects: Vec<StaticSubjectItem>) -> Vec<StaticSubjectItem> {
    let mergeable = |subject: &StaticObjectSubject| {
        subject.objects["kind"] == "permanents"
            && !subject.objects["where"]["kind"]
                .as_str()
                .is_some_and(|kind| kind.starts_with("chosen"))
    };
    let relations = |subject: &StaticObjectSubject| {
        let mut relations = subject.objects.clone();
        if let Some(map) = relations.as_object_mut() {
            map.remove("where");
        }
        relations
    };
    let mut merged: Vec<StaticSubjectItem> = Vec::new();
    for subject in subjects {
        let StaticSubjectItem::Objects(object) = &subject else {
            merged.push(subject);
            continue;
        };
        let into = merged.iter_mut().find_map(|item| match item {
            StaticSubjectItem::Objects(existing)
                if mergeable(existing)
                    && mergeable(object)
                    && relations(existing) == relations(object) =>
            {
                Some(existing)
            }
            _ => None,
        });
        let Some(existing) = into else {
            merged.push(subject);
            continue;
        };
        let branch = |objects: &Value| objects.get("where").cloned();
        match (branch(&existing.objects), branch(&object.objects)) {
            // A branch without a filter is the whole collection already.
            (None, _) => {}
            (Some(_), None) => {
                if let Some(map) = existing.objects.as_object_mut() {
                    map.remove("where");
                }
            }
            (Some(left), Some(right)) => {
                // `or` is associative: an earlier union extends in place.
                let mut operands = if left["kind"] == "or" {
                    left["operands"].as_array().cloned().unwrap_or_default()
                } else {
                    vec![left]
                };
                if !operands.contains(&right) {
                    operands.push(right);
                }
                existing.objects["where"] = if operands.len() == 1 {
                    operands.remove(0)
                } else {
                    json!({ "kind": "or", "operands": operands })
                };
            }
        }
        if existing.predicate != object.predicate {
            // The union guarantees no single branch characteristic.
            existing.predicate = None;
        }
    }
    merged
}

/// Coordinated subjects that lower separately must not share a member, or a
/// shared member would receive the same continuous effect twice. Players
/// never overlap objects; a source subject is disjoint from a collection that
/// excludes the source; a collection you control is disjoint from one your
/// opponents control (CR 108.4, each permanent has one controller).
fn coordinated_subjects_disjoint(subjects: &[StaticSubjectItem]) -> bool {
    let players = subjects
        .iter()
        .filter(|subject| matches!(subject, StaticSubjectItem::Player(_)))
        .count();
    if players > 1 {
        return false;
    }
    let objects = subjects
        .iter()
        .filter_map(|subject| match subject {
            StaticSubjectItem::Objects(object) => Some(&object.objects),
            StaticSubjectItem::Player(_) => None,
        })
        .collect::<Vec<_>>();
    let you = controller();
    let opponents = json!({ "kind": "opponentsOf", "player": controller() });
    let disjoint = |left: &Value, right: &Value| {
        let source_and_others = |source: &Value, others: &Value| {
            *source == self_ref()
                && others["kind"] == "permanents"
                && others["excludeSource"].as_bool() == Some(true)
        };
        let split_control = |a: &Value, b: &Value| {
            a["kind"] == "permanents"
                && b["kind"] == "permanents"
                && a["controller"] == you
                && b["controller"] == opponents
        };
        source_and_others(left, right)
            || source_and_others(right, left)
            || split_control(left, right)
            || split_control(right, left)
    };
    objects.iter().enumerate().all(|(index, left)| {
        objects[index + 1..]
            .iter()
            .all(|right| disjoint(left, right))
    })
}

/// The selector kind of an object population that is the union of several
/// coordinated object subjects (CR 604.1, 611.3): an object belongs to it
/// when it belongs to any member, so it is affected once.
pub(in crate::oracle::canonical) const UNION_SELECTOR_KIND: &str = "union";

/// Coordinated object subjects whose populations may overlap become one
/// union population; the player subjects stay their own (disjoint)
/// populations. A list with more than one player subject, or an object
/// subject the union cannot carry (a possessive or a source-bound amount),
/// is returned unchanged so the disjointness requirement reports it.
fn unite_overlapping_object_subjects(subjects: Vec<StaticSubjectItem>) -> Vec<StaticSubjectItem> {
    let players = subjects
        .iter()
        .filter(|subject| matches!(subject, StaticSubjectItem::Player(_)))
        .count();
    let objects = subjects
        .iter()
        .filter_map(|subject| match subject {
            StaticSubjectItem::Objects(object) => Some(object),
            StaticSubjectItem::Player(_) => None,
        })
        .collect::<Vec<_>>();
    let unitable = players <= 1
        && objects.len() >= 2
        && objects.iter().all(|object| {
            !object.possessive
                && !object.source_bound_amounts
                && matches!(
                    object.objects["kind"].as_str(),
                    Some("self" | "attachedPermanent" | "permanents")
                )
        });
    if !unitable {
        return subjects;
    }
    let selectors = objects
        .iter()
        .map(|object| object.objects.clone())
        .collect::<Vec<_>>();
    let union = StaticSubjectItem::Objects(StaticObjectSubject {
        objects: json!({ "kind": UNION_SELECTOR_KIND, "selectors": selectors }),
        // The union guarantees no single member's characteristic.
        predicate: None,
        number: TypeChangeNumber::Plural,
        possessive: false,
        contracted_copula: false,
        source_bound_amounts: false,
    });
    subjects
        .into_iter()
        .filter(|subject| matches!(subject, StaticSubjectItem::Player(_)))
        .chain(std::iter::once(union))
        .collect()
}

/// One coordinated subject of a static ability (CR 604.1): an object
/// subject of the shared object grammar or a player population.
#[derive(Clone, Debug)]
enum StaticSubjectItem {
    Objects(StaticObjectSubject),
    Player(StaticPlayerSubjectReading),
}

#[derive(Clone, Debug)]
struct StaticObjectSubject {
    objects: Value,
    predicate: Option<ObjectPredicate>,
    number: TypeChangeNumber,
    /// `enchanted creature's`: a possessed noun of the object starts the
    /// predicate (`activated abilities can't be activated`).
    possessive: bool,
    /// `it's`: the subject pronoun carried the copula of the first predicate.
    contracted_copula: bool,
    /// The collection compares a candidate with an amount the engine binds
    /// for the ability source as a combat restriction is checked (`creatures
    /// with power greater than the number of cards in your hand`, CR 611.3a).
    /// Only those combat clauses read such a subject.
    source_bound_amounts: bool,
}

fn read_subject_predicates(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
    subject: &StaticSubjectItem,
    condition: Option<StaticConditionNode>,
    committed: &mut bool,
) -> MachineResult<(Vec<Value>, Option<StaticConditionNode>)> {
    match subject {
        StaticSubjectItem::Objects(subject) => {
            read_object_predicates(cursor, input, subject, condition, committed)
        }
        StaticSubjectItem::Player(reading) => {
            read_player_predicates(cursor, input, *reading, condition, committed)
        }
    }
}

/// `SUBJECT ("," | "and" | ", and") SUBJECT …` before the shared predicate
/// list. A coordinator followed by a predicate head belongs to the predicate
/// list, never to the subject.
fn read_static_subject_list(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
    condition: Option<&StaticConditionNode>,
) -> MachineResult<Vec<StaticSubjectItem>> {
    // `As long as this creature is equipped, it ...`: the condition's object.
    // `it's` contracts that pronoun with the copula of the first predicate
    // (`As long as NAME has a slumber counter on it, it's a land`); `he's` /
    // `she's` are the same pronoun (`singular_subject_copula`).
    let contracted_copula =
        condition.is_some() && cursor.peek().is_some_and(singular_subject_copula);
    let reference = if contracted_copula {
        cursor.enter("static.condition-antecedent.contracted-pronoun");
        let reference = condition
            .and_then(condition_object_antecedent)
            .filter(|reference| {
                matches!(
                    reference,
                    PermanentEffectReference::Source(_) | PermanentEffectReference::Attached(_)
                )
            });
        let reference = cursor.require_value(
            reference,
            "a leading condition about the source or its attached permanent for `it's`",
        )?;
        let raw = cursor.peek().unwrap_or_default().to_string();
        cursor.consume(&raw)?;
        Some(reference)
    } else {
        if let Some(subject) = read_condition_unique_object_subject(cursor, condition)? {
            return Ok(vec![StaticSubjectItem::Objects(subject)]);
        }
        recognize_condition_pronoun_subject(cursor, condition)?
    };
    if let Some(reference) = reference {
        let objects = cursor.require_value(
            bound_permanent_reference_value(reference, &[]),
            "a static subject the condition's object lowers to",
        )?;
        // `As long as enchanted permanent is an Equipment, it has …`: what
        // the condition proves about its object while the ability applies.
        let predicate =
            condition.and_then(|condition| condition_object_predicate(condition, reference));
        return Ok(vec![StaticSubjectItem::Objects(StaticObjectSubject {
            objects,
            predicate,
            number: TypeChangeNumber::Singular,
            possessive: false,
            contracted_copula,
            source_bound_amounts: false,
        })]);
    }
    let mut items = Vec::new();
    loop {
        match read_optional_player_subject(cursor)? {
            Some(reading) => items.push(StaticSubjectItem::Player(reading)),
            None => items.push(StaticSubjectItem::Objects(read_static_object_subject(
                cursor, input,
            )?)),
        }
        let width = match cursor.peek() {
            Some(",") if word_in(cursor.peek_ahead(1), &["and"]) => 2,
            Some(",") => 1,
            Some(raw) if raw.eq_ignore_ascii_case("and") => 1,
            _ => break,
        };
        if !subject_starts_at(cursor, width) {
            break;
        }
        cursor.enter("static.continuous.subject.connector");
        for _ in 0..width {
            let raw = cursor.peek().unwrap_or_default().to_string();
            cursor.consume(&raw)?;
        }
    }
    if items.len() > 1 {
        for item in &mut items {
            match item {
                StaticSubjectItem::Objects(subject) => {
                    cursor.enter("static.continuous.subject.coordination");
                    cursor.require(
                        !subject.possessive,
                        "a coordinated subject without a possessive",
                    )?;
                    // A coordinated subject is plural (`you and this creature have`).
                    subject.number = TypeChangeNumber::Plural;
                }
                StaticSubjectItem::Player(reading) => {
                    cursor.require(
                        !reading.possessive,
                        "a coordinated subject without a possessive",
                    )?;
                    reading.number = PlayerSubjectNumber::Base;
                }
            }
        }
        // `This creature and enchanted creature each get +X/+X`: the floating
        // distributive quantifier restates that every member is affected; the
        // verb keeps the plural agreement of the coordinated subject.
        if word_in(cursor.peek(), &["each"]) {
            let mut ahead = cursor.clone();
            if ahead.advance_to(ahead.position() + 1).is_ok()
                && static_predicate_head(&ahead).is_some()
            {
                cursor.enter("static.continuous.subject.distributive");
                cursor.consume("each")?;
            }
        }
    }
    Ok(items)
}

/// A subject (not a predicate) at `offset`: a later coordinated subject.
fn subject_starts_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    let mut ahead = cursor.clone();
    ahead.advance_to(ahead.position() + offset).is_ok()
        && ahead.peek().is_some()
        && static_predicate_head(&ahead).is_none()
        && !static_player_predicate_starts(&ahead)
        && !trailing_condition_starts(&ahead)
        && !word_in(ahead.peek(), &["its", "their", "also"])
}

/// What every positive atom of a condition proves about one object: the
/// intersection of the predicates the conjunction tests on `reference`.
/// A negated or disjunctive branch proves nothing.
fn condition_object_predicate(
    condition: &StaticConditionNode,
    reference: PermanentEffectReference,
) -> Option<ObjectPredicate> {
    fn collect(
        condition: &StaticConditionNode,
        reference: PermanentEffectReference,
        found: &mut Vec<ObjectPredicate>,
    ) {
        match condition {
            BooleanConditionNode::Atom(ConditionAtom::ObjectSatisfies(node))
                if node.object == ConditionObjectReference::Permanent(reference) =>
            {
                found.push(node.predicate.clone());
            }
            BooleanConditionNode::And(operands) => {
                for operand in operands {
                    collect(operand, reference, found);
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    collect(condition, reference, &mut found);
    match found.len() {
        0 => None,
        1 => found.pop(),
        _ => Some(ObjectPredicate::Intersection(found)),
    }
}

/// The one permanent a leading condition proves the controller has (`As
/// long as you control exactly one creature, that creature …`): the
/// condition's controlled-permanent count compared equal to one, in the
/// conjunction that gates the whole ability. While the condition holds, the
/// collection it counts has exactly that member (CR 611.3a), so the subject
/// is that collection.
fn condition_unique_controlled_object(
    condition: &StaticConditionNode,
) -> Option<(ObjectPredicate, bool)> {
    match condition {
        BooleanConditionNode::And(operands) => {
            let mut found = operands
                .iter()
                .filter_map(condition_unique_controlled_object);
            let first = found.next()?;
            found.next().is_none().then_some(first)
        }
        atom => {
            let (predicate, operator, threshold, exclude_source) =
                controlled_permanent_count(atom)?;
            (operator == NumericComparisonOperator::Equal && threshold == 1)
                .then(|| (predicate.clone(), exclude_source))
        }
    }
}

/// `that NOUN` after a leading condition naming one controlled permanent.
/// `Ok(None)` when no `that PERMANENT-TYPE` subject starts; a subject whose
/// noun the condition's permanent does not guarantee, or a condition that
/// proves no unique permanent, is a committed diagnostic.
fn read_condition_unique_object_subject(
    cursor: &mut OracleTokenCursor<'_>,
    condition: Option<&StaticConditionNode>,
) -> MachineResult<Option<StaticObjectSubject>> {
    let Some(condition) = condition else {
        return Ok(None);
    };
    let Some(card_type) = word_in(cursor.peek(), &["that"])
        .then(|| cursor.peek_ahead(1))
        .flatten()
        .and_then(|noun| lookup_permanent_card_type(noun, AcceptedForms::SingularOnly))
    else {
        return Ok(None);
    };
    cursor.enter("static.condition-antecedent.unique-object");
    let unique = condition_unique_controlled_object(condition)
        .filter(|(predicate, _)| predicate.guarantees_card_type(card_type));
    let (predicate, exclude_source) = cursor.require_value(
        unique,
        "a leading condition that you control exactly one permanent of that type for `that NOUN`",
    )?;
    let mut objects = cursor.require_value(
        lower_permanent_collection(&predicate),
        "a controlled permanent collection the static subject lowers to",
    )?;
    objects["controller"] = controller();
    if exclude_source {
        objects["excludeSource"] = json!(true);
    }
    cursor.consume("that")?;
    let noun = cursor.peek().unwrap_or_default().to_string();
    cursor.consume(&noun)?;
    Ok(Some(StaticObjectSubject {
        objects,
        predicate: Some(predicate),
        number: TypeChangeNumber::Singular,
        possessive: false,
        contracted_copula: false,
        source_bound_amounts: false,
    }))
}

/// Whether every object of a predicate has the subtype `expected`.
fn predicate_guarantees_subtype(predicate: &ObjectPredicate, expected: &str) -> bool {
    match predicate {
        ObjectPredicate::Subtype(name) => name.eq_ignore_ascii_case(expected),
        ObjectPredicate::Intersection(operands) => operands
            .iter()
            .any(|operand| predicate_guarantees_subtype(operand, expected)),
        ObjectPredicate::Union(operands) => {
            !operands.is_empty()
                && operands
                    .iter()
                    .all(|operand| predicate_guarantees_subtype(operand, expected))
        }
        _ => false,
    }
}

/// The type line a quoted ability granted to the subject is read with
/// (CR 113.1, 604.1): an object proven to be an Equipment reads its own
/// `equipped creature` (CR 301.5); any other grantee is a creature.
const GRANTED_EQUIPMENT_TYPE_LINE: &str = "Artifact \u{2014} Equipment";
const GRANTED_PLANESWALKER_TYPE_LINE: &str = "Planeswalker";

fn granted_type_line(predicate: Option<&ObjectPredicate>) -> &'static str {
    if predicate.is_some_and(|predicate| predicate_guarantees_subtype(predicate, "Equipment")) {
        GRANTED_EQUIPMENT_TYPE_LINE
    } else if predicate
        .is_some_and(|predicate| predicate.guarantees_card_type(ObjectCardType::Planeswalker))
    {
        // A planeswalker grantee reads its granted loyalty abilities.
        GRANTED_PLANESWALKER_TYPE_LINE
    } else {
        GRANTED_OBJECT_TYPE_LINE
    }
}

/// A player subject followed by a player predicate (or by a coordinated
/// subject). `you control`, `you may` and other player verbs stay with
/// their own readers: the frame does not claim them.
fn read_optional_player_subject(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<StaticPlayerSubjectReading>> {
    let claimed = if let Some((_, width)) = static_player_possessive_width(cursor) {
        let mut ahead = cursor.clone();
        ahead.advance_to(ahead.position() + width).is_ok()
    } else if let Some((_, width)) = static_player_subject_width(cursor) {
        let mut ahead = cursor.clone();
        ahead.advance_to(ahead.position() + width).is_ok()
            && (static_player_predicate_starts(&ahead)
                || ahead.peek() == Some(",")
                || word_in(ahead.peek(), &["and"]))
    } else {
        false
    };
    if !claimed {
        return Ok(None);
    }
    recognize_static_player_subject(cursor).map(Some)
}

/// The predicate list of a player subject (CR 604.1): each predicate is the
/// shared player-predicate child, lowered on the same population. `and`
/// followed by another player subject starts an independent clause with its
/// own population (`you can't lose the game and your opponents can't …`).
fn read_player_predicates(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
    reading: StaticPlayerSubjectReading,
    mut condition: Option<StaticConditionNode>,
    committed: &mut bool,
) -> MachineResult<(Vec<Value>, Option<StaticConditionNode>)> {
    let mut reading = reading;
    let mut players = lower_static_player_subject(cursor, reading.subject, input.face_type_line)?;
    let mut modifiers = Vec::new();
    let mut keywords = false;
    loop {
        cursor.enter("static.continuous.player-predicate");
        if !reading.possessive {
            cursor.require(
                static_player_predicate_starts(cursor),
                "a player predicate supported by the static frame",
            )?;
        }
        *committed = true;
        let predicate = recognize_static_player_predicate(cursor, reading)?;
        keywords |= matches!(predicate, StaticPlayerPredicateNode::HasKeywords(_));
        modifiers.extend(lower_static_player_predicate(cursor, &players, &predicate)?);
        cursor.enter("static.continuous.player-connector");
        if cursor.peek() == Some(",") && {
            let mut ahead = cursor.clone();
            ahead.advance_to(ahead.position() + 1).is_ok()
                && (static_player_predicate_starts(&ahead)
                    || (word_in(ahead.peek(), &["and"]) && {
                        let mut after = ahead.clone();
                        after.advance_to(after.position() + 1).is_ok()
                            && static_player_predicate_starts(&after)
                    }))
        } {
            cursor.consume(",")?;
            if word_in(cursor.peek(), &["and"]) {
                cursor.consume("and")?;
            }
            continue;
        }
        if word_in(cursor.peek(), &["and"]) {
            cursor.consume("and")?;
            if !static_player_predicate_starts(cursor) {
                // An independent clause with its own player subject.
                cursor.enter("static.continuous.player-clause");
                let subject = read_optional_player_subject(cursor)?;
                let next = cursor
                    .require_value(subject, "a player predicate or a player clause after `and`")?;
                reading = next;
                players =
                    lower_static_player_subject(cursor, reading.subject, input.face_type_line)?;
            }
            continue;
        }
        if trailing_condition_starts(cursor) {
            cursor.require(condition.is_none(), "one condition for the static ability")?;
            cursor.enter("static.continuous.trailing-condition");
            condition = Some(read_trailing_condition(cursor, input, false, false, false)?);
        }
        cursor.enter("static.continuous.player-terminator");
        cursor.consume(".")?;
        break;
    }
    if (keywords || condition.is_some() || reads_mana_value_parity(&modifiers))
        && cursor.peek() == Some("(")
    {
        // CR 207.2: the reminder of a granted player keyword, of the
        // condition's term, or of a parity (`(Zero is even.)`, CR 202.3).
        read_closing_reminder(cursor)?;
    }
    cursor.enter("static.continuous.complete");
    cursor.finish()?;
    Ok((modifiers, condition))
}

/// Whether a modifier reads the parity of a mana value, whose printed
/// reminder (`(Zero is even.)`) restates CR 202.3 without rules meaning.
fn reads_mana_value_parity(modifiers: &[Value]) -> bool {
    modifiers.iter().any(|modifier| {
        modifier
            .to_string()
            .contains("\"kind\":\"manaValueParity\"")
    })
}

/// One trailing, balanced parenthetical that closes the ability (CR 207.2).
/// A parenthetical followed by more text is not a reminder.
fn read_closing_reminder(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("static.continuous.keyword-reminder");
    cursor.consume("(")?;
    while cursor.peek().is_some_and(|raw| raw != ")" && raw != "(") {
        cursor.advance_to(cursor.position() + 1)?;
    }
    cursor.consume(")")?;
    cursor.enter("static.continuous.keyword-reminder.end");
    cursor.finish()
}

/// How a sentence after the first relates to the earlier sentences of the
/// same subject.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ContinuationKind {
    /// The first sentence, or `It has flying.`: independent predicates.
    Plain,
    /// `It gets +3/+1 instead as long as C`: replaces the earlier predicate
    /// of the same kind while C holds.
    Instead,
    /// `Otherwise, PREDICATES`: applies while the previous sentence's
    /// condition does not hold.
    Otherwise,
}

/// One sentence of a static ability's subject and the modifiers it read.
struct StaticSentence {
    first_modifier: usize,
    condition: Option<StaticConditionNode>,
    kind: ContinuationKind,
}

/// The predicate list of an object subject, its continuation sentences and
/// its closing reminder.
fn read_object_predicates(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
    subject: &StaticObjectSubject,
    condition: Option<StaticConditionNode>,
    committed: &mut bool,
) -> MachineResult<(Vec<Value>, Option<StaticConditionNode>)> {
    let objects = &subject.objects;
    let subject_predicate = &subject.predicate;
    let subject_number = subject.number;
    let source_subject = *objects == self_ref();
    let attached_subject = objects["kind"] == "attachedPermanent";
    // `Each land gets +2/+2 as long as it's a creature`: `each` distributes
    // the singular subject over a battlefield collection, so a trailing
    // condition's `it` denotes each affected permanent (CR 611.3a).
    let distributed_subject = subject_number == TypeChangeNumber::Singular
        && !source_subject
        && !attached_subject
        && objects["kind"] == "permanents";
    // The modified object is not the source: `it` / `its` in an amount names
    // each affected object (CR 611.3a), which the engine evaluates once per
    // object (`affectedObject`).
    let affected_subject = attached_subject || distributed_subject;
    let mut modifiers = Vec::new();
    let mut granted = Vec::new();
    let mut changes_types = false;
    // A color-setting predicate (CR 105.3): its reminder (`It's still an
    // artifact.`) restates the object's other characteristics.
    let mut changes_colors = false;
    let mut goaded = false;
    // `This effect doesn't remove this Aura|Auras.` after a protection grant.
    let mut spared_auras: Option<&'static str> = None;
    let mut sentences = vec![StaticSentence {
        first_modifier: 0,
        condition,
        kind: ContinuationKind::Plain,
    }];
    // `Enchanted creature's activated abilities …`: the possessed noun is
    // read without a pronoun; `It's a Dragon …`: the copula is contracted.
    let mut possessed_start = subject.possessive;
    let mut contracted_copula = subject.contracted_copula;
    // `has vigilance if it's white, hexproof if it's blue, …`: a series of
    // conditional predicates, each its own sentence gated by its own
    // condition (CR 611.3a). A gapped member reuses the previous verb.
    let continuation = ContinuationSubject {
        number: subject_number,
        source_subject,
        attached_subject,
        distributed_subject,
    };
    let mut previous_head: Option<StaticPredicateHead>;
    let mut gapped_head: Option<StaticPredicateHead> = None;
    let mut conditional_series: Vec<usize> = Vec::new();
    loop {
        cursor.enter("static.continuous.predicate");
        let verb = cursor
            .peek()
            .map(str::to_ascii_lowercase)
            .ok_or_else(|| cursor.fail("a continuous predicate"))?;
        let gapped = gapped_head.is_some();
        let head = if let Some(head) = gapped_head.take() {
            Some(head)
        } else if possessed_start {
            possessed_start = false;
            Some(StaticPredicateHead::PossessedAbilities)
        } else if contracted_copula {
            contracted_copula = false;
            Some(StaticPredicateHead::ContractedCopula(subject_number))
        } else {
            static_predicate_head(cursor)
        };
        cursor.require(
            !subject.source_bound_amounts || matches!(head, Some(StaticPredicateHead::Combat)),
            "a combat restriction, the one predicate that binds the subject's source-relative amount",
        )?;
        previous_head = head;
        let mut base_statistics_read = false;
        match head {
            Some(StaticPredicateHead::Combat) => {
                // The shared combat clause (CR 508.1c-d, 509.1b-c) lowers on
                // the same objects as every other predicate of this subject.
                let mut clauses = Vec::new();
                recognize_combat_clause(
                    cursor,
                    CombatClauseContext::Static,
                    committed,
                    &mut clauses,
                    &mut None,
                )?;
                cursor.enter("static.continuous.combat-clause.lowering");
                cursor.require(
                    !subject.source_bound_amounts
                        || clauses.iter().all(combat_clause_binds_source_amounts),
                    "a combat clause whose objects the engine binds for the source",
                )?;
                for clause in &clauses {
                    modifiers.push(lower_static_combat_clause(cursor, objects, clause)?);
                }
            }
            Some(StaticPredicateHead::ModifyStats) => {
                if !gapped {
                    cursor.consume(&verb)?;
                }
                *committed = true;
                if word_in(cursor.peek(), &["an"]) && word_in(cursor.peek_ahead(1), &["additional"])
                {
                    // `it gets an additional +1/+0` (CR 613.4c): the bonus is
                    // added to every other P/T change the object has; the
                    // determiner states no other quantity.
                    cursor.enter("static.continuous.additional-delta");
                    cursor.consume_phrase(&["an", "additional"])?;
                }
                if !cursor
                    .peek_token()
                    .is_some_and(|token| token.token_type == "counterValue")
                {
                    let (power, toughness) = read_where_x_power_toughness_delta(
                        cursor,
                        source_subject,
                        affected_subject,
                    )?;
                    modifiers.push(json!({
                        "kind": "modifyPowerToughness",
                        "objects": objects.clone(),
                        "power": power,
                        "toughness": toughness,
                    }));
                } else {
                    let mut chained = false;
                    loop {
                        let delta = recognize_signed_power_toughness_delta(cursor)?;
                        // The count may name the source (`for each counter on NAME`).
                        let names = cursor.replace_source_names(Some(input.name_links.into()));
                        let scale =
                            read_optional_for_each_count(cursor, source_subject, affected_subject);
                        cursor.replace_source_names(names);
                        let scale = scale?;
                        if chained {
                            cursor.require(
                                scale.is_some(),
                                "a coordinated P/T change scaled by its own `for each` count",
                            )?;
                        }
                        let scaled = |amount: i64| match &scale {
                            None => integer(amount),
                            Some(_) if amount == 0 => integer(0),
                            Some(count) if amount == 1 => count.clone(),
                            Some(count) => json!({
                                "kind": "multiply", "left": integer(amount), "right": count.clone(),
                            }),
                        };
                        modifiers.push(json!({
                            "kind": "modifyPowerToughness",
                            "objects": objects.clone(),
                            "power": scaled(delta.power),
                            "toughness": scaled(delta.toughness),
                        }));
                        // `gets +1/+1 for each creature you control and +1/+1
                        // for each Aura you control`: the verb's next scaled
                        // delta, a P/T change of its own (CR 613.4c).
                        let another_delta = scale.is_some()
                            && word_in(cursor.peek(), &["and"])
                            && cursor
                                .token_slice(cursor.position() + 1, cursor.position() + 2)
                                .first()
                                .is_some_and(|token| token.token_type == "counterValue");
                        if !another_delta {
                            break;
                        }
                        cursor.enter("static.continuous.scaled-delta.coordination");
                        cursor.consume("and")?;
                        chained = true;
                    }
                }
                if word_in(cursor.peek(), &["instead"]) {
                    // `It gets +3/+1 instead …` replaces the earlier delta.
                    cursor.enter("static.continuous.instead");
                    cursor.require(
                        sentences.len() > 1,
                        "`instead` in a sentence after the predicate it replaces",
                    )?;
                    cursor.consume("instead")?;
                    if let Some(sentence) = sentences.last_mut() {
                        sentence.kind = ContinuationKind::Instead;
                    }
                }
            }
            Some(StaticPredicateHead::Grant)
                if !gapped && word_in(cursor.peek_ahead(1), &["base"]) =>
            {
                // `have base power and [base] toughness (P/T | each equal to
                // POSS PROPERTY)` (CR 613.4b, layer 7b).
                cursor.consume(&verb)?;
                *committed = true;
                cursor.enter("static.continuous.base-power-toughness");
                cursor.consume_phrase(&["base", "power", "and"])?;
                if word_in(cursor.peek(), &["base"]) {
                    cursor.consume("base")?;
                }
                cursor.consume("toughness")?;
                modifiers.push(read_base_stats_value(cursor, objects, subject_number)?);
                base_statistics_read = true;
            }
            Some(StaticPredicateHead::Grant)
                if !gapped
                    && word_in(cursor.peek_ahead(1), &["all"])
                    && word_in(cursor.peek_ahead(2), &["activated"]) =>
            {
                // `have all activated abilities of CARDS` (CR 113.6, 613.1f):
                // the activated abilities of every card of a population.
                cursor.consume(&verb)?;
                *committed = true;
                let names = cursor.replace_source_names(Some(input.name_links.into()));
                let modifier = read_granted_card_activated_abilities(cursor, objects);
                cursor.replace_source_names(names);
                modifiers.push(modifier?);
            }
            Some(StaticPredicateHead::Grant) => {
                if !gapped {
                    cursor.consume(&verb)?;
                }
                *committed = true;
                cursor.enter("static.continuous.keywords");
                let grantee = granted_type_line(subject_predicate.as_ref());
                for keyword in recognize_granted_list_before_connector(cursor, grantee)?.keywords {
                    granted.push(keyword.clone());
                    modifiers.push(match keyword {
                        KeywordAtomNode::Quoted(ability) => {
                            lower_static_quoted_ability(cursor, objects, ability)?
                        }
                        KeywordAtomNode::Parameterless(keyword) => json!({
                            "kind": "grantKeyword",
                            "objects": objects.clone(),
                            "keyword": keyword.canonical_name(),
                        }),
                        KeywordAtomNode::Ward { cost } => json!({
                            "kind": "grantWard",
                            "objects": objects.clone(),
                            "cost": lower_ward_cost(cursor, &cost)?,
                        }),
                        KeywordAtomNode::Protection { qualities } => json!({
                            "kind": "grantProtection",
                            "objects": objects.clone(),
                            "from": lower_protection_qualities(&qualities),
                        }),
                        // CR 702.14c: the typed landwalk rule of the grantee.
                        KeywordAtomNode::Landwalk(node) => json!({
                            "kind": "grantKeywordAbility",
                            "objects": objects.clone(),
                            "ability": {
                                "kind": "keywordAbility",
                                "source": self_ref(),
                                "ability": node.ability(),
                            },
                        }),
                        KeywordAtomNode::ManaCost(_) => {
                            return Err(cursor.fail(
                                "a granted keyword the engine reads from a static grant (a mana-cost keyword is read from the card itself)",
                            ));
                        }
                    });
                }
            }
            Some(
                head @ (StaticPredicateHead::Copula(_) | StaticPredicateHead::ContractedCopula(_)),
            ) => {
                let number = match head {
                    StaticPredicateHead::Copula(number)
                    | StaticPredicateHead::ContractedCopula(number) => number,
                    _ => unreachable!("matched copula heads"),
                };
                cursor.require(
                    number == subject_number,
                    "a copula agreeing in number with the static subject",
                )?;
                if matches!(head, StaticPredicateHead::Copula(_)) {
                    cursor.consume(&verb)?;
                }
                if word_in(cursor.peek(), &["goaded"]) {
                    // CR 701.15: the attached permanent is goaded by the
                    // source's controller for as long as it is attached.
                    cursor.enter("static.continuous.goaded");
                    *committed = true;
                    cursor.require(
                        *objects
                            == json!({ "kind": "attachedPermanent", "attachment": self_ref() }),
                        "a goaded permanent the source is attached to",
                    )?;
                    cursor.consume("goaded")?;
                    modifiers
                        .push(json!({ "kind": "goadAttachedPermanent", "attachment": self_ref() }));
                    goaded = true;
                } else if word_in(cursor.peek(), &["also"]) {
                    // `is also a Cleric, Rogue, Warrior, and Wizard` (CR
                    // 205.1b): `also` retains every prior type; the series
                    // of type nouns is one additive change.
                    cursor.enter("static.continuous.also-type");
                    *committed = true;
                    cursor.consume("also")?;
                    let change = read_additive_type_series(cursor, number)?;
                    let lands = subject_predicate.as_ref().is_some_and(|predicate| {
                        predicate.guarantees_card_type(ObjectCardType::Land)
                    });
                    cursor.enter("static.continuous.also-type.lowering");
                    modifiers.extend(
                        lower_continuous_type_change(objects, lands, &change)
                            .map_err(|expected| cursor.fail(expected))?,
                    );
                    changes_types = true;
                } else if all_creature_types_follow(cursor) {
                    // CR 205.3m: every creature type, in the creature
                    // subtype class (layer 4); the objects keep their card
                    // types and other subtypes.
                    cursor.enter("static.continuous.all-creature-types");
                    *committed = true;
                    let quantifier = cursor.peek().unwrap_or_default().to_string();
                    cursor.consume(&quantifier)?;
                    cursor.consume("creature")?;
                    let noun = cursor.peek().unwrap_or_default().to_string();
                    cursor.consume(&noun)?;
                    modifiers.push(json!({
                        "kind": "modifySubtypeSet",
                        "objects": objects.clone(),
                        "subtypeClass": "creature",
                        "mode": "all",
                    }));
                    changes_types = true;
                } else if word_in(cursor.peek(), &["the"])
                    && word_in(cursor.peek_ahead(1), &["chosen"])
                {
                    let modifier = read_chosen_type_addition(cursor, objects, number, committed)?;
                    if modifier["kind"] == "setStoredColor" {
                        changes_colors = true;
                    } else {
                        changes_types = true;
                    }
                    modifiers.push(modifier);
                } else if let Some(modifier) =
                    read_optional_color_predicate(cursor, objects, committed)?
                {
                    changes_colors = true;
                    modifiers.push(modifier);
                } else if let Some(statistics) = read_bare_power_toughness_copula(cursor) {
                    // `Enchanted creature is 1/1.`: a power and toughness
                    // alone after the copula sets the base values (CR
                    // 613.4b, layer 7b), as `has base power and toughness`.
                    cursor.enter("static.continuous.bare-power-toughness");
                    *committed = true;
                    modifiers.push(json!({
                        "kind": "setBasePowerToughness",
                        "objects": objects.clone(),
                        "power": integer(statistics.power),
                        "toughness": integer(statistics.toughness),
                    }));
                } else if let Some(complement) = read_characteristic_copula(cursor, number) {
                    // A complement stating more than types (power and
                    // toughness, colors, granted abilities, a retained type)
                    // is the shared characteristic-change complement.
                    *committed = true;
                    let lands = subject_predicate.as_ref().is_some_and(|predicate| {
                        predicate.guarantees_card_type(ObjectCardType::Land)
                    });
                    cursor.enter("static.continuous.characteristic-copula.lowering");
                    modifiers.extend(
                        lower_continuous_characteristic_complement(objects, lands, &complement)
                            .map_err(|expected| cursor.fail(expected))?,
                    );
                    for ability in complement.characteristics.abilities {
                        modifiers.push(lower_static_quoted_ability(cursor, objects, ability)?);
                    }
                    changes_types = true;
                } else {
                    cursor.enter("static.continuous.type-change");
                    cursor.require(
                        type_change_characteristics_start(cursor, number),
                        "a type-change characteristic or a color after the copula",
                    )?;
                    *committed = true;
                    let change = recognize_type_change_characteristics(cursor, number)?;
                    // A replacing land-subtype change needs a land-only subject.
                    let lands = subject_predicate.as_ref().is_some_and(|predicate| {
                        predicate.guarantees_card_type(ObjectCardType::Land)
                    });
                    cursor.enter("static.continuous.type-change.lowering");
                    modifiers.extend(
                        lower_continuous_type_change(objects, lands, &change)
                            .map_err(|expected| cursor.fail(expected))?,
                    );
                    changes_types = true;
                    if word_in(cursor.peek(), &["with"])
                        && word_in(cursor.peek_ahead(1), &["power", "base"])
                    {
                        // `an artifact creature with power and toughness each
                        // equal to its mana value` (CR 613.4b): the stated
                        // base power and toughness of the typed objects.
                        cursor.enter("static.continuous.type-change.with-stats");
                        cursor.consume("with")?;
                        if word_in(cursor.peek(), &["base"]) {
                            cursor.consume("base")?;
                        }
                        cursor.consume_phrase(&["power", "and"])?;
                        if word_in(cursor.peek(), &["base"]) {
                            cursor.consume("base")?;
                        }
                        cursor.consume("toughness")?;
                        modifiers.push(read_base_stats_value(cursor, objects, number)?);
                    }
                }
            }
            Some(StaticPredicateHead::NegatedCopula(number)) => {
                cursor.require(
                    number == subject_number,
                    "a negated copula agreeing in number with the static subject",
                )?;
                cursor.consume(&verb)?;
                *committed = true;
                modifiers.push(match cursor.peek().and_then(removable_supertype) {
                    Some(supertype) => {
                        // `NAME isn't legendary if it's a token` (CR
                        // 205.4b, 613.1d): the supertype alone is lost.
                        cursor.enter("static.continuous.supertype-removal");
                        let word = cursor.peek().unwrap_or_default().to_string();
                        cursor.consume(&word)?;
                        json!({
                            "kind": "removeSupertype",
                            "objects": objects.clone(),
                            "supertype": supertype,
                        })
                    }
                    None => read_card_type_removal(cursor, objects)?,
                });
            }
            Some(StaticPredicateHead::NegatedDo) => {
                cursor.consume(&verb)?;
                *committed = true;
                read_untap_step_exclusion(cursor)?;
                modifiers.push(json!({ "kind": "doesNotUntap", "objects": objects.clone() }));
            }
            Some(StaticPredicateHead::Entry) => {
                cursor.consume(&verb)?;
                *committed = true;
                if *objects == self_ref()
                    && word_in(cursor.peek(), &["tapped"])
                    && word_in(cursor.peek_ahead(1), &["and"])
                    && predicate_starts_at(cursor, 2)
                {
                    // `NAME enters tapped and doesn't untap ...` (CR 614.1d,
                    // 614.12): the source's own entry, coordinated with what
                    // it does afterwards in one ability. Alone, the entry is
                    // the replacement frame's.
                    cursor.enter("static.continuous.source-entry");
                    cursor.consume("tapped")?;
                    modifiers.push(json!({
                        "kind": "permanentsEnterTapped", "objects": objects.clone(),
                    }));
                } else {
                    modifiers.extend(read_collection_entry_modifications(cursor, input, objects)?);
                }
            }
            Some(StaticPredicateHead::AbilityLoss) => {
                cursor.consume(&verb)?;
                *committed = true;
                cursor.enter("static.continuous.ability-loss");
                if word_in(cursor.peek(), &["all"]) && word_in(cursor.peek_ahead(1), &["other"]) {
                    // `loses all other abilities, card types, and creature
                    // types`: what the same effect does not itself give.
                    read_other_characteristic_loss(cursor, objects, &modifiers)?;
                } else if word_in(cursor.peek(), &["all"]) {
                    cursor.consume_phrase(&["all", "abilities"])?;
                    if word_in(cursor.peek(), &["except"]) {
                        // `lose all abilities except CLASS` (CR 613.1f): the
                        // retained class is a typed slot. Only the mana
                        // ability class (CR 605.1a) is known; another class
                        // stops here instead of widening the loss.
                        cursor.consume("except")?;
                        cursor.enter("static.continuous.ability-loss.exception");
                        cursor.consume_phrase(&["mana", "abilities"])?;
                        modifiers.push(json!({
                            "kind": "loseAllAbilitiesExcept",
                            "objects": objects.clone(),
                            "except": "manaAbilities",
                        }));
                    } else {
                        modifiers.push(
                            json!({ "kind": "loseAllAbilities", "objects": objects.clone() }),
                        );
                    }
                } else {
                    // `lose(s) KEYWORDS` (CR 613.1f).
                    modifiers.push(read_keyword_loss(cursor, objects)?);
                }
            }
            Some(StaticPredicateHead::KeywordProhibition) => {
                // `can't have or gain KEYWORDS`: the objects don't have them
                // whatever grants them (CR 613.1f).
                *committed = true;
                cursor.enter("static.continuous.keyword-prohibition");
                read_prohibition_word(cursor)?;
                cursor.consume_phrase(&["have", "or", "gain"])?;
                modifiers.push(read_keyword_loss(cursor, objects)?);
            }
            Some(StaticPredicateHead::Ability)
                if word_in(cursor.peek_ahead(1), &["be"])
                    && word_in(cursor.peek_ahead(2), &["blocked"])
                    && word_in(cursor.peek_ahead(3), &["as"]) =>
            {
                // `can be blocked as though they didn't have swampwalk`
                // (CR 702.14): the objects keep the keyword; only its
                // blocking restriction is ignored.
                cursor.consume("can")?;
                *committed = true;
                cursor.enter("static.continuous.evasion-exception");
                cursor.consume_phrase(&["be", "blocked", "as", "though"])?;
                read_subject_pronoun(cursor, subject_number)?;
                read_negated_have(cursor)?;
                cursor.enter("static.continuous.evasion-exception.keyword");
                let landwalk = cursor.require_value(
                    cursor.peek().and_then(lookup_landwalk_word),
                    "a landwalk keyword whose evasion is ignored (CR 702.14)",
                )?;
                let raw = cursor.peek().unwrap_or_default().to_string();
                cursor.consume(&raw)?;
                modifiers.push(json!({
                    "kind": "ignoreBlockEvasion",
                    "objects": objects.clone(),
                    "keyword": landwalk.keyword,
                }));
            }
            Some(StaticPredicateHead::Ability) if word_in(cursor.peek_ahead(1), &["boast"]) => {
                // `can boast twice [during each of your turns] rather than
                // once` (CR 702.142c, 606.3): to boast is to activate a boast
                // ability; the objects' boast abilities get one more use of
                // their once-each-turn limit, the shared activation
                // allowance over the boast class.
                cursor.consume("can")?;
                *committed = true;
                cursor.enter("static.continuous.boast-allowance");
                cursor.consume_phrase(&["boast", "twice"])?;
                let mut modifier = json!({
                    "kind": "additionalActivationsEachTurn",
                    "abilities": {
                        "excludesManaAbilities": true,
                        "class": "boast",
                        "sources": objects.clone(),
                    },
                    "amount": 1,
                });
                cursor.enter("static.continuous.boast-allowance.turn");
                if word_in(cursor.peek(), &["during"]) {
                    // Only during the allowance controller's own turns.
                    cursor.consume_phrase(&["during", "each", "of", "your", "turns"])?;
                    modifier["condition"] =
                        json!({ "kind": "duringControllerTurn", "player": controller() });
                } else {
                    cursor.consume_phrase(&["each", "turn"])?;
                }
                cursor.enter("static.continuous.boast-allowance.limit");
                cursor.consume_phrase(&["rather", "than", "once"])?;
                modifiers.push(modifier);
            }
            Some(StaticPredicateHead::Ability) if word_in(cursor.peek_ahead(1), &["only"]) => {
                // `can only attack alone` (CR 506.5, 508.1c): the creature
                // can't be declared as an attacker together with another.
                cursor.enter("static.continuous.attack-alone");
                cursor.consume_phrase(&["can", "only", "attack", "alone"])?;
                *committed = true;
                modifiers.push(json!({ "kind": "attackAlone", "object": objects.clone() }));
            }
            Some(StaticPredicateHead::Ability) => {
                cursor.consume("can")?;
                *committed = true;
                cursor.enter("static.continuous.defender-exception");
                cursor.consume_phrase(&["attack", "as", "though"])?;
                read_subject_pronoun(cursor, subject_number)?;
                read_negated_have(cursor)?;
                cursor.consume("defender")?;
                modifiers.push(json!({
                    "kind": "allowAttackWithDefender", "objects": objects.clone(),
                }));
            }
            Some(StaticPredicateHead::DamageAssignment) => {
                cursor.consume(&verb)?;
                *committed = true;
                cursor.enter("static.continuous.combat-damage-assignment");
                cursor.consume_phrase(&["combat", "damage", "equal", "to"])?;
                read_possessive(cursor, subject_number)?;
                cursor.consume_phrase(&["toughness", "rather", "than"])?;
                read_possessive(cursor, subject_number)?;
                cursor.consume("power")?;
                modifiers.push(json!({
                    "kind": "assignCombatDamageUsingToughness",
                    "objects": objects.clone(),
                    "onlyIfToughnessGreater": false,
                }));
            }
            Some(StaticPredicateHead::CounterProhibition) => {
                // CR 122.1: `can't have [KIND] counters put on it|them`.
                *committed = true;
                cursor.enter("static.continuous.counter-prohibition");
                read_prohibition_word(cursor)?;
                cursor.consume("have")?;
                let counter = if word_in(cursor.peek(), &["counters"]) {
                    None
                } else {
                    cursor.enter("static.continuous.counter-prohibition.kind");
                    Some(recognize_counter_name(cursor)?)
                };
                cursor.consume_phrase(&["counters", "put", "on"])?;
                read_object_pronoun(cursor, subject_number)?;
                let mut modifier = json!({ "kind": "preventCounters", "objects": objects.clone() });
                if let Some(counter) = counter {
                    modifier["counter"] = json!(counter.as_str());
                }
                modifiers.push(modifier);
            }
            Some(StaticPredicateHead::PassiveProhibition) => {
                *committed = true;
                modifiers.push(read_passive_prohibition(cursor, objects)?);
            }
            Some(StaticPredicateHead::PossessiveAbilities) => {
                cursor.enter("static.continuous.activation-prohibition");
                read_possessive(cursor, subject_number)?;
                *committed = true;
                modifiers.push(read_activation_prohibition(cursor, objects)?);
            }
            Some(StaticPredicateHead::PossessedAbilities) => {
                cursor.enter("static.continuous.activation-prohibition");
                *committed = true;
                modifiers.push(read_activation_prohibition(cursor, objects)?);
            }
            Some(StaticPredicateHead::BlockRequirement) => {
                *committed = true;
                cursor.enter("static.continuous.block-requirement");
                read_all_able_blockers(cursor)?;
                read_object_pronoun(cursor, subject_number)?;
                cursor.consume_phrase(&["do", "so"])?;
                modifiers.push(block_requirement_modifier(objects));
            }
            Some(StaticPredicateHead::KeywordActionContribution) => {
                *committed = true;
                modifiers.push(read_keyword_action_contribution(
                    cursor,
                    objects,
                    subject_number,
                    source_subject,
                )?);
            }
            None => {
                return Err(cursor.fail(
                    "a continuous predicate: `get(s)`, `have`/`has`, `is`/`are`, `isn't`, a combat clause, `doesn't untap`, `enter(s)`, `loses all abilities`, `can attack as though`, `assigns combat damage`, `can't have counters`, an activation prohibition or a block requirement",
                ));
            }
        }
        cursor.enter("static.continuous.connector");
        // A quoted ability that ends with its own period closes the sentence;
        // its reminder or a continuation sentence may follow.
        if quoted_sentence_just_closed(cursor)
            && (cursor.peek().is_none() || cursor.peek() == Some("("))
        {
            break;
        }
        if quoted_sentence_just_closed(cursor) {
            match read_continuation_start(cursor, &mut sentences, &modifiers, input, continuation)?
            {
                Some(contracted) => {
                    contracted_copula = contracted;
                    continue;
                }
                None => break,
            }
        }
        if (base_statistics_read || (gapped && matches!(head, Some(StaticPredicateHead::Grant))))
            && let Some(width) = coordinated_keyword_possession_at(cursor, subject_predicate)
        {
            // `has base power and toughness 5/5 and vigilance`: the verb's
            // next complement is a keyword list of the same grant.
            cursor.enter("static.continuous.possession.coordination");
            cursor.advance_to(cursor.position() + width)?;
            gapped_head = Some(StaticPredicateHead::Grant);
            continue;
        }
        if cursor.peek() == Some(",") && serial_predicate_follows(cursor) {
            // A serial comma before the next predicate verb (`is legendary,
            // gets +1/+1, and has flying`); `and` may follow the comma.
            cursor.consume(",")?;
            if cursor
                .peek()
                .is_some_and(|raw| raw.eq_ignore_ascii_case("and"))
            {
                cursor.consume("and")?;
            }
            continue;
        }
        match cursor.peek() {
            Some(raw) if raw.eq_ignore_ascii_case("and") => cursor.consume("and")?,
            Some(_) if trailing_condition_starts(cursor) => {
                // One trailing gate of the sentence (CR 611.3a): `as long as
                // C`, `if C`, `unless C` (not-C) or a turn condition (`during
                // your turn`), read by the shared condition readers.
                let sentence = sentences.last_mut().expect("one sentence at least");
                cursor.require(
                    sentence.condition.is_none(),
                    "one condition for the static ability",
                )?;
                cursor.enter("static.continuous.trailing-condition");
                sentence.condition = Some(read_trailing_condition(
                    cursor,
                    input,
                    source_subject,
                    attached_subject,
                    distributed_subject,
                )?);
                if let Some((width, gapped_member)) =
                    conditional_series_member_at(cursor, previous_head, subject_predicate)
                {
                    // `, [and] MEMBER CONDITION`: the next member of a
                    // series of conditional predicates opens its own
                    // sentence; it must state its own condition.
                    cursor.enter("static.continuous.conditional-series");
                    cursor.advance_to(cursor.position() + width)?;
                    sentences.push(StaticSentence {
                        first_modifier: modifiers.len(),
                        condition: None,
                        kind: ContinuationKind::Plain,
                    });
                    conditional_series.push(sentences.len() - 1);
                    if gapped_member {
                        gapped_head = previous_head;
                    }
                    continue;
                }
                cursor.enter("static.continuous.trailing-condition.terminator");
                cursor.consume(".")?;
                match read_continuation_start(
                    cursor,
                    &mut sentences,
                    &modifiers,
                    input,
                    continuation,
                )? {
                    Some(contracted) => contracted_copula = contracted,
                    None => break,
                }
            }
            Some(".") => {
                cursor.consume(".")?;
                if protection_aura_exception_starts(cursor) {
                    cursor.require(spared_auras.is_none(), "one Aura exception")?;
                    spared_auras = Some(read_protection_aura_exception(cursor)?);
                }
                match read_continuation_start(
                    cursor,
                    &mut sentences,
                    &modifiers,
                    input,
                    continuation,
                )? {
                    Some(contracted) => contracted_copula = contracted,
                    None => break,
                }
            }
            _ => return Err(cursor.fail("`and` or the end of the static ability")),
        }
    }
    if let Some(spared) = spared_auras {
        // CR 702.16c/d, 303.4d: the protection still applies to every
        // other quality and event; only the state-based removal of the
        // spared Auras is waived.
        cursor.enter("static.continuous.aura-exception.protection");
        let mut protections = 0;
        for modifier in &mut modifiers {
            if modifier["kind"] == "grantProtection" {
                modifier["sparesAuras"] = json!(spared);
                protections += 1;
            }
        }
        cursor.require(
            protections > 0 && attached_subject,
            "a protection granted to the enchanted permanent before the Aura exception",
        )?;
    }
    // A gated ability may close with the reminder of its condition's term
    // (`(Each {U} in the mana costs of permanents you control counts toward
    // your devotion to blue.)`, CR 700.5).
    let conditioned = sentences
        .iter()
        .any(|sentence| sentence.condition.is_some());
    // `loses all abilities (Mutating onto the creature won't give it new
    // abilities. …)` restates CR 613.1f; `modified creatures (Equipment,
    // Auras you control, and counters are modifications.)` restates the
    // term's definition (CR 700.9). Neither reminder has rules meaning.
    let loses_abilities = modifiers.iter().any(|modifier| {
        matches!(
            modifier["kind"].as_str(),
            Some("loseAllAbilities" | "loseAllAbilitiesExcept")
        )
    });
    let defines_modified = cursor
        .token_slice(0, cursor.position())
        .iter()
        .any(|token| token.raw.eq_ignore_ascii_case("modified"));
    if (!granted.is_empty()
        || changes_types
        || changes_colors
        || goaded
        || conditioned
        || loses_abilities
        || defines_modified
        || reads_mana_value_parity(&modifiers))
        && cursor.peek() == Some("(")
    {
        // CR 207.2: reminder text of a granted keyword or of a type change
        // (`They're still affected by summoning sickness.`) has no rules meaning.
        // Only one trailing, balanced parenthetical that closes the ability is
        // admitted. Schema validation is deferred: the shared reminder
        // schemas do not yet cover the official collection/attachment
        // wordings (136 abilities).
        read_closing_reminder(cursor)?;
    }
    cursor.enter("static.continuous.conditional-series.condition");
    cursor.require(
        conditional_series
            .iter()
            .all(|index| sentences[*index].condition.is_some()),
        "a condition of its own for each member of a series of conditional predicates",
    )?;
    cursor.enter("static.continuous.complete");
    cursor.finish()?;
    fold_distributed_conditions(cursor, &mut modifiers, &mut sentences)?;
    resolve_sentence_conditions(cursor, modifiers, sentences)
}

/// Whether the atom tests the member a distributive subject denotes.
fn reads_distributed_subject(atom: &ConditionAtom) -> bool {
    match atom {
        ConditionAtom::ObjectSatisfies(node) => {
            node.object == ConditionObjectReference::DistributedSubject
        }
        ConditionAtom::ObjectZone(node) => {
            node.object == ConditionObjectReference::DistributedSubject
        }
        ConditionAtom::ObjectControl(node) => {
            node.object == ConditionObjectReference::DistributedSubject
        }
        _ => false,
    }
}

/// The object predicate a condition states about each member of a
/// distributive subject: every atom tests that member's characteristics,
/// composed by the condition's own conjunction, disjunction and negation.
/// Any other atom (a zone, a controller, a player's state) has no
/// per-member reading here: `None`.
fn distributed_predicate(condition: &StaticConditionNode) -> Option<ObjectPredicate> {
    let operands = |operands: &[StaticConditionNode]| {
        operands
            .iter()
            .map(distributed_predicate)
            .collect::<Option<Vec<_>>>()
    };
    match condition {
        BooleanConditionNode::Atom(ConditionAtom::ObjectSatisfies(node))
            if node.object == ConditionObjectReference::DistributedSubject =>
        {
            Some(node.predicate.clone())
        }
        BooleanConditionNode::Atom(_) => None,
        BooleanConditionNode::And(children) => {
            operands(children).map(ObjectPredicate::Intersection)
        }
        BooleanConditionNode::Or(children) => operands(children).map(ObjectPredicate::Union),
        BooleanConditionNode::Not(child) => {
            distributed_predicate(child).map(|predicate| ObjectPredicate::Not(Box::new(predicate)))
        }
    }
}

/// `Each land gets +2/+2 as long as it's a creature` (CR 611.3a, 613.1):
/// the condition is evaluated for each member of the distributive subject
/// on its own, so it decides which permanents the sentence's modifiers
/// affect, never whether the whole ability applies. The member's
/// predicate is intersected with the affected objects of every modifier of
/// that sentence, and the sentence keeps no gate of its own. A condition
/// that mixes the member with any other proposition, or a sentence an
/// `instead` or `Otherwise` sentence reads, is refused explicitly.
fn fold_distributed_conditions(
    cursor: &mut OracleTokenCursor<'_>,
    modifiers: &mut [Value],
    sentences: &mut [StaticSentence],
) -> MachineResult<()> {
    for index in 0..sentences.len() {
        let Some(condition) = sentences[index].condition.as_ref() else {
            continue;
        };
        if !condition_any(condition, &reads_distributed_subject) {
            continue;
        }
        cursor.enter("static.continuous.distributed-condition");
        cursor.require(
            sentences[index].kind == ContinuationKind::Plain
                && sentences
                    .get(index + 1)
                    .is_none_or(|next| next.kind == ContinuationKind::Plain),
            "a per-member condition of a sentence no `instead` or `Otherwise` sentence reads",
        )?;
        let predicate = cursor.require_value(
            distributed_predicate(condition),
            "a condition whose every atom tests the characteristics of each member of the distributive subject",
        )?;
        let filter = lower_permanent_object_predicate(&predicate);
        cursor.require(
            !filter.is_null(),
            "a per-member characteristic that lowers to a permanent filter",
        )?;
        let end = sentences
            .get(index + 1)
            .map_or(modifiers.len(), |next| next.first_modifier);
        let first = sentences[index].first_modifier;
        cursor.require(
            first < end
                && modifiers[first..end]
                    .iter()
                    .all(|modifier| modifier["objects"]["kind"] == "permanents"),
            "modifiers over the permanents of the distributive subject",
        )?;
        for modifier in &mut modifiers[first..end] {
            let objects = &mut modifier["objects"];
            let restricted = match objects.get("where") {
                Some(existing) if !existing.is_null() => {
                    and(vec![existing.clone(), filter.clone()])
                }
                _ => filter.clone(),
            };
            objects["where"] = restricted;
        }
        sentences[index].condition = None;
    }
    Ok(())
}

/// What a continuation sentence needs to know about its subject: the
/// subject's number, whether the subject is the source (restated by name),
/// and the subject roles a leading condition's `it` may denote.
#[derive(Clone, Copy)]
struct ContinuationSubject {
    number: TypeChangeNumber,
    source_subject: bool,
    attached_subject: bool,
    distributed_subject: bool,
}

/// After a sentence's period: `Otherwise, PREDICATES`, or the same subject
/// followed by a predicate (`It has flying.`, `Its activated abilities …`,
/// `It's a Dragon …`, `They also have vigilance`, the source restated by its
/// name), optionally after a leading gate of that sentence (`As long as it's
/// red, it has trample.`, `If it's a Warrior, it gets +2/+1 instead.`, CR
/// 611.3a). Returns whether the copula was contracted into the pronoun, or
/// `None` when no continuation follows.
fn read_continuation_start(
    cursor: &mut OracleTokenCursor<'_>,
    sentences: &mut Vec<StaticSentence>,
    modifiers: &[Value],
    input: &AbilityInput<'_>,
    subject: ContinuationSubject,
) -> MachineResult<Option<bool>> {
    let first_modifier = modifiers.len();
    if word_in(cursor.peek(), &["otherwise"]) && cursor.peek_ahead(1) == Some(",") {
        cursor.enter("static.continuous.otherwise");
        cursor.consume("otherwise")?;
        cursor.consume(",")?;
        sentences.push(StaticSentence {
            first_modifier,
            condition: None,
            kind: ContinuationKind::Otherwise,
        });
        let contracted = read_continuation_pronoun(cursor, input, subject)?;
        return Ok(Some(contracted));
    }
    if as_long_as_starts(cursor)
        || (word_in(cursor.peek(), &["if"]) && !word_in(cursor.peek_ahead(1), &["able"]))
    {
        // `As long as C, SUBJECT PREDICATES.`: the sentence's own gate, read
        // by the same condition reader as a trailing gate. The sentence is
        // this subject's only when its subject follows the comma.
        let mut trial = cursor.clone();
        trial.enter("static.continuous.continuation.leading-condition");
        let condition = read_trailing_condition(
            &mut trial,
            input,
            subject.source_subject,
            subject.attached_subject,
            subject.distributed_subject,
        )?;
        if trial.peek() != Some(",") {
            return Ok(None);
        }
        trial.advance_to(trial.position() + 1)?;
        if !continuation_subject_follows(&trial, input, subject) {
            return Ok(None);
        }
        *cursor = trial;
        cursor.enter("static.continuous.continuation");
        sentences.push(StaticSentence {
            first_modifier,
            condition: Some(condition),
            kind: ContinuationKind::Plain,
        });
        return read_continuation_pronoun(cursor, input, subject).map(Some);
    }
    if !continuation_subject_follows(cursor, input, subject) {
        return Ok(None);
    }
    cursor.enter("static.continuous.continuation");
    sentences.push(StaticSentence {
        first_modifier,
        condition: None,
        kind: ContinuationKind::Plain,
    });
    read_continuation_pronoun(cursor, input, subject).map(Some)
}

/// Whether the subject of a continuation sentence starts at the cursor and a
/// predicate follows it: the subject pronoun (`it`, `they`, optionally
/// `also`), its contraction with the copula, its possessive before
/// `activated abilities`, or the source restated by its name or `this NOUN`
/// when the source is the subject. Lexical and trial lookahead only.
fn continuation_subject_follows(
    cursor: &OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
    subject: ContinuationSubject,
) -> bool {
    let (pronoun, possessive, contraction) = match subject.number {
        TypeChangeNumber::Singular => ("it", "its", "it's"),
        TypeChangeNumber::Plural => ("they", "their", "they're"),
    };
    let head_at = |offset: usize| {
        let mut ahead = cursor.clone();
        ahead.advance_to(ahead.position() + offset).is_ok()
            && static_predicate_head(&ahead).is_some()
    };
    if word_in(cursor.peek(), &[pronoun]) {
        return head_at(1) || (word_in(cursor.peek_ahead(1), &["also"]) && head_at(2));
    }
    if word_in(cursor.peek(), &[contraction]) {
        return true;
    }
    if word_in(cursor.peek(), &[possessive]) {
        return static_predicate_head(cursor) == Some(StaticPredicateHead::PossessiveAbilities);
    }
    if subject.source_subject
        && source_reference_starts_at(
            cursor.position(),
            cursor.peek(),
            input.name_links,
            input.name_resolution_failure,
        )
    {
        let mut trial = cursor.clone();
        return recognize_source_reference(
            &mut trial,
            input.name_links,
            input.name_resolution_failure,
        )
        .is_ok()
            && static_predicate_head(&trial).is_some();
    }
    false
}

/// The subject of a continuation (`it`, `they`, `it's`, `they also`, or the
/// source restated); a possessive pronoun stays for the predicate it
/// introduces.
fn read_continuation_pronoun(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
    subject: ContinuationSubject,
) -> MachineResult<bool> {
    let (pronoun, possessive, contraction) = match subject.number {
        TypeChangeNumber::Singular => ("it", "its", "it's"),
        TypeChangeNumber::Plural => ("they", "their", "they're"),
    };
    if word_in(cursor.peek(), &[possessive]) {
        return Ok(false);
    }
    if word_in(cursor.peek(), &[contraction]) {
        let raw = cursor.peek().unwrap_or_default().to_string();
        cursor.consume(&raw)?;
        return Ok(true);
    }
    if word_in(cursor.peek(), &[pronoun]) {
        let raw = cursor.peek().unwrap_or_default().to_string();
        cursor.consume(&raw)?;
        if word_in(cursor.peek(), &["also"]) && {
            let mut ahead = cursor.clone();
            ahead.advance_to(ahead.position() + 1).is_ok()
                && static_predicate_head(&ahead).is_some()
        } {
            // `they also have vigilance`: `also` restates that the
            // predicate adds to the subject's earlier ones.
            cursor.consume("also")?;
        }
        return Ok(false);
    }
    cursor.require(
        subject.source_subject,
        "the subject pronoun of a continuation sentence",
    )?;
    cursor.enter("static.continuous.continuation.source");
    recognize_source_reference(cursor, input.name_links, input.name_resolution_failure)?;
    Ok(false)
}

/// Modifier kinds whose own `condition` the engine evaluates.
fn modifier_takes_own_condition(modifier: &Value) -> bool {
    matches!(
        modifier["kind"].as_str(),
        Some(
            "modifyPowerToughness"
                | "grantKeyword"
                | "setBasePowerToughness"
                | "setPower"
                | "doesNotUntap"
                | "loseAllAbilities"
                | "loseKeywords"
                | "preventCounters"
                | "cantBeTargeted"
                | "cantBeSacrificed"
                | "cantBecomeUntapped"
                | "allowAttackWithDefender"
                | "removeCardTypeWhile"
                | "setCardTypes"
                | "modifySubtypeSet"
        )
    )
}

/// The gate of each sentence (CR 611.3a). One sentence keeps the historical
/// rule-level condition. Several sentences gate their own modifiers: an
/// `Otherwise` sentence applies while the previous condition is false, and
/// an `instead` sentence suspends the earlier modifiers it replaces while its
/// condition holds. A card-type removal always carries its own condition.
fn resolve_sentence_conditions(
    cursor: &OracleTokenCursor<'_>,
    mut modifiers: Vec<Value>,
    sentences: Vec<StaticSentence>,
) -> MachineResult<(Vec<Value>, Option<StaticConditionNode>)> {
    cursor.require(
        sentences
            .iter()
            .all(|sentence| sentence.condition.is_none())
            || !modifiers.iter().any(|modifier| {
                modifier["kind"] == "permanentsEnterTapped" && modifier["objects"] == self_ref()
            }),
        "an unconditional entry of the source itself",
    )?;
    if sentences.len() == 1 {
        let sentence = sentences.into_iter().next().expect("one sentence");
        // The engine reads a card-type removal's own condition (CR 205.1a);
        // it is the same continuously evaluated gate as the rule's.
        for modifier in &mut modifiers {
            if modifier["kind"] == "removeCardTypeWhile" {
                let condition = cursor.require_value(
                    sentence.condition.as_ref(),
                    "a condition while the card type is removed (`as long as …, it isn't a TYPE`)",
                )?;
                modifier["condition"] = lower_condition(condition);
            }
        }
        return Ok((modifiers, sentence.condition));
    }
    let mut gates: Vec<Option<StaticConditionNode>> = vec![None; modifiers.len()];
    let and = |left: Option<StaticConditionNode>, right: StaticConditionNode| match left {
        None => right,
        Some(left) => BooleanConditionNode::And(vec![left, right]),
    };
    for index in 0..sentences.len() {
        let sentence = &sentences[index];
        let end = sentences
            .get(index + 1)
            .map_or(modifiers.len(), |next| next.first_modifier);
        let gate = match sentence.kind {
            ContinuationKind::Plain => sentence.condition.clone(),
            ContinuationKind::Instead => {
                let condition = cursor.require_value(
                    sentence.condition.clone(),
                    "a condition for the `instead` predicate",
                )?;
                // Suspend each earlier modifier of the same kind on the same
                // objects while the replacing predicate applies.
                for replacing in sentence.first_modifier..end {
                    for earlier in 0..sentence.first_modifier {
                        if modifiers[earlier]["kind"] == modifiers[replacing]["kind"]
                            && modifiers[earlier]["objects"] == modifiers[replacing]["objects"]
                        {
                            gates[earlier] = Some(and(
                                gates[earlier].take(),
                                BooleanConditionNode::Not(Box::new(condition.clone())),
                            ));
                        }
                    }
                }
                Some(condition)
            }
            ContinuationKind::Otherwise => {
                cursor.require(
                    sentence.condition.is_none(),
                    "an `Otherwise` sentence without its own condition",
                )?;
                let previous = cursor.require_value(
                    index
                        .checked_sub(1)
                        .and_then(|previous| sentences[previous].condition.clone()),
                    "a conditional sentence before `Otherwise`",
                )?;
                Some(BooleanConditionNode::Not(Box::new(previous)))
            }
        };
        if let Some(gate) = gate {
            for slot in &mut gates[sentence.first_modifier..end] {
                *slot = Some(and(slot.take(), gate.clone()));
            }
        }
    }
    cursor.require(
        modifiers
            .iter()
            .zip(&gates)
            .all(|(modifier, gate)| gate.is_none() || modifier_takes_own_condition(modifier)),
        "conditional sentences whose modifiers the engine gates individually",
    )?;
    for (modifier, gate) in modifiers.iter_mut().zip(gates) {
        if let Some(gate) = gate {
            modifier["condition"] = lower_condition(&gate);
        }
    }
    cursor.require(
        modifiers.iter().all(|modifier| {
            modifier["kind"] != "removeCardTypeWhile" || modifier.get("condition").is_some()
        }),
        "a condition while the card type is removed (`as long as …, it isn't a TYPE`)",
    )?;
    Ok((modifiers, None))
}

/// `is the chosen type in addition to its other types` (CR 205.1b, 205.3m):
/// the source adds the creature type stored as it entered (the entry
/// choice's `chosenCreatureType` binding, validated with the card). Only the
/// source itself has an engine primitive for the stored type.
fn read_chosen_type_addition(
    cursor: &mut OracleTokenCursor<'_>,
    objects: &Value,
    number: TypeChangeNumber,
    committed: &mut bool,
) -> MachineResult<Value> {
    cursor.enter("static.continuous.chosen-type");
    cursor.consume_phrase(&["the", "chosen"])?;
    *committed = true;
    if word_in(cursor.peek(), &["color"]) {
        // `is|are the chosen color` (CR 105.3, layer 5): the color the
        // source stored as it entered sets the color of every object of the
        // subject. Card composition binds the decision to the face's unique
        // `As ... enters, choose a color` producer, or rejects the rule.
        cursor.enter("static.continuous.chosen-color");
        cursor.consume("color")?;
        cursor.require(
            !word_in(cursor.peek(), &["in"]),
            "a chosen color that replaces the objects' colors (adding it to their other colors has no static layer-5 primitive)",
        )?;
        return Ok(json!({
            "kind": "setStoredColor",
            "objects": objects.clone(),
            "decisionId": crate::oracle::contextual_binding::RESOLUTION_COLOR_DECISION,
        }));
    }
    if word_in(cursor.peek(), &["creature"]) {
        cursor.consume("creature")?;
    }
    cursor.consume("type")?;
    cursor.enter("static.continuous.chosen-type.retention");
    cursor.consume_phrase(&["in", "addition", "to"])?;
    read_possessive(cursor, number)?;
    cursor.consume("other")?;
    if word_in(cursor.peek(), &["creature"]) {
        cursor.consume("creature")?;
    }
    cursor.consume("types")?;
    cursor.enter("static.continuous.chosen-type.object");
    cursor.require(
        *objects == self_ref(),
        "the source itself taking the chosen creature type",
    )?;
    Ok(json!({
        "kind": "addChosenSubtype",
        "object": self_ref(),
        "choice": chosen_creature_type(),
    }))
}

/// `all other ITEM (("," | "and" | ", and") ITEM)*` after `lose(s)`, ITEM :=
/// `card types` | `creature types` | `abilities`. `other` names what the
/// same effect gives: the card types or creature types it sets already
/// replace the prior ones (CR 205.1a-b), so those items confirm the setting
/// change they follow and add no modifier. Keeping the abilities the same
/// effect grants while removing every other one needs a layer-6 order the
/// engine does not apply to a static ability loss: that item fails
/// explicitly instead of dropping the granted abilities.
fn read_other_characteristic_loss(
    cursor: &mut OracleTokenCursor<'_>,
    objects: &Value,
    modifiers: &[Value],
) -> MachineResult<()> {
    cursor.consume_phrase(&["all", "other"])?;
    let sets = |kind: &str, check: &dyn Fn(&Value) -> bool| {
        modifiers.iter().any(|modifier| {
            modifier["kind"] == kind && modifier["objects"] == *objects && check(modifier)
        })
    };
    loop {
        cursor.enter("static.continuous.ability-loss.other");
        if word_in(cursor.peek(), &["card"]) {
            cursor.consume_phrase(&["card", "types"])?;
            cursor.require(
                sets("setCardTypes", &|_| true),
                "card types set by the same effect before `all other card types` (CR 205.1a)",
            )?;
        } else if word_in(cursor.peek(), &["creature"]) {
            cursor.consume_phrase(&["creature", "types"])?;
            cursor.require(
                sets("modifySubtypeSet", &|modifier| {
                    modifier["subtypeClass"] == "creature" && modifier["mode"] == "replace"
                }),
                "creature types set by the same effect before `all other creature types` (CR 205.1b)",
            )?;
        } else {
            cursor.enter("static.continuous.ability-loss.other-abilities");
            return Err(cursor.fail(
                "`card types` or `creature types` (a static loss that keeps the abilities the same effect grants needs a layer-6 order the engine does not apply, CR 613.7)",
            ));
        }
        let width = match cursor.peek() {
            Some(",") if word_in(cursor.peek_ahead(1), &["and"]) => 2,
            Some(",") => 1,
            Some(raw) if raw.eq_ignore_ascii_case("and") => 1,
            _ => break,
        };
        if !word_in(cursor.peek_ahead(width), &["abilities", "card", "creature"]) {
            break;
        }
        for _ in 0..width {
            let raw = cursor.peek().unwrap_or_default().to_string();
            cursor.consume(&raw)?;
        }
    }
    Ok(())
}

/// `[a | an] TYPES (("," | "and" | ", and") TYPES)*` after `is also` (CR
/// 205.1b): one additive type change naming every listed type. Each item is
/// the shared type-noun child; a connector belongs to the series only when a
/// type noun follows it, so a later predicate keeps its own connector.
fn read_additive_type_series(
    cursor: &mut OracleTokenCursor<'_>,
    number: TypeChangeNumber,
) -> MachineResult<TypeChangeCharacteristicsNode> {
    cursor.enter("static.continuous.also-type.series");
    if number == TypeChangeNumber::Singular {
        cursor.require(
            word_in(cursor.peek(), &["a", "an"]),
            "`a` or `an` before the types a singular subject also has",
        )?;
        let article = cursor.peek().unwrap_or_default().to_string();
        cursor.consume(&article)?;
    }
    let mut node = recognize_type_change_nouns(cursor, number)?;
    loop {
        let width = match cursor.peek() {
            Some(",") if word_in(cursor.peek_ahead(1), &["and"]) => 2,
            Some(",") => 1,
            Some(raw) if raw.eq_ignore_ascii_case("and") => 1,
            _ => break,
        };
        if !type_change_noun_at(cursor, width, number) {
            break;
        }
        cursor.enter("static.continuous.also-type.series.item");
        cursor.advance_to(cursor.position() + width)?;
        let item = recognize_type_change_nouns(cursor, number)?;
        cursor.require(
            item.subtypes
                .iter()
                .all(|subtype| !node.subtypes.contains(subtype))
                && item
                    .card_types
                    .iter()
                    .all(|card_type| !node.card_types.contains(card_type)),
            "distinct types in the series",
        )?;
        node.subtypes.extend(item.subtypes);
        node.card_types.extend(item.card_types);
    }
    node.retention = TypeChangeRetention::InAdditionToOtherTypes;
    Ok(node)
}

/// `every creature type` / `all creature types` after a copula (CR 205.3m).
fn all_creature_types_follow(cursor: &OracleTokenCursor<'_>) -> bool {
    let every = word_in(cursor.peek(), &["every"]) && word_in(cursor.peek_ahead(2), &["type"]);
    let all = word_in(cursor.peek(), &["all"]) && word_in(cursor.peek_ahead(2), &["types"]);
    (every || all) && word_in(cursor.peek_ahead(1), &["creature"])
}

/// `isn't a TYPE` (CR 205.1a): a source that is not that card type while
/// its condition holds. Only the source's own type can be removed.
fn read_card_type_removal(
    cursor: &mut OracleTokenCursor<'_>,
    objects: &Value,
) -> MachineResult<Value> {
    cursor.enter("static.continuous.type-removal");
    cursor.require(
        *objects == self_ref(),
        "a card-type removal on the source itself",
    )?;
    cursor.require(word_in(cursor.peek(), &["a", "an"]), "`a` or `an`")?;
    let article = cursor.peek().unwrap_or_default().to_string();
    cursor.consume(&article)?;
    let noun = cursor.peek().unwrap_or_default().to_string();
    let card_type = cursor.require_value(
        lookup_permanent_card_type(&noun, AcceptedForms::SingularOnly),
        "a permanent card type",
    )?;
    cursor.consume(&noun)?;
    Ok(json!({
        "kind": "removeCardTypeWhile",
        "object": self_ref(),
        "cardType": card_type.ir_name(),
    }))
}

/// The characteristic-change complement of a copula when it states more
/// than the type nouns the type-change child reads: power and toughness,
/// colors, supertypes, granted abilities or a retained type. `None` leaves
/// the copula to the type-change child and its own diagnostics.
fn read_characteristic_copula(
    cursor: &mut OracleTokenCursor<'_>,
    number: TypeChangeNumber,
) -> Option<BecomeTypesNode<()>> {
    let mut trial = cursor.clone();
    let complement = recognize_characteristic_copula_complement(&mut trial, number).ok()?;
    // A stated amount (`each equal to its mana value`) names each affected
    // object; the frame's own stats reader owns it, never the shared
    // complement's lowering.
    if complement
        .base_power_toughness()
        .is_some_and(|statistics| statistics.literal().is_none())
    {
        return None;
    }
    let states_more_than_types = complement.base_power_toughness().is_some()
        || complement.colors.is_some()
        || !complement.supertypes.is_empty()
        || !complement.characteristics.keywords.is_empty()
        || !complement.characteristics.abilities.is_empty()
        || matches!(complement.retention, TypeChangeRetention::StillA(_));
    if !states_more_than_types {
        return None;
    }
    *cursor = trial;
    Some(complement)
}

/// A literal power and toughness that is the whole copula complement (`is
/// 1/1.`, `is 1/1 and has ...`): no type noun follows, so it is no
/// characteristic or type change. Consumed only when complete.
fn read_bare_power_toughness_copula(
    cursor: &mut OracleTokenCursor<'_>,
) -> Option<PowerToughnessNode> {
    if !numeric_power_toughness_starts(cursor) {
        return None;
    }
    let mut trial = cursor.clone();
    let statistics = recognize_numeric_power_toughness(&mut trial)
        .ok()?
        .literal()?;
    let complete = trial
        .peek()
        .is_none_or(|raw| raw == "." || raw.eq_ignore_ascii_case("and"));
    if !complete {
        return None;
    }
    *cursor = trial;
    Some(statistics)
}

/// `KEYWORD ("," | "and" | ", and") KEYWORD …` lost by the subject's objects:
/// the shared keyword list, restricted to parameterless keywords.
fn read_keyword_loss(cursor: &mut OracleTokenCursor<'_>, objects: &Value) -> MachineResult<Value> {
    let mut keywords = Vec::new();
    for keyword in
        recognize_granted_list_before_connector(cursor, GRANTED_OBJECT_TYPE_LINE)?.keywords
    {
        match keyword {
            KeywordAtomNode::Parameterless(keyword) => keywords.push(keyword.canonical_name()),
            _ => {
                return Err(cursor.fail("a parameterless keyword the objects lose"));
            }
        }
    }
    Ok(json!({ "kind": "loseKeywords", "objects": objects.clone(), "keywords": keywords }))
}

/// `all activated abilities of all CARDS exiled with SOURCE` (CR 607.2a)
/// or `... of all CARDS in ZONE` after `have`: the shared linked-exile card
/// collection or the shared card population, whose cards lend their
/// activated abilities to the subject.
fn read_granted_card_activated_abilities(
    cursor: &mut OracleTokenCursor<'_>,
    objects: &Value,
) -> MachineResult<Value> {
    cursor.enter("static.continuous.card-activated-abilities");
    cursor.consume_phrase(&["all", "activated", "abilities", "of"])?;
    let mut linked = cursor.clone();
    if word_in(linked.peek(), &["all"]) {
        linked.consume("all")?;
    }
    if linked_exile_cards_starts(&linked) {
        *cursor = linked;
        let predicate = recognize_linked_exile_cards(cursor)?;
        return Ok(json!({
            "kind": "grantActivatedAbilitiesFromLinkedExile",
            "objects": objects.clone(),
            "cards": {
                "kind": "cards",
                "zone": { "kind": "exile", "player": { "kind": "eachPlayer" } },
                "where": lower_card_object_predicate(&predicate),
                "linkedSource": self_ref(),
            },
        }));
    }
    let population = recognize_card_population(cursor)?;
    cursor.enter("static.continuous.card-activated-abilities.zone");
    let cards = lower_card_population(cursor, &population)?;
    // One zone of one player: the zone the engine reads the cards from.
    cursor.require(
        cards["kind"] == "cardsInZone"
            && matches!(cards["zone"]["kind"].as_str(), Some("graveyard" | "exile"))
            && cards["zone"].get("player").is_some(),
        "the graveyard or exile of one player",
    )?;
    Ok(json!({
        "kind": "grantActivatedAbilitiesFromZone",
        "objects": objects.clone(),
        "cards": {
            "kind": "cards",
            "zone": cards["zone"].clone(),
            "where": cards.get("where").cloned().unwrap_or(Value::Null),
        },
    }))
}

/// `COLOR (("," | "and") COLOR)*`, `all colors` or `colorless` after the
/// copula (CR 105.3): a color-setting effect on the subject in layer 5.
fn read_optional_color_predicate(
    cursor: &mut OracleTokenCursor<'_>,
    objects: &Value,
    committed: &mut bool,
) -> MachineResult<Option<Value>> {
    if word_in(cursor.peek(), &["all"]) && word_in(cursor.peek_ahead(1), &["colors"]) {
        cursor.enter("static.continuous.color");
        *committed = true;
        cursor.consume_phrase(&["all", "colors"])?;
        return Ok(Some(
            json!({ "kind": "setAllColors", "objects": objects.clone() }),
        ));
    }
    if word_in(cursor.peek(), &["colorless"])
        && !cursor.peek_ahead(1).is_some_and(|raw| {
            lookup_permanent_card_type(raw, AcceptedForms::SingularOrPlural).is_some()
        })
    {
        cursor.enter("static.continuous.color");
        *committed = true;
        cursor.consume("colorless")?;
        return Ok(Some(
            json!({ "kind": "setColor", "objects": objects.clone(), "colors": [] }),
        ));
    }
    let color_at = |cursor: &OracleTokenCursor<'_>, offset: usize| {
        cursor
            .peek_ahead(offset)
            .and_then(crate::oracle::characteristic_vocabulary::lookup_card_color)
    };
    let Some(first) = color_at(&*cursor, 0) else {
        return Ok(None);
    };
    // `is black` sets a color; `is a black Zombie` is a type change.
    let mut width = 1;
    let mut colors = vec![first];
    loop {
        let connector = cursor.peek_ahead(width);
        let next = if connector == Some(",") && word_in(cursor.peek_ahead(width + 1), &["and"]) {
            2
        } else if connector == Some(",") || word_in(connector, &["and"]) {
            1
        } else {
            break;
        };
        match color_at(&*cursor, width + next) {
            Some(color) => {
                colors.push(color);
                width += next + 1;
            }
            None => break,
        }
    }
    let ends_predicate = {
        let mut ahead = cursor.clone();
        ahead.advance_to(ahead.position() + width).is_ok()
            && (ahead.peek().is_none_or(|raw| raw == "." || raw == ",")
                || word_in(ahead.peek(), &["and"])
                || trailing_condition_starts(&ahead))
    };
    if !ends_predicate {
        return Ok(None);
    }
    cursor.enter("static.continuous.color");
    *committed = true;
    cursor.advance_to(cursor.position() + width)?;
    Ok(Some(json!({
        "kind": "setColor",
        "objects": objects.clone(),
        "colors": colors.iter().map(|color| color.ir_symbol()).collect::<Vec<_>>(),
    })))
}

fn protection_aura_exception_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_in(cursor.peek(), &["this"])
        && word_in(cursor.peek_ahead(1), &["effect"])
        && word_in(cursor.peek_ahead(2), &["doesn't"])
        && word_in(cursor.peek_ahead(3), &["remove"])
}

/// `This effect doesn't remove this Aura.` / `... doesn't remove Auras.`:
/// the protection granted by this ability doesn't make this Aura (`source`)
/// or any Aura (`all`) fall off the protected permanent (CR 303.4d).
fn read_protection_aura_exception(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<&'static str> {
    cursor.enter("static.continuous.aura-exception");
    cursor.consume_phrase(&["this", "effect"])?;
    let raw = cursor.peek().unwrap_or_default().to_string();
    cursor.consume(&raw)?;
    cursor.consume("remove")?;
    let spared = if word_in(cursor.peek(), &["this"]) {
        cursor.consume_phrase(&["this", "aura"])?;
        "source"
    } else {
        cursor.consume("auras")?;
        "all"
    };
    cursor.enter("static.continuous.aura-exception.terminator");
    cursor.consume(".")?;
    Ok(spared)
}

/// `can't be the target(s) of …`, `can't be sacrificed`, `can't become
/// untapped`.
fn passive_prohibition_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    targeting_prohibition_starts(cursor)
        || (word_in(cursor.peek(), &["can't", "cannot"])
            && ((word_in(cursor.peek_ahead(1), &["be"])
                && word_in(cursor.peek_ahead(2), &["sacrificed"]))
                || (word_in(cursor.peek_ahead(1), &["become"])
                    && word_in(cursor.peek_ahead(2), &["untapped"]))))
}

/// One passive prohibition of the subject's objects, each its own
/// battlefield modifier:
///
/// - `can't be the target(s) of SOURCES` (CR 115.4): `cantBeTargeted`, one
///   branch per kind of targeting spell or ability with the source's
///   characteristics and controller (the shared targeting-source reader);
/// - `can't be sacrificed` (CR 701.21a): `cantBeSacrificed`;
/// - `can't become untapped` (CR 502.3, 701.26b): `cantBecomeUntapped`, for
///   the untap step and every untap effect.
fn read_passive_prohibition(
    cursor: &mut OracleTokenCursor<'_>,
    objects: &Value,
) -> MachineResult<Value> {
    cursor.enter("static.continuous.passive-prohibition");
    if targeting_prohibition_starts(cursor) {
        let node = recognize_targeting_prohibition(cursor)?;
        let sources = lower_targeting_prohibition_sources(cursor, &node)?;
        return Ok(json!({
            "kind": "cantBeTargeted",
            "objects": objects.clone(),
            "sources": sources,
        }));
    }
    read_prohibition_word(cursor)?;
    if word_in(cursor.peek(), &["be"]) {
        cursor.consume_phrase(&["be", "sacrificed"])?;
        return Ok(json!({ "kind": "cantBeSacrificed", "objects": objects.clone() }));
    }
    cursor.consume_phrase(&["become", "untapped"])?;
    Ok(json!({ "kind": "cantBecomeUntapped", "objects": objects.clone() }))
}

/// The `sources` branches of a lowered targeting prohibition (CR 115.4): one
/// per kind of targeting stack object, with the source's characteristics
/// (the shared card filter) and its controller relative to the prohibition's
/// controller. Every static parent that forbids targeting lowers through
/// this one reader.
pub(in crate::oracle::canonical) fn lower_targeting_prohibition_sources(
    cursor: &mut OracleTokenCursor<'_>,
    node: &TargetingProhibitionNode,
) -> MachineResult<Vec<Value>> {
    cursor.enter("static.continuous.targeting-prohibition.lowering");
    let mut sources = Vec::new();
    for branch in &node.branches {
        let mut source = json!({
            "stackObject": match branch.kind {
                TargetingSourceKind::Spell => "spell",
                TargetingSourceKind::Ability => "ability",
            },
        });
        if let Some(predicate) = &branch.source {
            let filter = lower_card_object_predicate(predicate);
            cursor.require(
                !filter.is_null(),
                "source characteristics the shared card filter represents",
            )?;
            source["where"] = filter;
        }
        if let Some(scope) = branch.controller {
            source["controller"] = match scope {
                ObjectControllerScope::AbilityController => controller(),
                ObjectControllerScope::OpponentOfAbilityController => {
                    json!({ "kind": "opponentsOf", "player": controller() })
                }
                ObjectControllerScope::NotAbilityController
                | ObjectControllerScope::EventPlayer
                | ObjectControllerScope::Player(_) => {
                    return Err(cursor.fail(
                        "a targeting controller relative to the ability controller (`you control`, `your opponents control`)",
                    ));
                }
            };
        }
        sources.push(source);
    }
    Ok(sources)
}

fn read_prohibition_word(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.require(
        word_in(cursor.peek(), &["can't", "cannot"]),
        "`can't` or `cannot`",
    )?;
    let raw = cursor.peek().unwrap_or_default().to_string();
    cursor.consume(&raw)
}

/// `it` / `them`, the object pronoun of the subject.
fn read_object_pronoun(
    cursor: &mut OracleTokenCursor<'_>,
    number: TypeChangeNumber,
) -> MachineResult<()> {
    cursor.consume(match number {
        TypeChangeNumber::Singular => "it",
        TypeChangeNumber::Plural => "them",
    })
}

/// `activated abilities can't be activated [unless they're mana abilities]`
/// (CR 602.5): the activated abilities of the subject's objects.
fn read_activation_prohibition(
    cursor: &mut OracleTokenCursor<'_>,
    objects: &Value,
) -> MachineResult<Value> {
    cursor.consume_phrase(&["activated", "abilities"])?;
    read_prohibition_word(cursor)?;
    cursor.consume_phrase(&["be", "activated"])?;
    let mut abilities = json!({ "kind": "activatedAbilities", "sources": objects.clone() });
    if word_in(cursor.peek(), &["unless"]) {
        cursor.enter("static.continuous.activation-prohibition.exception");
        cursor.consume("unless")?;
        cursor.require(
            word_in(cursor.peek(), &["they're"]),
            "`they're mana abilities`",
        )?;
        let raw = cursor.peek().unwrap_or_default().to_string();
        cursor.consume(&raw)?;
        cursor.consume_phrase(&["mana", "abilities"])?;
        abilities["where"] = json!({ "kind": "not", "operand": { "kind": "isManaAbility" } });
    }
    Ok(json!({ "kind": "prohibitActivation", "abilities": abilities }))
}

/// `Untap OBJECTS during each other player's untap step.` (CR 502.3): the
/// objects also untap during the untap step of every other player. The
/// objects are the shared static subject (the source or a collection).
fn read_other_player_untap_sentence(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
    committed: &mut bool,
) -> MachineResult<Value> {
    cursor.enter("static.continuous.other-player-untap");
    cursor.consume("untap")?;
    let subject = read_static_object_subject(cursor, input)?;
    cursor.require(!subject.possessive, "the untapped objects")?;
    cursor.enter("static.continuous.other-player-untap.step");
    cursor.consume_phrase(&["during", "each", "other"])?;
    *committed = true;
    cursor.require(
        word_in(cursor.peek(), &["player's"]),
        "`player's untap step`",
    )?;
    let raw = cursor.peek().unwrap_or_default().to_string();
    cursor.consume(&raw)?;
    cursor.consume_phrase(&["untap", "step", "."])?;
    cursor.enter("static.continuous.complete");
    cursor.finish()?;
    Ok(if subject.objects == self_ref() {
        json!({ "kind": "untapDuringOtherPlayersUntap", "object": self_ref() })
    } else {
        json!({ "kind": "untapDuringOtherPlayersUntap", "objects": subject.objects })
    })
}

/// `all creatures able to block`: every creature that could block the
/// subject must (CR 509.1c). A qualified blocker set has no primitive.
fn read_all_able_blockers(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.consume_phrase(&["all", "creatures", "able", "to", "block"])
}

fn block_requirement_modifier(objects: &Value) -> Value {
    json!({
        "kind": "grantKeyword",
        "objects": objects.clone(),
        "keyword": "allMustBlockIfAble",
    })
}

fn block_requirement_sentence_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_in(cursor.peek(), &["all"])
        && word_in(cursor.peek_ahead(1), &["creatures"])
        && word_in(cursor.peek_ahead(2), &["able"])
}

/// `All creatures able to block SUBJECT do so.`: the requirement's subject
/// is the shared static subject, in object position.
fn read_block_requirement_sentence(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
    committed: &mut bool,
) -> MachineResult<Value> {
    cursor.enter("static.continuous.block-requirement");
    read_all_able_blockers(cursor)?;
    *committed = true;
    let subject = read_static_object_subject(cursor, input)?;
    cursor.require(
        subject.number == TypeChangeNumber::Singular && !subject.possessive,
        "one attacker that every able creature must block",
    )?;
    cursor.enter("static.continuous.block-requirement.do-so");
    cursor.consume_phrase(&["do", "so", "."])?;
    cursor.enter("static.continuous.complete");
    cursor.finish()?;
    Ok(block_requirement_modifier(&subject.objects))
}

/// `Play with ...` / `Skip your ...` opening the ability: an imperative
/// player predicate whose subject is the controller.
fn imperative_player_predicate_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    (word_in(cursor.peek(), &["play"]) && word_in(cursor.peek_ahead(1), &["with"]))
        || (word_in(cursor.peek(), &["skip"]) && word_in(cursor.peek_ahead(1), &["your"]))
}

/// `the "legend rule" doesn't apply [to OBJECTS]` (CR 704.5j): the shared
/// waiver reader; the state-based action ignores the permanents of its
/// collection, or every permanent without one.
fn read_legend_rule_waiver(
    cursor: &mut OracleTokenCursor<'_>,
    committed: &mut bool,
) -> MachineResult<Value> {
    cursor.enter("static.continuous.legend-rule");
    let waiver = recognize_legend_rule_waiver(cursor)?;
    *committed = true;
    lower_legend_rule_waiver(cursor, &waiver)
}

/// The `legendRuleDoesNotApply` modifier of a waiver, static or created.
pub(in crate::oracle::canonical) fn lower_legend_rule_waiver(
    cursor: &OracleTokenCursor<'_>,
    waiver: &LegendRuleWaiverNode,
) -> MachineResult<Value> {
    let objects = match &waiver.objects {
        Some(query) => lower_static_permanent_query(cursor, query)?,
        None => json!({ "kind": "permanents" }),
    };
    Ok(json!({ "kind": "legendRuleDoesNotApply", "objects": objects }))
}

fn combat_participant_limit_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    word_in(cursor.peek(), &["no"])
        && word_in(cursor.peek_ahead(1), &["more"])
        && word_in(cursor.peek_ahead(2), &["than"])
}

/// `No more than N creature(s) can attack|block each combat` (CR 508.1c,
/// 509.1c): a restriction on the whole declaration, counted over every
/// declared attacker or blocker.
fn read_combat_participant_limit(
    cursor: &mut OracleTokenCursor<'_>,
    committed: &mut bool,
) -> MachineResult<Value> {
    cursor.enter("static.continuous.combat-limit");
    cursor.consume_phrase(&["no", "more", "than"])?;
    let maximum = match recognize_numeric_atom(cursor)? {
        NumericAtom::Integer(value) if value > 0 => value,
        _ => return Err(cursor.fail("a positive literal number of creatures")),
    };
    cursor.enter("static.continuous.combat-limit.creatures");
    cursor.consume(if maximum == 1 {
        "creature"
    } else {
        "creatures"
    })?;
    cursor.consume("can")?;
    *committed = true;
    cursor.enter("static.continuous.combat-limit.role");
    let role = if word_in(cursor.peek(), &["attack"]) {
        "attack"
    } else {
        cursor.require(word_in(cursor.peek(), &["block"]), "`attack` or `block`")?;
        "block"
    };
    cursor.consume(role)?;
    cursor.enter("static.continuous.combat-limit.period");
    cursor.consume_phrase(&["each", "combat"])?;
    Ok(json!({
        "kind": "combatParticipantLimit",
        "role": role,
        "maximum": integer(maximum),
    }))
}

/// The head of one continuous predicate (S3): a lexicon lemma in a present
/// form, the copula, a modal or negated auxiliary, or the shared combat
/// clause. The predicate reader matches on it instead of a verb word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StaticPredicateHead {
    /// The shared combat clause (CR 508.1c-d, 509.1b-c).
    Combat,
    /// `get(s)` a signed P/T delta.
    ModifyStats,
    /// `have`/`has` a keyword list.
    Grant,
    /// `is`/`are` a type change, in the copula's number.
    Copula(TypeChangeNumber),
    /// `doesn't`/`don't` untap.
    NegatedDo,
    /// `enter(s)` with an entry modification.
    Entry,
    /// `lose(s)` all abilities.
    AbilityLoss,
    /// `can` attack as though it didn't have defender.
    Ability,
    /// `assign(s)` combat damage.
    DamageAssignment,
    /// `it's` / `they're` (CR 205.1): the copula contracted into the
    /// continuation pronoun, in that pronoun's number.
    ContractedCopula(TypeChangeNumber),
    /// `isn't` / `aren't` a card type.
    NegatedCopula(TypeChangeNumber),
    /// `can't have [KIND] counters put on it|them` (CR 122.1).
    CounterProhibition,
    /// `can't be the target of …`, `can't be sacrificed`, `can't become
    /// untapped`: a passive prohibition of what may happen to the objects.
    PassiveProhibition,
    /// `its|their activated abilities can't be activated` (CR 602.5).
    PossessiveAbilities,
    /// The same prohibition after a possessive subject (`enchanted
    /// creature's activated abilities …`).
    PossessedAbilities,
    /// `all creatures able to block it|them do so` (CR 509.1c).
    BlockRequirement,
    /// `can't have or gain KEYWORDS` (CR 613.1f).
    KeywordProhibition,
    /// `crews Vehicles as though its power were N greater` (CR 702.122,
    /// 702.171, 702.184): what the objects contribute to a keyword action.
    KeywordActionContribution,
}

impl StaticPredicateHead {
    /// Heads that continue a predicate list after a serial comma.
    fn continues_serial_list(self) -> bool {
        matches!(
            self,
            Self::Combat
                | Self::ModifyStats
                | Self::Grant
                | Self::AbilityLoss
                | Self::NegatedCopula(_)
                | Self::NegatedDo
                | Self::Copula(_)
                | Self::CounterProhibition
                | Self::PassiveProhibition
                | Self::PossessiveAbilities
                | Self::BlockRequirement
                | Self::KeywordProhibition
        )
    }
}

/// The predicate head at the cursor, read from the verb lexicon.
fn static_predicate_head(cursor: &OracleTokenCursor<'_>) -> Option<StaticPredicateHead> {
    use crate::oracle::canonical::automata::{
        Auxiliary, VerbAgreement, VerbForm, VerbLemma, copula_agreement, lookup_auxiliary,
        lookup_effect_verb,
    };
    if word_in(cursor.peek(), &["can't", "cannot"])
        && word_in(cursor.peek_ahead(1), &["have"])
        && (word_in(cursor.peek_ahead(2), &["counters"])
            || word_in(cursor.peek_ahead(3), &["counters"]))
    {
        return Some(StaticPredicateHead::CounterProhibition);
    }
    if passive_prohibition_starts(cursor) {
        return Some(StaticPredicateHead::PassiveProhibition);
    }
    if word_in(cursor.peek(), &["can't", "cannot"])
        && word_in(cursor.peek_ahead(1), &["have"])
        && word_in(cursor.peek_ahead(2), &["or"])
        && word_in(cursor.peek_ahead(3), &["gain"])
    {
        return Some(StaticPredicateHead::KeywordProhibition);
    }
    if word_in(cursor.peek(), &["its", "their"])
        && word_in(cursor.peek_ahead(1), &["activated"])
        && word_in(cursor.peek_ahead(2), &["abilities"])
    {
        return Some(StaticPredicateHead::PossessiveAbilities);
    }
    if word_in(cursor.peek(), &["all"])
        && word_in(cursor.peek_ahead(1), &["creatures"])
        && word_in(cursor.peek_ahead(2), &["able"])
    {
        return Some(StaticPredicateHead::BlockRequirement);
    }
    if contribution_action_at(cursor, 0).is_some() {
        return Some(StaticPredicateHead::KeywordActionContribution);
    }
    if word_in(cursor.peek(), &["isn't"]) {
        return Some(StaticPredicateHead::NegatedCopula(
            TypeChangeNumber::Singular,
        ));
    }
    if word_in(cursor.peek(), &["aren't"]) {
        return Some(StaticPredicateHead::NegatedCopula(TypeChangeNumber::Plural));
    }
    if combat_clause_starts(cursor) {
        return Some(StaticPredicateHead::Combat);
    }
    let raw = cursor.peek()?;
    if let Some(agreement) = copula_agreement(raw) {
        return Some(StaticPredicateHead::Copula(match agreement {
            VerbAgreement::ThirdPersonSingular => TypeChangeNumber::Singular,
            VerbAgreement::Base => TypeChangeNumber::Plural,
        }));
    }
    if let Some((auxiliary, _)) = lookup_auxiliary(raw) {
        return match auxiliary {
            Auxiliary::DoNot => Some(StaticPredicateHead::NegatedDo),
            Auxiliary::Can => Some(StaticPredicateHead::Ability),
            Auxiliary::May | Auxiliary::Cannot | Auxiliary::Would | Auxiliary::Must => None,
        };
    }
    let (entry, forms) = lookup_effect_verb(raw)?;
    if !forms.contains(&VerbForm::Base) && !forms.contains(&VerbForm::ThirdPersonSingular) {
        return None;
    }
    match entry.lemma {
        VerbLemma::Get => Some(StaticPredicateHead::ModifyStats),
        VerbLemma::Have => Some(StaticPredicateHead::Grant),
        VerbLemma::Enter => Some(StaticPredicateHead::Entry),
        VerbLemma::Lose => Some(StaticPredicateHead::AbilityLoss),
        VerbLemma::Assign => Some(StaticPredicateHead::DamageAssignment),
        _ => None,
    }
}

/// `you control ATTACHED-PERMANENT.` (CR 613.1b): the control-changing
/// effect of an Aura over the permanent it enchants. The object is read with
/// the shared static subject; the engine evaluates only the attached object.
fn read_player_control(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
    committed: &mut bool,
) -> MachineResult<Value> {
    cursor.enter("static.control.subject");
    cursor.consume_phrase(&["you", "control"])?;
    *committed = true;
    cursor.enter("static.control.object");
    let (objects, _, _) = read_static_subject(cursor, input)?;
    cursor.require(
        objects == json!({ "kind": "attachedPermanent", "attachment": self_ref() }),
        "the permanent this Aura enchants (the engine changes control of no other static object)",
    )?;
    cursor.enter("static.control.terminator");
    cursor.consume(".")?;
    cursor.enter("static.control.complete");
    cursor.finish()?;
    Ok(json!({ "kind": "controlAttachedPermanent", "attachment": self_ref() }))
}

/// `enter MODIFICATION (("and" | "," ["and"]) MODIFICATION)*` (CR 614.1c-d,
/// 616.1): the entry modifications this static ability applies to every
/// permanent of a battlefield collection as it enters. MODIFICATION :=
/// `tapped` | `untapped` | `with N additional COUNTER counter(s) on them [for
/// each …]` | `as a copy of SOURCE` (CR 707.9, 616.1c). Each modification is
/// one independent replacement on the same collection; an unknown one fails
/// at its first word. The source's own entry belongs to the entry-replacement
/// frame.
pub(in crate::oracle::canonical) fn read_collection_entry_modifications(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
    objects: &Value,
) -> MachineResult<Vec<Value>> {
    cursor.enter("static.continuous.entry-modification");
    cursor.require(
        objects["kind"] == "permanents",
        "a permanent collection entering the battlefield (the source's own entry is a replacement frame)",
    )?;
    let mut modifiers = Vec::new();
    loop {
        modifiers.push(read_collection_entry_modification(cursor, input, objects)?);
        let width = match cursor.peek() {
            Some(",") if word_in(cursor.peek_ahead(1), &["and"]) => 2,
            Some(",") => 1,
            Some(raw) if raw.eq_ignore_ascii_case("and") => 1,
            _ => break,
        };
        if !entry_modification_starts_at(cursor, width) {
            break;
        }
        cursor.enter("static.continuous.entry-modification.connector");
        cursor.advance_to(cursor.position() + width)?;
    }
    let kinds = modifiers
        .iter()
        .filter_map(|modifier| modifier["kind"].as_str())
        .collect::<Vec<_>>();
    cursor.enter("static.continuous.entry-modification.consistency");
    cursor.require(
        !(kinds.contains(&"permanentsEnterTapped")
            && kinds.contains(&"controlledPermanentsEnterUntapped")),
        "an entry that is not both tapped and untapped",
    )?;
    Ok(modifiers)
}

/// Whether an entry modification starts at `offset`. Lexical lookahead only.
pub(in crate::oracle::canonical) fn entry_modification_starts_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> bool {
    word_in(cursor.peek_ahead(offset), &["tapped", "untapped", "with"])
        || (word_in(cursor.peek_ahead(offset), &["as"])
            && word_in(cursor.peek_ahead(offset + 1), &["a"])
            && word_in(cursor.peek_ahead(offset + 2), &["copy"]))
}

fn read_collection_entry_modification(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
    objects: &Value,
) -> MachineResult<Value> {
    cursor.enter("static.continuous.entry-modification.item");
    if cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("tapped"))
    {
        cursor.consume("tapped")?;
        return Ok(json!({ "kind": "permanentsEnterTapped", "objects": objects.clone() }));
    }
    if word_in(cursor.peek(), &["untapped"]) {
        // CR 614.1c: each entering permanent of the collection enters
        // untapped; the collection is read by its filter and controller.
        cursor.consume("untapped")?;
        cursor.enter("static.continuous.entry-modification.untapped");
        // `other` excludes nothing here: the modifier applies while its source
        // is on the battlefield, so an entering permanent is never the source.
        cursor.require(
            objects.get("ownership").is_none(),
            "an untapped entry collection read by its characteristics and controller",
        )?;
        return Ok(json!({
            "kind": "controlledPermanentsEnterUntapped",
            "where": objects.get("where").cloned().unwrap_or(Value::Null),
            "player": objects
                .get("controller")
                .cloned()
                .unwrap_or_else(|| json!({ "kind": "eachPlayer" })),
        }));
    }
    if word_in(cursor.peek(), &["as"]) {
        // `as a copy of SOURCE` (CR 707.9, 616.1c): each entering permanent
        // of the collection enters with the source's copiable values.
        cursor.enter("static.continuous.entry-modification.copy");
        cursor.consume_phrase(&["as", "a", "copy", "of"])?;
        cursor.enter("static.continuous.entry-modification.copy.object");
        recognize_source_reference(cursor, input.name_links, input.name_resolution_failure)?;
        return Ok(json!({
            "kind": "permanentsEnterAsCopy",
            "objects": objects.clone(),
            "copyOf": self_ref(),
        }));
    }
    cursor.enter("static.continuous.entry-counters");
    cursor.consume("with")?;
    // `with a number of additional COUNTER counters on them equal to AMOUNT`:
    // the shared deferred quantity, closed after the recipient (CR 107.1).
    let deferred = recognize_deferred_quantity(cursor)?;
    let atom = if deferred.is_some() {
        None
    } else {
        let atom = recognize_numeric_atom(cursor)?;
        cursor.require(
            !matches!(atom, NumericAtom::Integer(value) if value <= 0),
            "a positive counter quantity",
        )?;
        Some(atom)
    };
    let singular = matches!(atom, Some(NumericAtom::Integer(1)));
    cursor.consume("additional")?;
    let counter = recognize_counter_name(cursor)?;
    cursor.consume(if singular { "counter" } else { "counters" })?;
    cursor.consume("on")?;
    let pronoun = cursor
        .peek()
        .filter(|raw| raw.eq_ignore_ascii_case("them") || raw.eq_ignore_ascii_case("it"))
        .map(str::to_string);
    let pronoun = cursor.require_value(pronoun, "`them` or `it` for each entering permanent")?;
    cursor.consume(&pronoun)?;
    let written = atom.is_some();
    let base = match (atom, deferred) {
        (Some(atom), _) => NumericExpression::Atom(atom),
        // The amount is the static ability's own (`equal to this creature's
        // power`, `equal to Arwen's toughness`); the entering permanent is
        // no antecedent of the amount.
        // The amount may name the source (`equal to Arwen's toughness`).
        (None, Some(opened)) => {
            let names = cursor.replace_source_names(Some(input.name_links.into()));
            let amount = opened.close(cursor, None);
            cursor.replace_source_names(names);
            amount?
        }
        (None, None) => unreachable!("a counter quantity is read above"),
    };
    let count = if written && for_each_count_starts(cursor) {
        let counted = recognize_for_each_count(cursor)?;
        cursor.require(
            !count_excludes_source(&counted),
            "an `other` count whose antecedent is the source, not each entering permanent",
        )?;
        cursor.require_value(
            scale_by_for_each_count(&base, counted),
            "a literal counter quantity multiplied by `for each`",
        )?
    } else {
        base
    };
    Ok(json!({
        "kind": "addEnteringCounters",
        "objects": objects.clone(),
        "counter": counter.as_str(),
        "count": cursor.require_value(
            lower_numeric_expression(&count),
            "a counter quantity the entry modification can evaluate",
        )?,
    }))
}

/// `during your turn` / `during turns other than yours` (CR 611.3a): whether
/// the ability's controller is the active player, re-evaluated continuously.
fn recognize_optional_turn_condition(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<Option<StaticConditionNode>> {
    if !cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("during"))
    {
        return Ok(None);
    }
    cursor.enter("static.continuous.turn-condition");
    let not_your_turn = BooleanConditionNode::Atom(ConditionAtom::TurnOwnership(
        ControllerTurnPropositionNode {
            is_controller_turn: false,
        },
    ));
    if cursor
        .peek_ahead(1)
        .is_some_and(|raw| raw.eq_ignore_ascii_case("your"))
    {
        cursor.consume_phrase(&["during", "your", "turn"])?;
        return Ok(Some(BooleanConditionNode::Not(Box::new(not_your_turn))));
    }
    cursor.consume_phrase(&["during", "turns", "other", "than", "yours"])?;
    Ok(Some(not_your_turn))
}

fn word_in(raw: Option<&str>, words: &[&str]) -> bool {
    raw.is_some_and(|raw| {
        let raw = raw.replace('\u{2019}', "'");
        words.iter().any(|word| raw.eq_ignore_ascii_case(word))
    })
}

/// `untap during OWNER untap step`: a permanent untaps only during its
/// controller's untap step (CR 502.3), which every printed owner denotes.
fn read_untap_step_exclusion(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.enter("static.continuous.untap-exclusion");
    cursor.consume_phrase(&["untap", "during"])?;
    cursor.enter("static.continuous.untap-exclusion.step-owner");
    if word_in(cursor.peek(), &["your"]) {
        cursor.consume("your")?;
    } else if word_in(cursor.peek(), &["its", "their"]) {
        let pronoun = cursor.peek().unwrap_or_default().to_string();
        cursor.consume(&pronoun)?;
        cursor.require(
            word_in(cursor.peek(), &["controller's", "controllers'"]),
            "the possessive `controller's` after the pronoun",
        )?;
        cursor.advance_to(cursor.position() + 1)?;
    } else {
        return Err(cursor.fail("`your`, `its controller's` or `their controllers'` untap step"));
    }
    cursor.enter("static.continuous.untap-exclusion.step");
    crate::oracle::canonical::automata::consume_lemma(
        cursor,
        crate::oracle::canonical::automata::VerbLemma::Untap,
        crate::oracle::canonical::automata::VerbAgreement::Base,
    )?;
    cursor.require(
        word_in(cursor.peek(), &["step", "steps"]),
        "`step` after the untap step owner",
    )?;
    cursor.advance_to(cursor.position() + 1)
}

/// The value of a stated base power and toughness after `[base] power and
/// [base] toughness` (CR 613.4b, layer 7b): a literal `P/T`, or `each equal
/// to POSS mana value` (CR 208.1: one amount for both), where the possessive
/// names each affected object (CR 611.3a): the engine evaluates the amount
/// for that object. The object's own power or toughness would define the
/// value it sets; that read fails explicitly.
fn read_base_stats_value(
    cursor: &mut OracleTokenCursor<'_>,
    objects: &Value,
    number: TypeChangeNumber,
) -> MachineResult<Value> {
    cursor.enter("static.continuous.base-stats.value");
    let (power, toughness) = if word_in(cursor.peek(), &["each"]) {
        cursor.consume_phrase(&["each", "equal", "to"])?;
        cursor.enter("static.continuous.base-stats.affected-object");
        read_possessive(cursor, number)?;
        let property = recognize_selector_numeric_property(cursor)?;
        cursor.require(
            property == SelectorNumericProperty::ManaValue,
            "a property of each affected object other than the power or toughness it sets (mana value)",
        )?;
        let amount = json!({ "kind": "manaValueOf", "object": affected_object_reference() });
        (amount.clone(), amount)
    } else {
        let statistics = recognize_numeric_power_toughness(cursor)?.literal();
        let statistics = cursor.require_value(statistics, "a literal base power and toughness")?;
        (integer(statistics.power), integer(statistics.toughness))
    };
    Ok(json!({
        "kind": "setBasePowerToughness",
        "objects": objects.clone(),
        "power": power,
        "toughness": toughness,
    }))
}

/// The object a static modifier is being applied to (CR 611.3a): the
/// engine evaluates an amount reading it once per affected object.
fn affected_object_reference() -> Value {
    json!({ "kind": "affectedObject" })
}

/// One keyword action whose cost taps permanents for their total power,
/// its verb forms and the object its Oracle verb phrase names (CR 702.122a
/// Vehicles, 702.171a Mounts, 702.184a stationed permanents).
struct ContributionAction {
    action: &'static str,
    singular: &'static str,
    plural: &'static str,
    objects: &'static [&'static str],
}

const CONTRIBUTION_ACTIONS: [ContributionAction; 3] = [
    ContributionAction {
        action: "crew",
        singular: "crews",
        plural: "crew",
        objects: &["Vehicles"],
    },
    ContributionAction {
        action: "saddle",
        singular: "saddles",
        plural: "saddle",
        objects: &["Mounts"],
    },
    ContributionAction {
        action: "station",
        singular: "stations",
        plural: "station",
        objects: &["permanents", "Spacecraft"],
    },
];

/// The contribution action whose verb (either number) is at `offset` and
/// whose object follows it. Lexical lookahead only.
fn contribution_action_at(
    cursor: &OracleTokenCursor<'_>,
    offset: usize,
) -> Option<&'static ContributionAction> {
    CONTRIBUTION_ACTIONS.iter().find(|candidate| {
        word_in(
            cursor.peek_ahead(offset),
            &[candidate.singular, candidate.plural],
        ) && word_in(cursor.peek_ahead(offset + 1), candidate.objects)
    })
}

/// `ACTION OBJECTS (("," | "and" | ", and") ACTION OBJECTS)* CONTRIBUTION`
/// (CR 702.122, 702.171, 702.184), where CONTRIBUTION :=
/// `as though POSS power were (N greater | doubled | tripled)`
/// | `using POSS toughness rather than POSS power`. The verbs agree with the
/// subject; the possessive names the subject (each affected object). The
/// contribution changes only the power the keyword action reads.
fn read_keyword_action_contribution(
    cursor: &mut OracleTokenCursor<'_>,
    objects: &Value,
    number: TypeChangeNumber,
    source_subject: bool,
) -> MachineResult<Value> {
    let mut actions: Vec<&'static str> = Vec::new();
    loop {
        cursor.enter("static.continuous.contribution.action");
        let action = cursor.require_value(
            contribution_action_at(cursor, 0),
            "a keyword action that taps permanents for their power (crew, saddle, station)",
        )?;
        cursor.require(
            word_in(
                cursor.peek(),
                &[match number {
                    TypeChangeNumber::Singular => action.singular,
                    TypeChangeNumber::Plural => action.plural,
                }],
            ),
            "a keyword-action verb agreeing in number with the static subject",
        )?;
        cursor.require(
            !actions.contains(&action.action),
            "distinct keyword actions",
        )?;
        cursor.advance_to(cursor.position() + 2)?;
        actions.push(action.action);
        let width = match cursor.peek() {
            Some(",") if word_in(cursor.peek_ahead(1), &["and"]) => 2,
            Some(",") => 1,
            Some(raw) if raw.eq_ignore_ascii_case("and") => 1,
            _ => break,
        };
        if contribution_action_at(cursor, width).is_none() {
            break;
        }
        cursor.advance_to(cursor.position() + width)?;
    }
    fn possessive(
        cursor: &mut OracleTokenCursor<'_>,
        number: TypeChangeNumber,
        source_subject: bool,
    ) -> MachineResult<()> {
        cursor.enter("static.continuous.contribution.possessive");
        // A named source's gendered possessive (CR 201.5).
        if source_subject && word_in(cursor.peek(), &["his", "her"]) {
            return cursor.advance_to(cursor.position() + 1);
        }
        read_possessive(cursor, number)
    }
    cursor.enter("static.continuous.contribution.manner");
    let contribution = if word_in(cursor.peek(), &["using"]) {
        // `using its toughness rather than its power`.
        cursor.consume("using")?;
        possessive(cursor, number, source_subject)?;
        cursor.consume_phrase(&["toughness", "rather", "than"])?;
        possessive(cursor, number, source_subject)?;
        cursor.consume("power")?;
        json!({ "kind": "toughnessInsteadOfPower" })
    } else {
        cursor.consume_phrase(&["as", "though"])?;
        possessive(cursor, number, source_subject)?;
        cursor.consume_phrase(&["power", "were"])?;
        cursor.enter("static.continuous.contribution.amount");
        if word_in(cursor.peek(), &["doubled", "tripled"]) {
            let factor = if word_in(cursor.peek(), &["doubled"]) {
                2
            } else {
                3
            };
            cursor.advance_to(cursor.position() + 1)?;
            json!({ "kind": "powerFactor", "factor": factor })
        } else {
            let amount = match recognize_numeric_atom(cursor)? {
                NumericAtom::Integer(amount) if amount > 0 => amount,
                _ => return Err(cursor.fail("a positive literal power bonus")),
            };
            cursor.enter("static.continuous.contribution.direction");
            cursor.consume("greater")?;
            json!({ "kind": "powerBonus", "amount": amount })
        }
    };
    Ok(json!({
        "kind": "keywordActionContribution",
        "objects": objects.clone(),
        "actions": actions,
        "contribution": contribution,
    }))
}

fn read_subject_pronoun(
    cursor: &mut OracleTokenCursor<'_>,
    number: TypeChangeNumber,
) -> MachineResult<()> {
    let pronoun = match number {
        TypeChangeNumber::Singular => "it",
        TypeChangeNumber::Plural => "they",
    };
    cursor.consume(pronoun)
}

fn read_possessive(
    cursor: &mut OracleTokenCursor<'_>,
    number: TypeChangeNumber,
) -> MachineResult<()> {
    let possessive = match number {
        TypeChangeNumber::Singular => "its",
        TypeChangeNumber::Plural => "their",
    };
    cursor.consume(possessive)
}

fn read_negated_have(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    cursor.require(
        word_in(cursor.peek(), &["didn't"]),
        "the counterfactual `didn't have`",
    )?;
    cursor.advance_to(cursor.position() + 1)?;
    cursor.consume("have")
}

/// A predicate that continues a serial list (`get`, `have`, the copula or
/// the shared combat clause) at `offset`.
fn predicate_starts_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> bool {
    let mut ahead = cursor.clone();
    ahead.advance_to(ahead.position() + offset).is_ok()
        && static_predicate_head(&ahead).is_some_and(StaticPredicateHead::continues_serial_list)
}

/// After a trailing condition, `, [and] MEMBER CONDITION` continues a series
/// of conditional predicates of the same subject (`has trample as long as you
/// control a Beast, haste as long as you control a Goblin, …`): the width of
/// the connector and whether the member is gapped (it reuses the previous
/// verb: a keyword list after `have`, a signed P/T delta after `get`). An
/// explicit member starts with its own predicate verb. Lexical and trial
/// lookahead only; the member's own condition is required by the frame.
fn conditional_series_member_at(
    cursor: &OracleTokenCursor<'_>,
    previous: Option<StaticPredicateHead>,
    subject_predicate: &Option<ObjectPredicate>,
) -> Option<(usize, bool)> {
    if cursor.peek() != Some(",") {
        return None;
    }
    let width = if word_in(cursor.peek_ahead(1), &["and"]) {
        2
    } else {
        1
    };
    if predicate_starts_at(cursor, width) {
        return Some((width, false));
    }
    let mut trial = cursor.clone();
    trial.advance_to(trial.position() + width).ok()?;
    let gapped = match previous? {
        StaticPredicateHead::Grant => recognize_granted_list_before_connector(
            &mut trial,
            granted_type_line(subject_predicate.as_ref()),
        )
        .is_ok(),
        StaticPredicateHead::ModifyStats => {
            trial
                .peek_token()
                .is_some_and(|token| token.token_type == "counterValue")
                && recognize_signed_power_toughness_delta(&mut trial).is_ok()
        }
        _ => false,
    };
    (gapped && trailing_condition_starts(&trial)).then_some((width, true))
}

/// The width of the separator before a keyword list that continues the
/// complement of the same `has|have` (`base power and toughness 10/10,
/// vigilance, and trample`), when one follows. A separator before a new
/// predicate verb belongs to the predicate list.
fn coordinated_keyword_possession_at(
    cursor: &OracleTokenCursor<'_>,
    subject_predicate: &Option<ObjectPredicate>,
) -> Option<usize> {
    let width = match cursor.peek()? {
        "," if word_in(cursor.peek_ahead(1), &["and"]) => 2,
        "," => 1,
        raw if raw.eq_ignore_ascii_case("and") => 1,
        _ => return None,
    };
    if predicate_starts_at(cursor, width) {
        return None;
    }
    let mut trial = cursor.clone();
    trial.advance_to(trial.position() + width).ok()?;
    recognize_granted_list_before_connector(
        &mut trial,
        granted_type_line(subject_predicate.as_ref()),
    )
    .is_ok()
    .then_some(width)
}

/// The supertype a negated copula removes (CR 205.4a).
fn removable_supertype(raw: &str) -> Option<&'static str> {
    raw.eq_ignore_ascii_case("legendary").then_some("Legendary")
}

/// `, VERB` or `, and VERB` continues the predicate list of the same subject.
fn serial_predicate_follows(cursor: &OracleTokenCursor<'_>) -> bool {
    predicate_starts_at(cursor, 1)
        || (cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.eq_ignore_ascii_case("and"))
            && predicate_starts_at(cursor, 2))
}

/// A trailing gate of the static ability: `as long as`, `unless`, `if` (not
/// a requirement's `if able`) or a `during` turn condition.
fn trailing_condition_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    as_long_as_starts(cursor)
        || word_in(cursor.peek(), &["unless", "during"])
        || (word_in(cursor.peek(), &["if"]) && !word_in(cursor.peek_ahead(1), &["able"]))
}

fn read_trailing_condition(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
    source_subject: bool,
    attached_subject: bool,
    distributed_subject: bool,
) -> MachineResult<StaticConditionNode> {
    if let Some(turn_condition) = recognize_optional_turn_condition(cursor)? {
        return Ok(turn_condition);
    }
    let context = condition_context(input, source_subject);
    let subject = condition_subject(input, attached_subject, distributed_subject);
    if as_long_as_starts(cursor) {
        cursor.consume_phrase(&["as", "long", "as"])?;
        return recognize_static_condition_for(cursor, context, subject);
    }
    if word_in(cursor.peek(), &["if"]) {
        cursor.consume("if")?;
        return recognize_static_condition_for(cursor, context, subject);
    }
    cursor.consume("unless")?;
    recognize_static_condition_for(cursor, context, subject)
        .map(|condition| BooleanConditionNode::Not(Box::new(condition)))
}

/// The source's attachment (from its face) and whether the ability's
/// subject is the attached permanent, for the condition's references.
fn condition_subject(
    input: &AbilityInput<'_>,
    attached_subject: bool,
    distributed_subject: bool,
) -> StaticConditionSubject {
    StaticConditionSubject {
        source_attachment: source_attachment_role(input.face_type_line),
        attached_subject,
        distributed_subject,
    }
}

fn as_long_as_starts(cursor: &OracleTokenCursor<'_>) -> bool {
    ["as", "long", "as"]
        .iter()
        .enumerate()
        .all(|(offset, word)| {
            cursor
                .peek_ahead(offset)
                .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
        })
}

/// The failure inside the static frame, for the frame claim of an otherwise
/// unclaimed ability (CR 604.1): once a predicate was reached, or once the
/// shared subject reader consumed at least one subject token. A subject that
/// no reader starts is reported by the frame claim itself.
pub(in crate::oracle::canonical) fn static_continuous_frame_failure(
    input: &AbilityInput<'_>,
) -> Option<MachineFailure> {
    if !static_ability_source_face(input.face_type_line) {
        return None;
    }
    let mut cursor = OracleTokenCursor::new("static-continuous-effect", input.tokens);
    let mut committed = false;
    let mut zone_of_function = None;
    let failure =
        read_static_continuous_effect(&mut cursor, input, &mut committed, &mut zone_of_function)
            .err()?;
    let reached_predicate = cursor
        .transitions()
        .iter()
        .any(|transition| transition.state == "static.continuous.predicate");
    let subject_start = cursor
        .transitions()
        .iter()
        .find(|transition| transition.state == "static.continuous.subject")
        .map(|transition| transition.token_index);
    let read_into_subject = subject_start.is_some_and(|start| failure.token_index > start);
    (committed || reached_predicate || read_into_subject).then_some(failure)
}

fn condition_context<'a>(
    input: &'a AbilityInput<'a>,
    source_subject: bool,
) -> StaticConditionContext<'a> {
    StaticConditionContext {
        source_subject,
        name_links: input.name_links,
        name_failure: input.name_resolution_failure,
    }
}

/// A complete rule granted by a static ability (CR 113.1, 604.1, 613.1f):
/// the rule's own kind selects the layer-6 grant the engine reads. Inside the
/// rule, `this creature` is the object that has it (the quote was compiled
/// as an ability of the granted object), so a granted trigger fires from the
/// grantee and a granted static ability applies with the grantee as source.
/// A parameterized keyword (`annihilator 1`, `toxic 2`) arrives as its
/// compiled keyword rule. Any other rule kind fails explicitly.
fn lower_static_quoted_ability(
    cursor: &mut OracleTokenCursor<'_>,
    objects: &Value,
    ability: QuotedAbilityNode,
) -> MachineResult<Value> {
    cursor.enter("static.continuous.quoted-ability");
    let kind = match ability.rule["kind"].as_str() {
        Some("activatedAbility" | "manaAbility") => "grantActivatedAbility",
        Some("triggeredAbility") => "grantTriggeredAbility",
        Some("staticAbility") => "grantStaticAbility",
        Some("keywordAbility" | "keywordAbilityGroup") => "grantKeywordAbility",
        _ => {
            return Err(cursor.engine_gap(
                crate::oracle::canonical::engine_gap::EngineGap::GrantedNonActivatedAbility,
                "a granted activated, mana, triggered, static or keyword rule",
            ));
        }
    };
    Ok(json!({
        "kind": kind,
        "objects": objects.clone(),
        "ability": ability.rule,
    }))
}

/// `+X/+Y, where X is EXPR`: the shared numeric stat pair and the shared
/// postposed definition (CR 107.3). A static ability's value is continuously
/// recomputed (CR 611.3a), so the definition replaces X in each component
/// instead of being bound once; both components lower through the shared
/// numeric projection, and a component it cannot represent fails.
fn read_where_x_power_toughness_delta(
    cursor: &mut OracleTokenCursor<'_>,
    source_subject: bool,
    affected_subject: bool,
) -> MachineResult<(Value, Value)> {
    cursor.enter("static.continuous.numeric-delta");
    let delta = recognize_signed_numeric_power_toughness_delta(cursor)?;
    cursor.enter("static.continuous.where-x");
    cursor.require(
        (delta.power.uses_x() || delta.toughness.uses_x()) && where_x_definition_starts(cursor),
        "a postposed `where X is` definition of the X in the stat delta",
    )?;
    // `Equipped creature gets +X/+X, where X is its mana value`: a pronoun
    // of the definition names the object the modifier applies to.
    let definition = if affected_subject && !source_subject {
        with_clause_subject(
            cursor,
            Some(affected_object_member_reference()),
            recognize_where_x_definition,
        )?
    } else if source_subject
        && (0..)
            .map_while(|offset| cursor.peek_ahead(offset))
            .take_while(|raw| *raw != ".")
            .any(|raw| raw.eq_ignore_ascii_case("defending"))
    {
        with_attacked_player_amount(cursor, recognize_where_x_definition)?
    } else {
        recognize_where_x_definition(cursor)?
    };
    cursor.enter("static.continuous.where-x.lowering");
    let mut lowered = [&delta.power, &delta.toughness]
        .into_iter()
        .map(|component| {
            component
                .substitute_x(&definition)
                .as_ref()
                .and_then(lower_numeric_expression)
        });
    let (Some(Some(power)), Some(Some(toughness))) = (lowered.next(), lowered.next()) else {
        return Err(cursor.fail("a definition of X the shared numeric projection represents"));
    };
    // The same `other` antecedent rule as a `for each` count. A component
    // without X keeps its literal.
    cursor.enter("static.continuous.where-x.other-antecedent");
    let rebind = |cursor: &OracleTokenCursor<'_>, uses_x: bool, lowered: Value| {
        if uses_x {
            affected_object_other_count(cursor, source_subject, &definition, lowered)
        } else {
            Ok(lowered)
        }
    };
    let power = rebind(cursor, delta.power.uses_x(), power)?;
    let toughness = rebind(cursor, delta.toughness.uses_x(), toughness)?;
    Ok((power, toughness))
}

/// `for each COUNTABLE`: the delta is multiplied by the shared count child
/// (the same one every action quantity uses). The count lowers through the
/// shared numeric projection, so the modifier IR is the common count IR.
fn read_optional_for_each_count(
    cursor: &mut OracleTokenCursor<'_>,
    source_subject: bool,
    affected_subject: bool,
) -> MachineResult<Option<Value>> {
    if !count_multiplier_starts(cursor) {
        return Ok(None);
    }
    cursor.enter("static.continuous.for-each");
    // `This creature gets +2/+2 for each Aura attached to it`: a pronoun in
    // the count names the modified source, the clause's subject.
    // `Each creature you control gets +1/+1 for each +1/+1 counter on it`:
    // on any other modified object the pronoun names each affected object.
    let subject = if source_subject {
        Some(PermanentEffectReference::Source(
            LocalObjectReference::SourceSelf,
        ))
    } else {
        affected_subject.then(affected_object_member_reference)
    };
    let count = with_clause_subject(cursor, subject, recognize_count_multiplier)?;
    let lowered = lower_numeric_expression(&count)
        .ok_or_else(|| cursor.fail("a counted collection lowered to a runtime count"))?;
    // `other` names the source only when the source is the modified object;
    // otherwise it means other than each modified object (CR 611.3a: the
    // engine evaluates the amount for each affected object).
    cursor.enter("static.continuous.for-each.other-antecedent");
    affected_object_other_count(cursor, source_subject, &count, lowered).map(Some)
}

/// The IR field of a permanent count that excludes the object the static
/// modifier is being evaluated for (`for each other creature you control`
/// on `Enchanted creature gets …`). The engine evaluates the amount once per
/// affected object (CR 611.3a, 613.4c).
pub(in crate::oracle::canonical) const EXCLUDE_AFFECTED_OBJECT: &str = "excludeAffectedObject";

/// The lowered count of a static P/T amount. On the source subject `other`
/// excludes the source; on any other subject it excludes each affected
/// object, which only a permanent count can carry. Any other `other` count
/// fails explicitly.
fn affected_object_other_count(
    cursor: &OracleTokenCursor<'_>,
    source_subject: bool,
    count: &NumericExpression,
    mut lowered: Value,
) -> MachineResult<Value> {
    if source_subject || !count_excludes_source(count) {
        return Ok(lowered);
    }
    fn rebind(value: &mut Value, rebound: &mut usize) -> bool {
        match value {
            Value::Object(map) => {
                let excludes = map.get("excludeSource").and_then(Value::as_bool) == Some(true);
                let mut clean = true;
                if excludes {
                    if map.get("kind").and_then(Value::as_str) == Some("countPermanents") {
                        map.remove("excludeSource");
                        map.insert(EXCLUDE_AFFECTED_OBJECT.to_string(), Value::Bool(true));
                        *rebound += 1;
                    } else {
                        clean = false;
                    }
                }
                map.values_mut()
                    .fold(clean, |clean, child| rebind(child, rebound) && clean)
            }
            Value::Array(items) => items
                .iter_mut()
                .fold(true, |clean, child| rebind(child, rebound) && clean),
            _ => true,
        }
    }
    let mut rebound = 0;
    let clean = rebind(&mut lowered, &mut rebound);
    cursor.require(
        clean && rebound > 0,
        "an `other` permanent count evaluated for each modified object",
    )?;
    Ok(lowered)
}

/// Returns the lowered subject, its predicate for a queried collection, and
/// the grammatical number a copula must agree with.
pub(in crate::oracle::canonical) fn read_static_subject(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
) -> MachineResult<(Value, Option<ObjectPredicate>, TypeChangeNumber)> {
    let subject = read_static_subject_reading(cursor, input, false)?;
    // Only this frame's rule carries the bestow composition directive.
    cursor.require(
        !(subject.objects["kind"] == "attachedPermanent"
            && attachment_subject_source(input.face_type_line, false, true)
                == Some(AttachmentSubjectSource::Bestow)),
        "an attachment subject on an Aura or Equipment source",
    )?;
    Ok((subject.objects, subject.predicate, subject.number))
}

/// The shared object subject of the static frame, admitting a possessive
/// attachment subject (`enchanted creature's`).
fn read_static_object_subject(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
) -> MachineResult<StaticObjectSubject> {
    read_static_subject_reading(cursor, input, true)
}

fn read_static_subject_reading(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
    allow_possessive: bool,
) -> MachineResult<StaticObjectSubject> {
    cursor.enter("static.continuous.subject");
    let attachment = cursor.peek().map(str::to_ascii_lowercase);
    let raw_noun = cursor
        .peek_ahead(1)
        .map(|raw| raw.replace('\u{2019}', "'").to_ascii_lowercase());
    // `enchanted creature's activated abilities`: the possessed noun follows.
    let possessive = allow_possessive
        && matches!(attachment.as_deref(), Some("equipped" | "enchanted"))
        && raw_noun.as_deref().is_some_and(|noun| noun.ends_with("'s"))
        && !word_in(cursor.peek_ahead(2), &["controller"]);
    let attached_noun = raw_noun.map(|noun| {
        if possessive {
            noun.trim_end_matches("'s").to_string()
        } else {
            noun
        }
    });
    // An Aura may enchant any permanent kind (CR 303.4); Equipment only
    // creatures (CR 301.5).
    let enchanted_permanent = attachment.as_deref() == Some("enchanted")
        && attached_noun.as_deref().is_some_and(|noun| {
            noun == "permanent"
                || lookup_permanent_card_type(noun, AcceptedForms::SingularOnly).is_some()
        });
    // `enchanted Wall` / `enchanted Mountain`: a capitalized subtype noun
    // names the enchanted permanent and proves its subtype (CR 205.3).
    let enchanted_subtype = (attachment.as_deref() == Some("enchanted") && !possessive)
        .then(|| cursor.peek_ahead(1))
        .flatten()
        .and_then(attached_subtype_noun);
    if (matches!(attachment.as_deref(), Some("equipped" | "enchanted"))
        && attached_noun.as_deref() == Some("creature"))
        || enchanted_permanent
        || enchanted_subtype.is_some()
    {
        // The attachment subject is meaningful only on the matching
        // attachment subtype (CR 301.5, 303.4), or on a bestow creature
        // whose Aura form enchants a creature (CR 702.103b): card
        // composition proves that face's bestow keyword.
        cursor.enter("static.continuous.subject.attachment");
        cursor.require(
            attachment_subject_source(
                input.face_type_line,
                attachment.as_deref() == Some("equipped"),
                attached_noun.as_deref() == Some("creature"),
            )
            .is_some(),
            "an attachment subject on the matching Equipment or Aura source, or on a bestow creature",
        )?;
        if let Some(subtype) = enchanted_subtype {
            let word = attachment.expect("checked attachment word");
            cursor.consume(&word)?;
            let raw = cursor.peek().unwrap_or_default().to_string();
            cursor.consume(&raw)?;
            return Ok(StaticObjectSubject {
                objects: json!({ "kind": "attachedPermanent", "attachment": self_ref() }),
                predicate: Some(ObjectPredicate::Subtype(subtype)),
                number: TypeChangeNumber::Singular,
                possessive: false,
                contracted_copula: false,
                source_bound_amounts: false,
            });
        }
        let word = attachment.expect("checked attachment word");
        cursor.consume(&word)?;
        let noun = attached_noun.expect("checked attached noun");
        if possessive {
            let raw = cursor.peek().unwrap_or_default().to_string();
            cursor.consume(&raw)?;
        } else {
            cursor.consume(&noun)?;
        }
        // The attached noun is the subject's type (`enchanted land`); it is
        // the proof a land-only change such as `is a Swamp` requires.
        let noun_type = lookup_permanent_card_type(&noun, AcceptedForms::SingularOnly)
            .map(ObjectPredicate::CardType);
        return Ok(StaticObjectSubject {
            objects: json!({ "kind": "attachedPermanent", "attachment": self_ref() }),
            predicate: noun_type,
            number: TypeChangeNumber::Singular,
            possessive,
            contracted_copula: false,
            source_bound_amounts: false,
        });
    }
    // A sentence-initial word the name resolver could not link (`Nonblack
    // creatures`, `Face-down creatures you control`) is a source reference
    // only when no object collection reads it: a linked name or `this NOUN`
    // stays a source reference.
    let linked_source =
        source_reference_starts_at(cursor.position(), cursor.peek(), input.name_links, None);
    if !linked_source
        && source_reference_starts_at(
            cursor.position(),
            cursor.peek(),
            input.name_links,
            input.name_resolution_failure,
        )
    {
        let mut trial = cursor.clone();
        if let Ok(subject) = read_static_collection_subject(&mut trial) {
            *cursor = trial;
            return Ok(subject);
        }
    }
    if source_reference_starts_at(
        cursor.position(),
        cursor.peek(),
        input.name_links,
        input.name_resolution_failure,
    ) {
        cursor.enter("static.continuous.subject.source");
        recognize_source_reference(cursor, input.name_links, input.name_resolution_failure)?;
        return Ok(StaticObjectSubject {
            objects: self_ref(),
            predicate: None,
            number: TypeChangeNumber::Singular,
            possessive: false,
            contracted_copula: false,
            source_bound_amounts: false,
        });
    }
    read_static_collection_subject(cursor)
}

/// `[each | all] COLLECTION`: the shared object collection as the subject.
fn read_static_collection_subject(
    cursor: &mut OracleTokenCursor<'_>,
) -> MachineResult<StaticObjectSubject> {
    cursor.enter("static.continuous.subject.collection");
    // `each` distributes over a singular noun; `all` and a bare collection
    // are plural. Both denote universal membership (no choice).
    let number = match cursor.peek().map(str::to_ascii_lowercase).as_deref() {
        Some("each") => {
            cursor.consume("each")?;
            TypeChangeNumber::Singular
        }
        Some("all") => {
            cursor.consume("all")?;
            TypeChangeNumber::Plural
        }
        _ => TypeChangeNumber::Plural,
    };
    // `creatures with power greater than the number of cards in your hand
    // can't attack`: an ordinary collection compares with literals only. A
    // combat restriction is checked for its source, which binds the amounts
    // a source-bound query admits (the source's controller's counts, the
    // source's counters and power); the subject is read so only when that
    // clause follows, and the predicate list admits no other predicate.
    let (query, source_bound_amounts) = match cursor.attempt(recognize_object_collection) {
        Ok(query) => (query, false),
        Err(ordinary) => {
            let mut trial = cursor.clone();
            match recognize_object_collection_in_context(
                &mut trial,
                ObjectQueryContext::SOURCE_BOUND_EVENT,
            ) {
                Ok(query)
                    if matches!(
                        static_predicate_head(&trial),
                        Some(StaticPredicateHead::Combat)
                    ) =>
                {
                    *cursor = trial;
                    (query, true)
                }
                _ => return Err(ordinary),
            }
        }
    };
    let objects = lower_static_permanent_query(cursor, &query)?;
    Ok(StaticObjectSubject {
        objects,
        predicate: Some(query.predicate),
        number,
        possessive: false,
        contracted_copula: false,
        source_bound_amounts,
    })
}

/// The combat clauses whose objects the engine matches through its
/// source-bound combat selector (`combat_restriction_selector_matches`,
/// `block_restriction_selector_matches`), which binds a source-bound
/// subject's amounts for the source.
fn combat_clause_binds_source_amounts(clause: &CombatClause) -> bool {
    matches!(
        clause,
        CombatClause::Prohibit(_)
            | CombatClause::BlockedByAtMostOneCreature
            | CombatClause::MinimumBlockers(_)
            | CombatClause::AttacksEachCombat
            | CombatClause::BlocksEachCombat
            | CombatClause::MustBeBlocked
            | CombatClause::CantBeBlockedBy(_)
            | CombatClause::CantBeBlockedExceptBy(_)
            | CombatClause::CantBlockObjects(_)
            | CombatClause::CantBlockSource
            | CombatClause::BlockOnly(_)
    )
}

/// A battlefield-permanent collection as a static object selector: its
/// predicate, ownership, controller relation and source exclusion. Shared by
/// static abilities and the rules a resolving effect creates (CR 611.2a).
pub(in crate::oracle::canonical) fn lower_static_permanent_query(
    cursor: &OracleTokenCursor<'_>,
    query: &ObjectQueryNode,
) -> MachineResult<Value> {
    cursor.require(
        query.denotes_battlefield_permanents(),
        "a collection anchored in the battlefield-permanent domain",
    )?;
    let mut objects = cursor.require_value(
        lower_permanent_collection(&query.predicate),
        "an ownership relation a permanent collection can carry",
    )?;
    if let Some(scope) = &query.controller {
        objects["controller"] = match scope {
            ObjectControllerScope::AbilityController => controller(),
            ObjectControllerScope::OpponentOfAbilityController => {
                json!({ "kind": "opponentsOf", "player": controller() })
            }
            // `you don't control`: every player but the source's controller.
            ObjectControllerScope::NotAbilityController => {
                json!({ "kind": "playersExcept", "player": controller() })
            }
            ObjectControllerScope::EventPlayer | ObjectControllerScope::Player(_) => {
                return Err(
                    cursor.fail("a static controller scope representable as a player relation")
                );
            }
        };
    }
    if query.exclude_source {
        objects["excludeSource"] = json!(true);
    }
    Ok(objects)
}

/// The permanent that makes an attachment subject meaningful (CR 301.5,
/// 303.4, 702.103b).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum AttachmentSubjectSource {
    /// An Equipment or an Aura face: the subject is its attached object.
    AttachmentSubtype,
    /// An enchantment creature without the Aura subtype: only its bestow
    /// Aura form enchants a creature; composition proves the keyword.
    Bestow,
}

fn type_line_word(type_line: &str, expected: &str) -> bool {
    type_line
        .split(|ch: char| !ch.is_alphanumeric())
        .any(|word| word == expected)
}

/// Which source admits `equipped|enchanted NOUN` on this face, if any.
pub(in crate::oracle::canonical) fn attachment_subject_source(
    face_type_line: &str,
    equipped: bool,
    creature_noun: bool,
) -> Option<AttachmentSubjectSource> {
    if type_line_word(face_type_line, if equipped { "Equipment" } else { "Aura" }) {
        return Some(AttachmentSubjectSource::AttachmentSubtype);
    }
    (!equipped
        && creature_noun
        && type_line_word(face_type_line, "Enchantment")
        && type_line_word(face_type_line, "Creature"))
    .then_some(AttachmentSubjectSource::Bestow)
}

/// A capitalized creature or noncreature subtype noun after `enchanted`.
fn attached_subtype_noun(raw: &str) -> Option<String> {
    if !raw.chars().next().is_some_and(|ch| ch.is_ascii_uppercase()) {
        return None;
    }
    crate::oracle::characteristic_vocabulary::lookup_creature_subtype(
        raw,
        AcceptedForms::SingularOnly,
    )
    .map(|subtype| subtype.ir_name().to_string())
    .or_else(|| {
        crate::oracle::characteristic_vocabulary::lookup_noncreature_subtype(raw)
            .filter(|name| {
                crate::oracle::characteristic_vocabulary::subtype_denotes_permanent(name)
            })
            .map(str::to_string)
    })
}

fn value_mentions_attached_permanent(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.get("kind").and_then(Value::as_str) == Some("attachedPermanent")
                || map.values().any(value_mentions_attached_permanent)
        }
        Value::Array(items) => items.iter().any(value_mentions_attached_permanent),
        _ => false,
    }
}

/// The composition marker of a static rule read on a bestow face: the
/// rule's attachment subject is the bestowed Aura's (CR 702.103b).
pub(in crate::oracle::canonical) const BESTOW_SUBJECT_DIRECTIVE: &str = "attachmentSubjectRequires";

/// Card composition (CR 702.103b): a static rule whose `enchanted creature`
/// subject was read on an enchantment creature face is meaningful only when
/// the same face has bestow. The directive is removed once proven; without
/// the keyword the ability becomes unsupported with an explicit diagnostic.
pub(crate) fn validate_bestow_attachment_subjects(
    abilities: &mut [crate::oracle::model::ParsedOracleAbility],
) {
    let bestow_faces = abilities
        .iter()
        .filter(|ability| {
            ability.rule.as_ref().is_some_and(|rule| {
                rule["kind"] == "keywordAbility" && rule["ability"]["kind"] == "bestow"
            })
        })
        .map(|ability| ability.source.face_id.clone())
        .collect::<Vec<_>>();
    for ability in abilities.iter_mut() {
        let Some(rule) = ability.rule.as_mut() else {
            continue;
        };
        if rule.get(BESTOW_SUBJECT_DIRECTIVE).is_none() {
            continue;
        }
        if bestow_faces.contains(&ability.source.face_id) {
            if let Some(map) = rule.as_object_mut() {
                map.remove(BESTOW_SUBJECT_DIRECTIVE);
            }
            continue;
        }
        let length = ability.source.text.len();
        ability.status = "unsupported".to_string();
        ability.rule = None;
        ability
            .diagnostics
            .push(crate::oracle::model::ParserDiagnostic {
                code: "oracle_card_composition_failure".to_string(),
                message: "An `enchanted creature` subject on a non-Aura enchantment creature requires bestow on the same face (CR 702.103b).".to_string(),
                severity: "unsupported".to_string(),
                automaton: Some("card-bestow-subject-composition".to_string()),
                state: Some("composition.bestow-subject".to_string()),
                token_index: None,
                span_start: Some(0),
                span_end: Some(length),
                expected: Some("a bestow keyword on the same face".to_string()),
                found: None,
                trace: Vec::new(),
                owner: None,
            });
    }
}

#[cfg(test)]
#[path = "static_continuous_condition_tests.rs"]
mod condition_tests;

#[cfg(test)]
#[path = "static_continuous_predicate_tests.rs"]
mod predicate_tests;
