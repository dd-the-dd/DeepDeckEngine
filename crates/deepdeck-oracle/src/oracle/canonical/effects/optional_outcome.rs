//! `If you do` / `If you don't` after an optional instruction the sequence
//! itself states (CR 608.2c): `If it shares a creature type with this
//! creature, you may reveal it. If you do, create ...` (Kinship), `You may
//! reveal a Dinosaur card from your hand. If you do or if you control
//! another Dinosaur, you gain 3 life.`
//!
//! The condition language reads the outcome as a symbolic atom
//! (`ActionOutcomeNode::OptionalInstruction`), lowered as a pending
//! condition. Once the sequence's conditionals are wrapped, this module
//! rewrites each outcome conditional into the measured `optionalAction` of
//! the instruction just before it: its instructions become the measured
//! group (`actions`), the outcome's branches become `onPerformed` and
//! `onDeclined`. When a sentence conditional guards the instruction (it is
//! the last action of the guard's branch), a failed guard offers nothing,
//! so `you do` is false there: the outcome's declined branch also runs
//! where the guard fails. `you do or CONDITION` performs the branch, or
//! tests the condition where the instruction was declined or never offered.
//!
//! A restated declined outcome (`If you don't put the card onto the
//! battlefield,` after a guarded `you may put it onto the battlefield`)
//! states that the instruction did not happen: its branch runs where the
//! option was declined and where the guard kept it from being offered.
//!
//! A restated performance (`If you search your library this way`,
//! `ActionOutcomeNode::Performed`) is lowered as a pending condition that
//! `resolve_performed_actions` binds to the nearest earlier runtime action
//! recording that performance (`recordLibrarySearch`), read as
//! `bindingNotEmpty`: the binding exists only once that action ran.
//!
//! Anything else (no optional instruction just before the outcome, a
//! bare guarded `If you don't`, an instruction whose performance the runtime
//! cannot measure, a performance no earlier action records) is an explicit
//! failure, never an always-true outcome.
use super::*;

/// The pending outcome atom the condition lowering emits.
pub(in crate::oracle::canonical) const OPTIONAL_OUTCOME_CONDITION: &str = "pendingOptionalOutcome";

/// The pending performance atom the condition lowering emits.
const PERFORMED_ACTION_CONDITION: &str = "pendingPerformedAction";

/// `you search your library this way`: the pending condition naming the
/// record and the performer, bound by `resolve_performed_actions`.
pub(in crate::oracle::canonical) fn lower_pending_performed_action(
    node: &PerformedActionNode,
) -> Value {
    json!({
        "kind": PERFORMED_ACTION_CONDITION,
        "record": node.record.ir_name(),
        "performer": match node.performer {
            ResultPlayer::Controller => "controller",
            ResultPlayer::ActingPlayer => "actingPlayer",
        },
    })
}

/// Runtime kinds a measured instruction group may contain (the engine's
/// `optional_action` roles): selections, neutral bookkeeping and measured
/// primitives. The engine still validates every member.
const GROUP_MEMBER_KINDS: &[&str] = &[
    "chooseCards",
    "choosePermanents",
    "bind",
    "shuffleZone",
    "shuffleLibrariesHolding",
    "recordLibrarySearch",
    "revealCards",
    "drawCards",
    "mill",
    "discardCards",
    "discardHand",
    "gainLife",
    "loseLife",
    "sacrificePermanents",
    "sacrificePermanent",
    "exileCards",
    "removeCounters",
    "createTokens",
    "putCounters",
    "tapPermanent",
    "untapPermanent",
    "destroyPermanent",
    "exilePermanent",
    "returnToOwnersHand",
    "moveCards",
    "exileTargetCards",
    "dealDamage",
    "gainControlPermanent",
    "attachPermanent",
    "modifyPowerToughness",
    "grantKeyword",
    "payCost",
    "transformPermanent",
    "addPlayerCounters",
    "lookAtTopCards",
    "lookAtHand",
    "revealFromTopUntilCount",
    "addCardType",
    "setBasePowerToughness",
    "becomeCreature",
];

