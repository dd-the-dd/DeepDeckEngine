//! Role descriptions of one object a producer recorded (CR 608.2c):
//! `the chosen creature` (the object a `choose` instruction of the program
//! chose, CR 608.2d), `the other creature` (the event participant that is
//! not the event's subject), and `the blocking creature` / `the blocked
//! creature` / `the attacking creature` (the combatant a block event
//! records with that combat role, CR 509.1).
//!
//! The description is a definite reference, never a declaration or a
//! query: its role word selects the one producer row of the antecedent
//! registry (`binding_environment.rs`) it reads, and its noun must follow
//! from the selector or predicate that row recorded. A description no
//! producer answers is a committed antecedent diagnostic; nothing falls
//! back to the source or to another antecedent.

use super::super::super::{MachineResult, OracleTokenCursor};
use super::super::{
    BindingEnvironment, CounterpartCombatRole, DeclaredTargetAntecedent, GrammaticalNumber,
    ObjectCardType, ObjectControllerScope, ObjectPredicate, PermanentEffectReference,
    TargetNominal, TargetSelector, TypedObservedEventObject, nominal_number,
    selector_names_nominals,
};

/// The role a definite description names its object by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::oracle::canonical) enum DefiniteObjectRole {
    /// `the chosen NOUN`: the object a `choose` instruction chose.
    Chosen,
    /// `the other NOUN`: the event participant that is not its subject.
    Other,
    /// `the blocking NOUN`: the counterpart that blocked (CR 509.1a).
    Blocking,
    /// `the blocked NOUN` / `the attacking NOUN`: the counterpart the
    /// event's subject blocked, an attacking creature (CR 509.1a).
    Attacker,
}

fn role_lexeme(raw: &str) -> Option<DefiniteObjectRole> {
    match raw.to_ascii_lowercase().as_str() {
        "chosen" => Some(DefiniteObjectRole::Chosen),
        "other" => Some(DefiniteObjectRole::Other),
        "blocking" => Some(DefiniteObjectRole::Blocking),
        "blocked" | "attacking" => Some(DefiniteObjectRole::Attacker),
        _ => None,
    }
}

/// The singular registered nominal (`creature`, `permanent`) at `offset`,
/// in its bare (not possessive) form.
fn singular_nominal_at(cursor: &OracleTokenCursor<'_>, offset: usize) -> Option<TargetNominal> {
    let token = cursor
        .token_slice(cursor.position() + offset, cursor.position() + offset + 1)
        .first()
        .filter(|token| token.token_type != "possessiveTypeWord")?;
    match nominal_number(&token.raw)? {
        (nominal, GrammaticalNumber::Singular) => Some(nominal),
        _ => None,
    }
}

/// Lexical lookahead for `the ROLE NOUN` (`the chosen creature`, `the
/// other creature`, `the blocking creature`). It proves no binding; a
/// noun continuing the phrase (`the chosen creature card`, `the chosen
/// creature type`) is another reader's head.
pub(in crate::oracle::canonical) fn definite_role_reference_starts(
    cursor: &OracleTokenCursor<'_>,
) -> bool {
    cursor
        .peek()
        .is_some_and(|raw| raw.eq_ignore_ascii_case("the"))
        && cursor
            .peek_ahead(1)
            .is_some_and(|raw| role_lexeme(&raw).is_some())
        && singular_nominal_at(cursor, 2).is_some()
        && !cursor.peek_ahead(3).is_some_and(|raw| {
            [
                "card", "cards", "spell", "spells", "token", "tokens", "type", "types",
            ]
            .iter()
            .any(|noun| raw.eq_ignore_ascii_case(noun))
        })
}

/// The diagnostic of `the chosen NOUN` without a `choose` producer.
pub(in crate::oracle::canonical) const CHOSEN_OBJECT_MISSING: &str =
    "an earlier `choose` instruction of this program that chose one object with this nominal";

/// The diagnostic of `the chosen NOUN` several choices answer.
pub(in crate::oracle::canonical) const CHOSEN_OBJECT_AMBIGUOUS: &str = "exactly one chosen object the description names; several objects this program chose have this nominal and controller";

/// The diagnostic of `the other NOUN` without a second event participant.
pub(in crate::oracle::canonical) const OTHER_EVENT_OBJECT_MISSING: &str = "an event that records a second participant (a block counterpart or a damaged permanent) for `the other NOUN`";

/// The diagnostic of a combat-role description the event does not record.
pub(in crate::oracle::canonical) const COMBAT_ROLE_MISSING: &str =
    "a block event whose every branch records a counterpart with this combat role";

