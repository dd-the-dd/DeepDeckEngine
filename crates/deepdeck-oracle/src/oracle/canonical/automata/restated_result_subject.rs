//! `[a|an] OBJECTS VERBed this way PREDICATE` (CR 608.2c): a clause whose
//! subject restates the objects an earlier action of the same program
//! affected (`Creatures dealt damage this way can't block this turn`, `A
//! creature dealt damage this way can't be regenerated this turn`).
//!
//! The program owns its earlier actions, so it resolves the producer: the
//! nearest earlier action of the restated verb, never skipped for an older
//! one. The subject is an ordinary permanent operand
//! (`PermanentOperandNode::RestatedResult`): its predicate is the shared
//! predicate of any read subject (`recognize_read_subject_predicate`), so
//! the combat clause, a regeneration prohibition, a keyword grant or a stat
//! change need no frame of their own.
//!
//! Only the restated results of a damage action are read here; another
//! verb's restated subject keeps its own frames (a destruction's `can't be
//! regenerated` rider, `destroy_regeneration.rs`) and a widening is a
//! separate, proven change.
use super::super::{MachineResult, OracleTokenCursor};
use super::{LocalEffectNode, PermanentOperandNode};

fn word_at(cursor: &OracleTokenCursor<'_>, offset: usize, expected: &str) -> bool {
    cursor
        .peek_ahead(offset)
        .is_some_and(|raw| raw.eq_ignore_ascii_case(expected))
}

/// An optional indefinite article before a singular restated noun.
fn consume_indefinite_article(cursor: &mut OracleTokenCursor<'_>) -> MachineResult<()> {
    if word_at(cursor, 0, "a") || word_at(cursor, 0, "an") {
        let article = cursor.peek().unwrap_or_default().to_owned();
        cursor.consume(&article)?;
    }
    Ok(())
}

/// The restated verbs whose subject this frame reads.
fn restated_subject_verb(verb: super::ActionResultVerb) -> bool {
    verb == super::ActionResultVerb::DealtDamage
}

/// Lexical lookahead: a restated damage result at the start of a clause,
/// followed by the start of a read-subject predicate. It proves no
/// antecedent.
pub(in crate::oracle::canonical) fn restated_result_subject_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    let mut trial = cursor.clone();
    consume_indefinite_article(&mut trial).is_ok()
        && super::action_result_reference_starts(&trial)
        && super::recognize_action_result_reference(&mut trial)
            .is_ok_and(|reference| restated_subject_verb(reference.verb))
        && super::read_subject_predicate_starts(&trial)
}

/// Reads the restated subject against the program's earlier actions
/// `effects`. A noun outside the permanent domain, an adjunct or a missing
/// producer fails explicitly.
fn recognize_restated_result_subject(
    cursor: &mut OracleTokenCursor<'_>,
    effects: &[LocalEffectNode],
) -> MachineResult<PermanentOperandNode> {
    cursor.enter("restated-result-subject.objects");
    consume_indefinite_article(cursor)?;
    let reference = super::recognize_action_result_reference(cursor)?;
    super::require_no_result_adjuncts(cursor, &reference)?;
    cursor.enter("restated-result-subject.antecedent");
    cursor.require(
        restated_subject_verb(reference.verb),
        "a restated result of permanents an action dealt damage to",
    )?;
    let producer = effects
        .iter()
        .rposition(|effect| super::action_result_verb_produced_by(reference.verb, effect));
    let effect_index = cursor.require_value(
        producer,
        "an earlier action of this program whose affected objects the phrase restates",
    )?;
    cursor.require(
        reference
            .predicate
            .is_in_domain(super::ObjectKind::Permanent),
        "a permanent noun for the restated objects",
    )?;
    Ok(PermanentOperandNode::RestatedResult {
        effect_index,
        noun: reference.predicate,
    })
}

/// The whole clause: the restated subject, then its shared predicate.
pub(in crate::oracle::canonical) fn recognize_restated_result_clause(
    cursor: &mut OracleTokenCursor<'_>,
    effects: &[LocalEffectNode],
    name_links: &[crate::oracle::syntax::ResolvedNameLink],
    name_failure: Option<&crate::oracle::syntax::NameResolutionFailure>,
    context: &super::EffectRecognitionContext,
) -> MachineResult<LocalEffectNode> {
    let subject = recognize_restated_result_subject(cursor, effects)?;
    super::recognize_read_subject_predicate(cursor, subject, name_links, name_failure, context)
}