/// Runtime kinds whose performance is measured (a group needs one).
const MEASURED_KINDS: &[&str] = &[
    "revealCards",
    "drawCards",
    "mill",
    "discardCards",
    "discardHand",
    "gainLife",
    "loseLife",
    "sacrificePermanents",
    "sacrificePermanent",
    "exileCards",
    "removeCounters",
    "createTokens",
    "putCounters",
    "tapPermanent",
    "untapPermanent",
    "destroyPermanent",
    "exilePermanent",
    "returnToOwnersHand",
    "moveCards",
    "exileTargetCards",
    "dealDamage",
    "gainControlPermanent",
    "attachPermanent",
    "modifyPowerToughness",
    "grantKeyword",
    "payCost",
    "transformPermanent",
    "addPlayerCounters",
    "lookAtTopCards",
    "lookAtHand",
    "revealFromTopUntilCount",
    "addCardType",
    "setBasePowerToughness",
    "becomeCreature",
];

fn is_pending_outcome(value: &Value) -> bool {
    value["kind"].as_str() == Some(OPTIONAL_OUTCOME_CONDITION)
}

fn mentions_pending_outcome(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            is_pending_outcome(value) || map.values().any(mentions_pending_outcome)
        }
        Value::Array(items) => items.iter().any(mentions_pending_outcome),
        _ => false,
    }
}

/// The shape of an outcome condition this module rewrites.
enum OutcomeForm {
    /// `you do` (true) / `you don't` (false).
    Outcome { performed: bool },
    /// `you don't put the card onto the battlefield`: the restated
    /// instruction did not happen, declined or never offered.
    RestatedDeclined,
    /// `you do or CONDITION`: the condition is tested where the
    /// instruction was not performed.
    PerformedOr(Value),
}

fn outcome_form(condition: &Value) -> Option<OutcomeForm> {
    if is_pending_outcome(condition) {
        if condition["restated"].as_bool() == Some(true) {
            return (condition["performed"].as_bool() == Some(false))
                .then_some(OutcomeForm::RestatedDeclined);
        }
        return condition["performed"]
            .as_bool()
            .map(|performed| OutcomeForm::Outcome { performed });
    }
    if condition["kind"].as_str() != Some("or") {
        return None;
    }
    let operands = condition["operands"].as_array()?;
    let (outcomes, others): (Vec<&Value>, Vec<&Value>) = operands
        .iter()
        .partition(|operand| is_pending_outcome(operand));
    let [outcome] = outcomes.as_slice() else {
        return None;
    };
    if outcome["performed"].as_bool() != Some(true)
        || others.is_empty()
        || others
            .iter()
            .any(|operand| mentions_pending_outcome(operand))
    {
        return None;
    }
    let rest = match others.as_slice() {
        [single] => (*single).clone(),
        _ => json!({ "kind": "or", "operands": others }),
    };
    Some(OutcomeForm::PerformedOr(rest))
}

/// A conditional node over `then` and `otherwise`, or the branch alone when
/// the condition is absent.
fn conditional(condition: Value, then: Vec<Value>, otherwise: Vec<Value>) -> Value {
    json!({
        "kind": "conditional",
        "condition": condition,
        "then": then,
        "else": otherwise,
    })
}

/// Whether the instructions of an optional form a measured group: listed
/// members with one measured primitive, or a keyword action that publishes
/// its completion signal (`effect_program.rs`).
fn measured_group(effects: &[Value]) -> bool {
    crate::oracle::canonical::effects::signalled_keyword_group(effects)
        || !effects.is_empty()
            && effects.iter().all(|effect| {
                effect["kind"]
                    .as_str()
                    .is_some_and(|kind| GROUP_MEMBER_KINDS.contains(&kind))
            })
            && effects.iter().any(|effect| {
                effect["kind"]
                    .as_str()
                    .is_some_and(|kind| MEASURED_KINDS.contains(&kind))
            })
}

