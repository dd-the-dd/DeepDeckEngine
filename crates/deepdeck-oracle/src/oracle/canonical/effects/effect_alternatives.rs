//! Lowering of resolution alternatives (CR 608.2d): `ACTION or ACTION`.
//!
//! The effect sequence reads each alternative as an ordinary action and joins
//! the run with the `Or` connector; the actions are lowered in written order
//! like any other, with the bindings of the whole program. This frame then
//! replaces each maximal run of `or`-joined actions by one `chooseOneEffect`
//! whose options are the lowered actions. The chooser is the player who
//! performs the actions: the controller of an imperative, or the one written
//! performer every option names. Target declarations stay ability-wide
//! (CR 601.2c): a target an unchosen option names is still declared.
use super::*;

/// One run of alternatives: the first action and the action after the last.
struct AlternativeRun {
    first_effect: usize,
    end_effect: usize,
}

fn alternative_runs(sequence: &EffectSequenceNode) -> Vec<AlternativeRun> {
    let mut runs = Vec::new();
    let mut index = 0;
    while index < sequence.connectors.len() {
        if sequence.connectors[index] != EffectConnector::Or {
            index += 1;
            continue;
        }
        let first_effect = index;
        while index < sequence.connectors.len() && sequence.connectors[index] == EffectConnector::Or
        {
            index += 1;
        }
        runs.push(AlternativeRun {
            first_effect,
            end_effect: index + 1,
        });
    }
    runs
}

/// The one player who chooses among lowered options: the controller when no
/// primitive names a performer, else the single performer every primitive
/// of every option names. A mixture has no single chooser.
fn alternative_chooser(options: &[Vec<Value>]) -> Option<Value> {
    let performers = options
        .iter()
        .flatten()
        .map(|effect| effect.get("performer").cloned())
        .collect::<Vec<_>>();
    match performers.first()? {
        None => performers.iter().all(Option::is_none).then(controller),
        Some(performer) => performers
            .iter()
            .all(|other| other.as_ref() == Some(performer))
            .then(|| performer.clone()),
    }
}

/// Whether a lowered primitive distributes its body over several players or
/// objects (`each opponent ...`): its options are no longer one player's.
fn distributes_performers(effect: &Value) -> bool {
    matches!(
        effect.get("kind").and_then(Value::as_str),
        Some("forEachPlayer" | "forEachObject")
    ) && effect["effects"]
        .as_array()
        .is_some_and(|body| body.iter().any(|inner| inner.get("performer").is_some()))
}

/// Whether some reader of `values` names the binding `binding` (an object
/// collection `binding` slot or a `boundValue` id).
fn reads_binding(values: &[Value], binding: &str) -> bool {
    fn walk(value: &Value, binding: &str) -> bool {
        match value {
            Value::Array(values) => values.iter().any(|value| walk(value, binding)),
            Value::Object(object) => {
                object.get("binding").and_then(Value::as_str) == Some(binding)
                    || (object.get("kind").and_then(Value::as_str) == Some("boundValue")
                        && object.get("id").and_then(Value::as_str) == Some(binding))
                    || object.values().any(|value| walk(value, binding))
            }
            _ => false,
        }
    }
    values.iter().any(|value| walk(value, binding))
}

/// The result name a lowered producer gives a later reader: the object
/// binding it installs (a `bind` slot, or the `id` of a `bind` step such as
/// `the top card of your library`), read as a collection `binding` or a
/// `boundValue`, or the id of a card choice (`chooseCards`), read as its
/// `decisionResult`. Each is returned with whether `values` reads it.
fn produced_result(effect: &Value) -> Option<ProducedResult> {
    if let Some(binding) = effect.get("bind").and_then(Value::as_str) {
        return Some(ProducedResult::Binding(binding.to_owned()));
    }
    if effect["kind"] == "bind"
        && let Some(binding) = effect.get("id").and_then(Value::as_str)
    {
        return Some(ProducedResult::Binding(binding.to_owned()));
    }
    (effect["kind"] == "chooseCards")
        .then(|| effect.get("id").and_then(Value::as_str))
        .flatten()
        .map(|id| ProducedResult::Decision(id.to_owned()))
}

