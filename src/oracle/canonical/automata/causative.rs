//! Causative `have SUBJECT VERB`: the controller has another object or player
//! perform an ordinary action (`you may have target opponent sacrifice a
//! creature`, `you may have it deal 4 damage to any target`). The causative
//! names no action of its own. The subject-verb readers keep their typed
//! subjects and arguments; only the verb agreement becomes the bare infinitive
//! (`SubjectVerbAgreement::BareInfinitive`). A subject or verb that no reader
//! owns fails at that reader's state, never as an approximated action.
//!
//! A player subject (`have that player shuffle`, `have target opponent
//! shuffle`, `have its controller create ...`) is the performer of its
//! instruction (CR 608.2c): the shared performer slot reads the subject and
//! every verb the clause readers know is read as that player's own
//! instruction, in the bare infinitive. No causative reader per verb.
use super::super::OracleTokenCursor;
use super::VerbAgreement;
use super::source_sacrifice::atomic_action::player_subject::{
    defending_player_starts, object_related_player_head_length, player_anaphor_at,
};

/// True when the action position opens with the causative `have` followed by
/// a subject. In an effect program `have` has no possessive reading: static
/// possession (`creatures you control have flying`) follows its subject.
pub(in crate::oracle::canonical) fn causative_action_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("have"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| raw.chars().next().is_some_and(char::is_alphanumeric))
}

/// True when the causative `have` at the cursor names a player subject the
/// shared performer slot reads (`that player`, `target opponent`, `its
/// controller`, `defending player`, `each opponent`, `they`). Lexical
/// lookahead only: the performer reader proves the subject's binding, and
/// the controller (`have you ...`) is never a performer.
pub(in crate::oracle::canonical) fn causative_performer_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    if !causative_action_starts(cursor) {
        return false;
    }
    let mut subject = cursor.clone();
    if subject.advance_to(subject.position() + 1).is_err() {
        return false;
    }
    let is = |offset: usize, word: &str| {
        subject
            .peek_ahead(offset)
            .is_some_and(|raw| raw.eq_ignore_ascii_case(word))
    };
    ((is(0, "target") || is(0, "each")) && (is(1, "player") || is(1, "opponent")))
        || is(0, "they")
        || player_anaphor_at(&subject).is_some()
        || object_related_player_head_length(&subject).is_some()
        || defending_player_starts(&subject)
}

/// The verb form a performer's instruction takes: the bare infinitive after
/// a causative `have`, else the agreement its subject requires.
pub(in crate::oracle::canonical) fn causative_performer_agreement(
    causative: bool,
    agreement: VerbAgreement,
) -> VerbAgreement {
    if causative {
        VerbAgreement::Base
    } else {
        agreement
    }
}

#[cfg(test)]
#[path = "causative_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "causative_performer_tests.rs"]
mod performer_tests;