/// Rewrites `optionalEffects{player, effects}` into the measured
/// `optionalAction` whose outcomes are `performed` and `declined`.
fn measured_optional(
    cursor: &mut OracleTokenCursor<'_>,
    optional: &Value,
    performed: Vec<Value>,
    declined: Vec<Value>,
) -> Result<Value, EffectSequenceLoweringFailure> {
    cursor.enter("lower.sentence-condition.optional-outcome.instruction");
    let effects = optional["effects"].as_array().cloned().unwrap_or_default();
    let extra_fields = optional.as_object().is_some_and(|map| {
        map.keys()
            .any(|key| !matches!(key.as_str(), "kind" | "player" | "effects" | "oncePerTurn"))
    });
    if extra_fields {
        return Err(EffectSequenceLoweringFailure::UnsupportedSupportLimit(
            cursor.fail("an optional instruction without a revealed source"),
        ));
    }
    if !measured_group(&effects) {
        return Err(EffectSequenceLoweringFailure::UnsupportedSupportLimit(
            cursor.engine_gap(
                crate::oracle::canonical::engine_gap::EngineGap::MeasuredPerformance,
                "an optional instruction whose performance the runtime measures (CR 608.2c)",
            ),
        ));
    }
    let mut action = json!({
        "kind": "optionalAction",
        "player": optional["player"].clone(),
        "actions": effects,
        "onPerformed": performed,
    });
    if !declined.is_empty() {
        action["onDeclined"] = Value::Array(declined);
    }
    if let Some(once) = optional.get("oncePerTurn") {
        action["oncePerTurn"] = once.clone();
    }
    Ok(action)
}

/// The binding of an offered resolution-time cast of one card (`you may
/// cast it without paying its mana cost`, CR 608.2g): the option is the
/// cast's own (`castAnyNumber` without `mandatory`), and the cast binds the
/// spells it put on the stack, bound empty when nothing was cast, so the
/// instruction was performed exactly when that binding holds a spell (CR
/// 601.2i, 608.2c). A land play puts no spell on the stack and is not read
/// this way.
fn offered_cast_binding(effect: &Value) -> Option<&str> {
    (effect["kind"].as_str() == Some("castAnyNumber")
        && effect["maximum"]["kind"].as_str() == Some("integer")
        && effect["maximum"]["value"].as_i64() == Some(1)
        && effect.get("mandatory").is_none()
        && effect.get("playLands").is_none())
    .then(|| effect["bind"].as_str())
    .flatten()
}

/// The outcome of an offered cast: `performed` where its binding holds the
/// cast spell, `declined` otherwise.
fn offered_cast_outcome(binding: &str, performed: Vec<Value>, declined: Vec<Value>) -> Value {
    conditional(
        json!({ "kind": "bindingNotEmpty", "binding": binding }),
        performed,
        declined,
    )
}

