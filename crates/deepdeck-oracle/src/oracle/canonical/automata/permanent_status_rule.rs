//! Two static rules about permanents (CR 604.1):
//!
//! ```text
//! TargetRule := OBJECTS "can" "be" "the" "targets" "of" "spells" "and"
//!               "abilities" ["you" "control"]
//!               "as" "though" "they" "didn't" "have" "hexproof" "."
//!               ["Ward" "abilities" "of" ("them" | "those" NOUN)
//!                "don't" "trigger" "."]
//! FaceRule   := OBJECTS "can't" "be" "turned" "face" "up"
//!               ["during" "your" "turn"] "."
//!             | "As" "long" "as" ATTACHED "is" "face" "down" "," "it"
//!               "can't" "be" "turned" "face" "up" "."
//! ```
//!
//! CR 702.11d, 609.4: only the targeting check ignores hexproof; the objects
//! keep the keyword. `those NOUN` must restate a noun of the first sentence.
//! OBJECTS is the shared object query, ATTACHED the shared attached-object
//! reference. An activated ability (`{1}, {T}: ... this turn`) is not this
//! family. The condition of the second FaceRule restates the only state in
//! which a permanent can be turned face up (CR 708.7), so it adds nothing.
use super::super::{MachineResult, OracleTokenCursor};
use super::{
    AttachedObjectRole, ObjectQueryNode, recognize_attached_object_reference,
    recognize_object_query,
};
use crate::oracle::syntax::AbilityInput;

const TARGET_PERMISSION: [&str; 8] = [
    "can",
    "be",
    "the",
    "targets",
    "of",
    "spells",
    "and",
    "abilities",
];
const FACE_UP_PROHIBITION: [&str; 5] = ["can't", "be", "turned", "face", "up"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct HexproofTargetPermissionNode {
    pub objects: ObjectQueryNode,
    /// `spells and abilities you control`; otherwise those of every player.
    pub controller_only: bool,
    pub silences_ward: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum FaceUpProhibitionObjects {
    Attached,
    Query(ObjectQueryNode),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) struct FaceUpProhibitionNode {
    pub objects: FaceUpProhibitionObjects,
    pub controller_turn_only: bool,
}

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.replace('\u{2019}', "'").eq_ignore_ascii_case(expected))
}

fn phrase_at(input: &AbilityInput<'_>, start: usize, phrase: &[&str]) -> bool {
    input
        .tokens
        .get(start..start + phrase.len())
        .is_some_and(|tokens| {
            tokens.iter().zip(phrase).all(|(token, expected)| {
                token
                    .raw
                    .replace('\u{2019}', "'")
                    .eq_ignore_ascii_case(expected)
            })
        })
}

/// The position of `phrase` in a static sentence: no cost colon, quotation
/// or trigger word makes the ability another kind.
fn static_phrase_position(input: &AbilityInput<'_>, phrase: &[&str]) -> Option<usize> {
    let other_kind = input
        .tokens
        .iter()
        .any(|token| matches!(token.raw.as_str(), ":" | "\"" | "\u{201c}" | "\u{2014}"))
        || input.tokens.first().is_none_or(|token| {
            ["when", "whenever", "at", "if", "until", "target"]
                .iter()
                .any(|word| token.raw.eq_ignore_ascii_case(word))
        });
    if other_kind {
        return None;
    }
    (0..input.tokens.len()).find(|start| phrase_at(input, *start, phrase))
}

fn target_permission_position(input: &AbilityInput<'_>) -> Option<usize> {
    let hexproof = input
        .tokens
        .iter()
        .any(|token| token.raw.eq_ignore_ascii_case("hexproof"));
    static_phrase_position(input, &TARGET_PERMISSION).filter(|_| hexproof)
}

pub(in crate::oracle::canonical) fn claims_hexproof_target_permission(
    input: &AbilityInput<'_>,
) -> bool {
    target_permission_position(input).is_some()
}

pub(in crate::oracle::canonical) fn claims_face_up_prohibition(input: &AbilityInput<'_>) -> bool {
    static_phrase_position(input, &FACE_UP_PROHIBITION).is_some()
}