/// The one object `the chosen NOUN [CONTROLLER]` names: the chosen object
/// whose selector has the nominal and, when stated, the same controller
/// relation (`the chosen creature you control`).
pub(in crate::oracle::canonical) fn resolve_chosen_object(
    environment: &BindingEnvironment,
    nominal: TargetNominal,
    controller: Option<ObjectControllerScope>,
) -> Result<PermanentEffectReference, &'static str> {
    let described = |chosen: &&DeclaredTargetAntecedent| {
        selector_names_nominals(&chosen.selector, &[nominal])
            && controller.is_none_or(|controller| {
                matches!(
                    chosen.selector,
                    TargetSelector::ControlledObject { controller: declared, .. }
                        if declared == controller
                )
            })
    };
    let mut matching = environment.chosen_objects.iter().filter(described);
    let first = matching.next().ok_or(CHOSEN_OBJECT_MISSING)?;
    if matching.next().is_some() {
        return Err(CHOSEN_OBJECT_AMBIGUOUS);
    }
    Ok(PermanentEffectReference::Target(first.binding))
}

/// The block counterpart, when the frame records it with `role` (`None`:
/// any role) and the nominal is `creature` (every combatant is one).
fn combat_counterpart(
    environment: &BindingEnvironment,
    nominal: TargetNominal,
    role: Option<CounterpartCombatRole>,
) -> Option<PermanentEffectReference> {
    let counterpart =
        PermanentEffectReference::Observed(TypedObservedEventObject::CombatCounterpart);
    let recorded = environment.frame.combat_counterpart
        || environment
            .object
            .as_ref()
            .is_some_and(|object| object.reference == counterpart);
    (recorded
        && nominal == TargetNominal::CardType(ObjectCardType::Creature)
        && role.is_none_or(|role| environment.frame.combat_counterpart_role == Some(role)))
    .then_some(counterpart)
}

/// The one resolver of a role description (`the chosen creature`, `the
/// other creature`, `the blocking creature`). Each role reads exactly one
/// producer row; a missing producer keeps its own committed diagnostic.
pub(in crate::oracle::canonical) fn resolve_definite_role(
    environment: &BindingEnvironment,
    role: DefiniteObjectRole,
    nominal: TargetNominal,
    controller: Option<ObjectControllerScope>,
) -> Result<PermanentEffectReference, &'static str> {
    match role {
        DefiniteObjectRole::Chosen => resolve_chosen_object(environment, nominal, controller),
        // `Whenever enchanted creature blocks or becomes blocked by a
        // creature, the other creature ...`: the block counterpart; `deals
        // damage to a creature, destroy the other creature`: the damaged
        // permanent the record binds beside its subject (CR 603.2).
        DefiniteObjectRole::Other => {
            if let Some(counterpart) = combat_counterpart(environment, nominal, None) {
                return Ok(counterpart);
            }
            let slot = environment
                .frame
                .event_object
                .as_ref()
                .filter(|slot| !slot.subject && slot.names(&[nominal]))
                .ok_or(OTHER_EVENT_OBJECT_MISSING)?;
            if slot.departed {
                return Err(
                    "a permanent for `the other NOUN`; the event's object left the battlefield",
                );
            }
            Ok(slot.reference)
        }
        DefiniteObjectRole::Blocking => {
            combat_counterpart(environment, nominal, Some(CounterpartCombatRole::Blocker))
                .ok_or(COMBAT_ROLE_MISSING)
        }
        DefiniteObjectRole::Attacker => {
            combat_counterpart(environment, nominal, Some(CounterpartCombatRole::Attacker))
                .ok_or(COMBAT_ROLE_MISSING)
        }
    }
}

/// Reads `the ROLE NOUN [CONTROLLER]` (`definite_role_reference_starts`)
/// and resolves it (`resolve_definite_role`). The noun and an optional
/// controller relation are read by the shared object query; any other
/// qualifier, an exclusion, or a controller on a non-choice role is
/// refused, never dropped.
pub(in crate::oracle::canonical) fn recognize_definite_role_reference(
    cursor: &mut OracleTokenCursor<'_>,
    environment: &BindingEnvironment,
) -> MachineResult<PermanentEffectReference> {
    cursor.enter("permanent.subject.definite-role");
    cursor.consume("the")?;
    let role_word = cursor
        .peek()
        .map(str::to_owned)
        .ok_or_else(|| cursor.fail("a role word (`chosen`, `other`, `blocking`, `blocked`)"))?;
    let role = role_lexeme(&role_word)
        .ok_or_else(|| cursor.fail("a role word (`chosen`, `other`, `blocking`, `blocked`)"))?;
    cursor.consume(&role_word)?;
    cursor.enter("permanent.subject.definite-role.query");
    let query = super::super::recognize_object_query(cursor)?;
    let nominal = match query.predicate {
        ObjectPredicate::CardType(card_type) => TargetNominal::CardType(card_type),
        ObjectPredicate::ObjectKind(kind) => TargetNominal::Domain(kind),
        _ => return Err(cursor.fail("one noun naming the described object")),
    };
    cursor.require(
        !query.exclude_source,
        "a role description without a source exclusion",
    )?;
    cursor.require(
        query.controller.is_none() || role == DefiniteObjectRole::Chosen,
        "a controller relation only on a chosen-object description",
    )?;
    // The antecedent state the clause parents commit (the same state a
    // demonstrative anaphor reports, `demonstrative_binding_failure`).
    cursor.enter("permanent.subject.nominal-anaphor.antecedent");
    resolve_definite_role(environment, role, nominal, query.controller)
        .map_err(|expected| cursor.fail(expected))
}