/// Rewrites every outcome conditional of `effects` (one lowered sequence
/// level) into the measured optional instruction just before it.
pub(super) fn resolve_optional_outcomes(
    cursor: &mut OracleTokenCursor<'_>,
    effects: &mut Vec<Value>,
) -> Result<(), EffectSequenceLoweringFailure> {
    cursor.enter("lower.sentence-condition.performed-action");
    resolve_performed_actions(effects).map_err(|expected| {
        EffectSequenceLoweringFailure::UnsupportedSupportLimit(cursor.fail(expected))
    })?;
    let mut index = 0;
    while index < effects.len() {
        let outcome = &effects[index];
        if outcome["kind"].as_str() != Some("conditional")
            || !mentions_pending_outcome(&outcome["condition"])
        {
            index += 1;
            continue;
        }
        cursor.enter("lower.sentence-condition.optional-outcome");
        let form = outcome_form(&outcome["condition"]).ok_or_else(|| {
            EffectSequenceLoweringFailure::UnsupportedSupportLimit(cursor.fail(
                "`you do`, `you don't` or `you do or CONDITION` as the whole outcome condition",
            ))
        })?;
        let then = outcome["then"].as_array().cloned().unwrap_or_default();
        let otherwise = outcome["else"].as_array().cloned().unwrap_or_default();
        // What happens when the instruction was performed, declined, or
        // never offered because a guard failed.
        let (performed, declined, unoffered) = match form {
            OutcomeForm::Outcome { performed: true } => (then, otherwise.clone(), otherwise),
            OutcomeForm::Outcome { performed: false } => (otherwise, then, Vec::new()),
            // The restated instruction did not happen where the guard kept
            // it from being offered either (CR 608.2c).
            OutcomeForm::RestatedDeclined => (otherwise, then.clone(), then),
            OutcomeForm::PerformedOr(rest) => {
                let tested = conditional(rest, then.clone(), otherwise);
                (then, vec![tested.clone()], vec![tested])
            }
        };
        cursor.enter("lower.sentence-condition.optional-outcome.producer");
        // The first instruction of this sequence: its producer is the last
        // instruction of the program step before it (`You may reveal a
        // Dinosaur card from your hand. If you do or ...`), which the
        // program lowering resolves (`resolve_program_optional_outcomes`).
        let Some(producer_index) = index.checked_sub(1) else {
            index += 1;
            continue;
        };
        let producer = effects[producer_index].clone();
        let rewritten = match producer["kind"].as_str() {
            Some("optionalEffects") => measured_optional(cursor, &producer, performed, declined)?,
            // `you may cast it without paying its mana cost. If you do ...`:
            // the offered cast is its own option, measured by what it cast.
            Some("castAnyNumber") if offered_cast_binding(&producer).is_some() => {
                let binding = offered_cast_binding(&producer)
                    .expect("an offered cast checked by the guard")
                    .to_owned();
                effects[index] = offered_cast_outcome(&binding, performed, declined);
                index += 1;
                continue;
            }
            // `If it's a creature card, you may cast it without paying its
            // mana cost. If you don't cast it, ...`: the guarded offered
            // cast, whose declined outcome also runs where the guard kept
            // the cast from being offered (CR 608.2c).
            Some("conditional")
                if producer["then"]
                    .as_array()
                    .and_then(|then| then.last())
                    .and_then(offered_cast_binding)
                    .is_some() =>
            {
                cursor
                    .require(
                        producer["else"].as_array().is_none_or(Vec::is_empty)
                            && matches!(
                                outcome_form(&effects[index]["condition"]),
                                Some(
                                    OutcomeForm::Outcome { performed: true }
                                        | OutcomeForm::PerformedOr(_)
                                        | OutcomeForm::RestatedDeclined
                                )
                            ),
                        "`you do` or a restated `you don't VERB ...` after a guarded offered cast without an `Otherwise` branch",
                    )
                    .map_err(EffectSequenceLoweringFailure::UnsupportedSupportLimit)?;
                let mut guard_then = producer["then"].as_array().cloned().unwrap_or_default();
                let binding = guard_then
                    .last()
                    .and_then(offered_cast_binding)
                    .expect("an offered cast checked by the guard")
                    .to_owned();
                guard_then.push(offered_cast_outcome(&binding, performed, declined));
                let mut guarded = producer.clone();
                guarded["then"] = Value::Array(guard_then);
                guarded["else"] = Value::Array(unoffered);
                guarded
            }
            // A guarded instruction: the last action of a sentence
            // conditional without another branch.
            Some("conditional")
                if producer["then"]
                    .as_array()
                    .and_then(|then| then.last())
                    .is_some_and(|last| last["kind"].as_str() == Some("optionalEffects")) =>
            {
                let guard_else = producer["else"].as_array().cloned().unwrap_or_default();
                cursor
                    .require(
                        guard_else.is_empty(),
                        "a guarded optional instruction without an `Otherwise` branch",
                    )
                    .map_err(EffectSequenceLoweringFailure::UnsupportedSupportLimit)?;
                // `If you don't` after a guard: whether an instruction never
                // offered was declined is not stated (CR 608.2c).
                cursor
                    .require(
                        matches!(
                            outcome_form(&effects[index]["condition"]),
                            Some(
                                OutcomeForm::Outcome { performed: true }
                                    | OutcomeForm::PerformedOr(_)
                                    | OutcomeForm::RestatedDeclined
                            )
                        ),
                        "`you do` or a restated `you don't VERB ...` after a guarded optional instruction, not a bare `you don't`",
                    )
                    .map_err(EffectSequenceLoweringFailure::UnsupportedSupportLimit)?;
                let mut guard_then = producer["then"].as_array().cloned().unwrap_or_default();
                let optional = guard_then
                    .pop()
                    .expect("the guarded branch ends with its optional instruction");
                guard_then.push(measured_optional(cursor, &optional, performed, declined)?);
                let mut guarded = producer.clone();
                guarded["then"] = Value::Array(guard_then);
                guarded["else"] = Value::Array(unoffered);
                guarded
            }
            _ => {
                return Err(EffectSequenceLoweringFailure::UnsupportedSupportLimit(
                    cursor.fail("an optional instruction (`you may ...`) just before the outcome"),
                ));
            }
        };
        effects[producer_index] = rewritten;
        effects.remove(index);
    }
    Ok(())
}