pub(in crate::oracle::canonical) fn recognize_hexproof_target_permission(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
) -> MachineResult<HexproofTargetPermissionNode> {
    cursor.enter("target-permission.objects");
    let end = cursor.require_value(
        target_permission_position(input),
        "`can be the targets of spells and abilities`",
    )?;
    let subject_start = cursor.position();
    let objects = cursor.bounded(end, recognize_object_query)?;
    cursor.enter("target-permission.permission");
    cursor.consume_phrase(&TARGET_PERMISSION)?;
    let controller_only = word_at(cursor, 0, "you");
    if controller_only {
        cursor.enter("target-permission.controller");
        cursor.consume_phrase(&["you", "control"])?;
    }
    cursor.enter("target-permission.as-though");
    cursor.consume_phrase(&["as", "though", "they"])?;
    cursor.require(word_at(cursor, 0, "didn't"), "`didn't have hexproof`")?;
    cursor.advance_to(cursor.position() + 1)?;
    cursor.consume_phrase(&["have", "hexproof", "."])?;
    let silences_ward = word_at(cursor, 0, "ward");
    if silences_ward {
        cursor.enter("target-permission.ward");
        cursor.consume_phrase(&["ward", "abilities", "of"])?;
        if word_at(cursor, 0, "them") {
            cursor.consume("them")?;
        } else {
            cursor.consume("those")?;
            let noun = cursor.peek().unwrap_or_default().to_string();
            cursor.enter("target-permission.ward.noun");
            cursor.require(
                input.tokens[subject_start..end]
                    .iter()
                    .any(|token| token.raw.eq_ignore_ascii_case(&noun)),
                "a noun of the first sentence restated after `those`",
            )?;
            cursor.consume(&noun)?;
        }
        cursor.enter("target-permission.ward.trigger");
        cursor.require(word_at(cursor, 0, "don't"), "`don't trigger`")?;
        cursor.advance_to(cursor.position() + 1)?;
        cursor.consume_phrase(&["trigger", "."])?;
    }
    cursor.enter("target-permission.complete");
    cursor.finish()?;
    Ok(HexproofTargetPermissionNode {
        objects,
        controller_only,
        silences_ward,
    })
}

pub(in crate::oracle::canonical) fn recognize_face_up_prohibition(
    cursor: &mut OracleTokenCursor<'_>,
    input: &AbilityInput<'_>,
    source_attachment: Option<AttachedObjectRole>,
) -> MachineResult<FaceUpProhibitionNode> {
    cursor.enter("face-up-prohibition.objects");
    let end = cursor.require_value(
        static_phrase_position(input, &FACE_UP_PROHIBITION),
        "`can't be turned face up`",
    )?;
    let objects = if word_at(cursor, 0, "as") && word_at(cursor, 1, "long") {
        cursor.enter("face-up-prohibition.condition");
        cursor.consume_phrase(&["as", "long", "as"])?;
        recognize_attached_object_reference(cursor, source_attachment)?;
        cursor.enter("face-up-prohibition.condition.state");
        cursor.consume_phrase(&["is", "face", "down", ",", "it"])?;
        FaceUpProhibitionObjects::Attached
    } else {
        FaceUpProhibitionObjects::Query(cursor.bounded(end, recognize_object_query)?)
    };
    cursor.enter("face-up-prohibition.action");
    cursor.require(word_at(cursor, 0, "can't"), "`can't be turned face up`")?;
    cursor.advance_to(cursor.position() + 1)?;
    cursor.consume_phrase(&["be", "turned", "face", "up"])?;
    let controller_turn_only = word_at(cursor, 0, "during");
    if controller_turn_only {
        cursor.enter("face-up-prohibition.window");
        cursor.consume_phrase(&["during", "your", "turn"])?;
    }
    cursor.enter("face-up-prohibition.complete");
    cursor.consume(".")?;
    cursor.finish()?;
    Ok(FaceUpProhibitionNode {
        objects,
        controller_turn_only,
    })
}