#[derive(Clone, PartialEq, Eq)]
enum ProducedResult {
    Binding(String),
    Decision(String),
}

impl ProducedResult {
    fn read_by(&self, values: &[Value]) -> bool {
        match self {
            Self::Binding(binding) => reads_binding(values, binding),
            Self::Decision(id) => reads_decision(values, id),
        }
    }
}

/// The primitive kind of every step of one alternative.
fn step_kinds(option: &[Value]) -> Vec<Value> {
    option.iter().map(|effect| effect["kind"].clone()).collect()
}

/// Whether two alternatives run the same primitives in the same order except
/// at `position`, where each produces its result.
fn same_steps_but(left: &[Value], right: &[Value], position: usize) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .enumerate()
            .all(|(index, (left, right))| index == position || left == right)
}

/// Whether some reader of `values` names the decision `id` through its
/// `decisionResult`.
fn reads_decision(values: &[Value], id: &str) -> bool {
    fn walk(value: &Value, id: &str) -> bool {
        match value {
            Value::Array(values) => values.iter().any(|value| walk(value, id)),
            Value::Object(object) => {
                (object.get("kind").and_then(Value::as_str) == Some("decisionResult")
                    && object.get("decisionId").and_then(Value::as_str) == Some(id))
                    || object.values().any(|value| walk(value, id))
            }
            _ => false,
        }
    }
    values.iter().any(|value| walk(value, id))
}

/// Renames the decision `from` to `to` in one alternative: its producer and
/// every `decisionResult` of it the alternative reads.
fn rename_decision(value: &mut Value, from: &str, to: &str) {
    match value {
        Value::Array(values) => values
            .iter_mut()
            .for_each(|value| rename_decision(value, from, to)),
        Value::Object(object) => {
            let kind = object
                .get("kind")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let field = match kind.as_deref() {
                Some("decisionResult") => Some("decisionId"),
                Some("chooseCards") => Some("id"),
                _ => None,
            };
            if let Some(field) = field
                && object.get(field).and_then(Value::as_str) == Some(from)
            {
                object.insert(field.to_owned(), json!(to));
            }
            object
                .values_mut()
                .for_each(|value| rename_decision(value, from, to));
        }
        _ => {}
    }
}

/// `Destroy all green creatures or all white creatures. ... You lose 2 life
/// for each creature that died this way.`, `You may reveal an artifact card
/// you own from outside the game or choose a face-up artifact card you own
/// in exile. Put that card into your hand.` (CR 608.2c, 608.2d): an
/// instruction after the choice reads the result of whichever alternative
/// was chosen. The result the sequence gave one alternative's producer (an
/// object binding or a card choice) is given to the producer at the same
/// position of every other alternative when it is the same primitive (a card
/// choice of the same number of cards); only
/// the chosen alternative runs, so the one name holds its result. An
/// alternative without such a producer leaves the read without a result, so
/// the frame is refused (`false`) rather than read as nothing.
fn share_results_read_outside(options: &mut [Vec<Value>], outside: &[Value]) -> bool {
    let mut shared = Vec::new();
    for option in options.iter() {
        for (position, effect) in option.iter().enumerate() {
            if let Some(result) = produced_result(effect)
                && result.read_by(outside)
            {
                shared.push((position, effect.clone(), result, step_kinds(option)));
            }
        }
    }
    for (position, producer, result, producer_steps) in shared {
        for option in options.iter_mut() {
            let Some(effect) = option.get(position) else {
                return false;
            };
            let same_primitive = effect["kind"] == producer["kind"];
            match (&result, produced_result(effect)) {
                (_, Some(existing)) if existing == result => {}
                // `Reveal a card from your hand or the top card of your
                // library. If you reveal a creature card this way, ...`
                // (CR 608.2c): one alternative fixes its cards with a `bind`
                // step, the other chooses them; the alternatives then act on
                // their cards alike. The chosen cards are bound under the
                // same name, so the later instruction reads the cards of
                // whichever alternative ran.
                (ProducedResult::Binding(binding), Some(ProducedResult::Decision(local)))
                    if producer["kind"] == "bind"
                        && effect["kind"] == "chooseCards"
                        && same_steps_but(&producer_steps, &step_kinds(option), position) =>
                {
                    option.push(json!({"kind":"bind", "id":binding,
                        "value":{"kind":"decisionResult", "decisionId":local}}));
                }
                _ if !same_primitive => return false,
                (ProducedResult::Binding(binding), None) => {
                    option[position]["bind"] = json!(binding);
                }
                // The same cards in the same number: a singular reader of
                // one alternative's card is never handed another's set.
                (ProducedResult::Decision(id), Some(ProducedResult::Decision(local)))
                    if effect.get("minimum") == producer.get("minimum")
                        && effect.get("maximum") == producer.get("maximum") =>
                {
                    for effect in option.iter_mut() {
                        rename_decision(effect, &local, id);
                    }
                }
                _ => return false,
            }
        }
    }
    true
}