/// Resolves the outcomes a program step left for the step before it, then
/// refuses any outcome still without its producer: an explicit failure,
/// never an always-true outcome.
pub(in crate::oracle::canonical) fn resolve_program_optional_outcomes(
    cursor: &mut OracleTokenCursor<'_>,
    effects: &mut Vec<Value>,
) -> MachineResult<()> {
    let unwrap = |failure| match failure {
        EffectSequenceLoweringFailure::UnsupportedSupportLimit(failure)
        | EffectSequenceLoweringFailure::FailedSupport(failure)
        | EffectSequenceLoweringFailure::FailedInvariant(failure) => failure,
    };
    nest_outcomes_of_guarded_options(effects);
    for effect in effects.iter_mut() {
        if effect["kind"].as_str() == Some("optionalEffects")
            && let Some(inner) = effect["effects"].as_array_mut()
            && inner.iter().any(|inner| {
                inner["kind"].as_str() == Some("conditional")
                    && mentions_pending_outcome(&inner["condition"])
            })
        {
            resolve_optional_outcomes(cursor, inner).map_err(unwrap)?;
        }
    }
    resolve_optional_outcomes(cursor, effects).map_err(unwrap)?;
    cursor.enter("lower.sentence-condition.performed-action.producer");
    cursor.require(
        !effects.iter().any(mentions_pending_performed),
        "an earlier instruction of the program recording the restated performance",
    )?;
    cursor.enter("lower.sentence-condition.optional-outcome.producer");
    cursor.require(
        !effects.iter().any(|effect| {
            effect["kind"].as_str() == Some("conditional")
                && mentions_pending_outcome(&effect["condition"])
        }),
        "an optional instruction just before the outcome",
    )
}

fn is_pending_performed(value: &Value) -> bool {
    value["kind"].as_str() == Some(PERFORMED_ACTION_CONDITION)
}

fn mentions_pending_performed(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            is_pending_performed(value) || map.values().any(mentions_pending_performed)
        }
        Value::Array(items) => items.iter().any(mentions_pending_performed),
        _ => false,
    }
}

/// The distinct `(record, performer)` pairs of the pending performances
/// under `value`.
fn pending_performances(value: &Value, found: &mut Vec<(String, String)>) {
    match value {
        Value::Object(map) => {
            if is_pending_performed(value) {
                let pair = (
                    value["record"].as_str().unwrap_or_default().to_owned(),
                    value["performer"].as_str().unwrap_or_default().to_owned(),
                );
                if !found.contains(&pair) {
                    found.push(pair);
                }
                return;
            }
            map.values()
                .for_each(|child| pending_performances(child, found));
        }
        Value::Array(items) => items
            .iter()
            .for_each(|child| pending_performances(child, found)),
        _ => {}
    }
}

/// Whether the runtime action `effect` records `record` for `performer`:
/// the record's action kind, run by the controller (`you`) or by another
/// single player the instruction named (`they`).
fn records_performance(effect: &Value, record: &str, performer: &str) -> bool {
    let Some(kind) = PerformedActionRecord::ALL
        .into_iter()
        .find(|known| known.ir_name() == record)
        .map(PerformedActionRecord::runtime_kind)
    else {
        return false;
    };
    if effect["kind"].as_str() != Some(kind) {
        return false;
    }
    let by_controller = effect["player"] == controller();
    match performer {
        "controller" => by_controller,
        "actingPlayer" => !by_controller && effect["player"].is_object(),
        _ => false,
    }
}

/// Every runtime action under `value` recording the performance, as JSON
/// pointers relative to `value`.
fn performance_producers(value: &Value, record: &str, performer: &str, path: &str) -> Vec<String> {
    let mut found = Vec::new();
    if records_performance(value, record, performer) {
        found.push(path.to_owned());
    }
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                // A condition is no action of the program.
                if key == "condition" {
                    continue;
                }
                let escaped = key.replace('~', "~0").replace('/', "~1");
                found.extend(performance_producers(
                    child,
                    record,
                    performer,
                    &format!("{path}/{escaped}"),
                ));
            }
        }
        Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                found.extend(performance_producers(
                    child,
                    record,
                    performer,
                    &format!("{path}/{index}"),
                ));
            }
        }
        _ => {}
    }
    found
}

/// The binding a performance producer records into: its existing `bind`,
/// else one keyed by the producer's own decision (`searchedCards/searched`),
/// distinct per producer of the program.
fn performance_binding(producer: &Value, record: &str) -> String {
    if let Some(existing) = producer["bind"].as_str() {
        return existing.to_owned();
    }
    fn first_decision(value: &Value) -> Option<String> {
        match value {
            Value::Object(map) => map
                .get("decisionId")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| map.values().find_map(first_decision)),
            Value::Array(items) => items.iter().find_map(first_decision),
            _ => None,
        }
    }
    match first_decision(&producer["cards"]) {
        Some(decision) => format!("{decision}/performed:{record}"),
        None => format!("performed:{record}"),
    }
}

/// Replaces every pending performance `(record, performer)` under `value`
/// with the presence of `binding`.
fn bind_pending_performance(value: &mut Value, record: &str, performer: &str, binding: &str) {
    if is_pending_performed(value)
        && value["record"].as_str() == Some(record)
        && value["performer"].as_str() == Some(performer)
    {
        *value = json!({ "kind": "bindingNotEmpty", "binding": binding });
        return;
    }
    match value {
        Value::Object(map) => map
            .values_mut()
            .for_each(|child| bind_pending_performance(child, record, performer, binding)),
        Value::Array(items) => items
            .iter_mut()
            .for_each(|child| bind_pending_performance(child, record, performer, binding)),
        _ => {}
    }
}

/// Whether an object query under `value` reads a library (`zone.kind`).
fn reads_library_zone(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.get("zone")
                .is_some_and(|zone| zone["kind"].as_str() == Some("library"))
                || map.values().any(reads_library_zone)
        }
        Value::Array(items) => items.iter().any(reads_library_zone),
        _ => false,
    }
}

/// Whether the choice a performance record reads (`cards`: the result of
/// the search's own `chooseCards`) offers library cards: the record and its
/// choice are sibling actions of one lowered level, or the choice sits in
/// the same instruction as the record (CR 701.23a).
fn record_choice_reads_library(effects: &[Value], record: &Value) -> bool {
    fn decision_ids(value: &Value, ids: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                if let Some(id) = map.get("decisionId").and_then(Value::as_str) {
                    ids.push(id.to_owned());
                }
                map.values().for_each(|child| decision_ids(child, ids));
            }
            Value::Array(items) => items.iter().for_each(|child| decision_ids(child, ids)),
            _ => {}
        }
    }
    fn choice_reads_library(value: &Value, ids: &[String]) -> bool {
        match value {
            Value::Object(map) => {
                (map.get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| ids.iter().any(|known| known == id))
                    && reads_library_zone(value))
                    || map.values().any(|child| choice_reads_library(child, ids))
            }
            Value::Array(items) => items.iter().any(|child| choice_reads_library(child, ids)),
            _ => false,
        }
    }
    let mut ids = Vec::new();
    decision_ids(&record["cards"], &mut ids);
    !ids.is_empty()
        && effects
            .iter()
            .any(|effect| choice_reads_library(effect, &ids))
}