/// Replaces each run of `or`-joined actions by one resolution choice and
/// keeps `action_starts` aligned for the frames lowered after it.
pub(super) fn apply_alternative_frames(
    cursor: &mut OracleTokenCursor<'_>,
    sequence: &EffectSequenceNode,
    action_starts: &mut [(usize, usize)],
    effects: &mut Vec<Value>,
) -> Result<(), EffectSequenceLoweringFailure> {
    let runs = alternative_runs(sequence);
    // Later runs first, so earlier positions stay valid while splicing.
    for run in runs.iter().rev() {
        cursor.enter("lower.alternatives.options");
        let from = action_starts[run.first_effect].0;
        let to = action_starts[run.end_effect].0;
        let mut options = Vec::with_capacity(run.end_effect - run.first_effect);
        for effect_index in run.first_effect..run.end_effect {
            let start = action_starts[effect_index].0;
            let end = action_starts[effect_index + 1].0;
            cursor.require(
                start < end,
                "an alternative that lowers to at least one executable step",
            )?;
            options.push(effects[start..end].to_vec());
        }
        cursor.enter("lower.alternatives.chooser");
        if options.iter().flatten().any(distributes_performers) {
            return Err(EffectSequenceLoweringFailure::UnsupportedSupportLimit(cursor.fail(
                "alternatives one player chooses between (each player's own choice is not represented)",
            )));
        }
        let chooser = alternative_chooser(&options).ok_or_else(|| {
            EffectSequenceLoweringFailure::UnsupportedSupportLimit(
                cursor.fail("one player performing every alternative, who chooses among them"),
            )
        })?;
        cursor.enter("lower.alternatives.shared-result");
        let outside = effects[..from]
            .iter()
            .chain(&effects[to..])
            .cloned()
            .collect::<Vec<_>>();
        if !share_results_read_outside(&mut options, &outside) {
            return Err(EffectSequenceLoweringFailure::UnsupportedSupportLimit(cursor.fail(
                "a result a later instruction reads that every alternative produces in the same role",
            )));
        }
        let options = options
            .into_iter()
            .enumerate()
            .map(|(index, effects)| {
                json!({
                    "label": format!("alternative {}", index + 1),
                    "effects": effects,
                })
            })
            .collect::<Vec<_>>();
        effects.splice(
            from..to,
            [json!({
                "kind": "chooseOneEffect",
                "player": chooser,
                "options": options,
            })],
        );
        for start in action_starts.iter_mut() {
            if start.0 >= to {
                start.0 = start.0 - (to - from) + 1;
            } else if start.0 > from {
                start.0 = from;
            }
        }
    }
    Ok(())
}