/// Binds every pending performance of `effects` (one lowered level and the
/// branches nested in it) to the nearest earlier action recording it: the
/// last earlier instruction of the same level whose actions record the
/// performance (CR 608.2c). That instruction's recording actions bind one
/// runtime binding; the condition reads its presence. A pending performance
/// without an earlier producer at this level is left for the enclosing
/// program level, which refuses it if still unbound.
fn resolve_performed_actions(effects: &mut [Value]) -> Result<(), &'static str> {
    // Branches first: a producer inside the same branch is nearer.
    for effect in effects.iter_mut() {
        if let Value::Object(map) = effect {
            for (key, child) in map.iter_mut() {
                if key == "condition" {
                    continue;
                }
                if let Value::Array(items) = child
                    && items.iter().any(|item| item["kind"].is_string())
                {
                    resolve_performed_actions(items)?;
                }
            }
        }
    }
    for index in 0..effects.len() {
        let mut pending = Vec::new();
        pending_performances(&effects[index], &mut pending);
        for (record, performer) in pending {
            let Some((producer_index, pointers)) = (0..index).rev().find_map(|earlier| {
                let pointers = performance_producers(&effects[earlier], &record, &performer, "");
                (!pointers.is_empty()).then_some((earlier, pointers))
            }) else {
                continue;
            };
            // A library search record proves a searched library only in an
            // instruction whose choice reads a library (CR 701.23a).
            if record == PerformedActionRecord::LibrarySearch.ir_name()
                && !pointers.iter().any(|pointer| {
                    effects[producer_index]
                        .pointer(pointer)
                        .is_some_and(|producer| {
                            record_choice_reads_library(&effects[..=producer_index], producer)
                        })
                })
            {
                return Err("an earlier search whose searched zones include the library");
            }
            let bindings = pointers
                .iter()
                .filter_map(|pointer| effects[producer_index].pointer(pointer))
                .map(|producer| performance_binding(producer, &record))
                .collect::<std::collections::BTreeSet<_>>();
            let binding = match bindings.len() {
                1 => bindings.into_iter().next().expect("one binding"),
                _ => {
                    return Err(
                        "one binding for the actions of the instruction recording the restated performance",
                    );
                }
            };
            for pointer in &pointers {
                if let Some(producer) = effects[producer_index].pointer_mut(pointer) {
                    producer["bind"] = json!(binding);
                }
            }
            bind_pending_performance(&mut effects[index], &record, &performer, &binding);
        }
    }
    Ok(())
}

/// `You may look at the top card of your library. If it shares a creature
/// type with this creature, you may reveal it. If you do, ...` (Kinship):
/// the outcome's producer is the guarded option at the end of the previous
/// step's permission, which offers it only when that permission was used.
/// A `you do` outcome without a declined branch is false wherever the inner
/// option was not offered, so it is read inside the outer permission, after
/// the guarded option it measures (CR 608.2c).
fn nest_outcomes_of_guarded_options(effects: &mut Vec<Value>) {
    fn ends_with_guarded_option(effects: &[Value]) -> bool {
        effects.last().is_some_and(|last| {
            last["kind"].as_str() == Some("conditional")
                && last["else"].as_array().is_none_or(Vec::is_empty)
                && last["then"]
                    .as_array()
                    .and_then(|then| then.last())
                    .is_some_and(|option| option["kind"].as_str() == Some("optionalEffects"))
        })
    }
    let mut index = 1;
    while index < effects.len() {
        let outcome = &effects[index];
        let nestable = outcome["kind"].as_str() == Some("conditional")
            && outcome["else"].as_array().is_none_or(Vec::is_empty)
            && matches!(
                outcome_form(&outcome["condition"]),
                Some(OutcomeForm::Outcome { performed: true })
            )
            && effects[index - 1]["kind"].as_str() == Some("optionalEffects")
            && effects[index - 1]["effects"]
                .as_array()
                .is_some_and(|inner| ends_with_guarded_option(inner));
        if nestable {
            let outcome = effects.remove(index);
            if let Some(inner) = effects[index - 1]["effects"].as_array_mut() {
                inner.push(outcome);
            }
        } else {
            index += 1;
        }
    }
}
