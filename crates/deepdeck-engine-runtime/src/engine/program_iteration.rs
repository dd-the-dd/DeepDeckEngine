//! Program control of a resolving ability over its own steps (CR 608.2c).
//!
//! ```json
//! {"kind": "repeatableProcess", "process": "repeatedProcess",
//!  "maxRepeats": {"kind": "integer", "value": 1},
//!  "effects": [ ..., {"kind": "repeatProcess", "process": "repeatedProcess"} ]}
//! {"kind": "forEachObject", "objects": ..., "bind": "member",
//!  "effects": [...], "collect": {"bind": "createdTokens", "objects": ...}}
//! ```
//!
//! `repeatProcess` is an ordinary step: reaching it (a conditional or an
//! outcome may govern it) asks the enclosing process to be performed again.
//! Each new performance starts from the bindings and resolution decisions
//! the process started with, so no choice or result of an earlier pass is
//! silently reused. `maxRepeats` is read once, before the first pass. A
//! process that keeps asking to be repeated past the engine's resource limit
//! is refused with an explicit error, never silently stopped.
//!
//! An object iteration binds each member in turn; its body's bindings are
//! the program's, and `collect` republishes the union of a result every pass
//! bound (the tokens each pass created) for the steps after the loop.
//!
//! ```json
//! {"kind": "repeatWhileChosen", "player": {"kind": "controllerOf", ...},
//!  "effects": [...], "accumulate": ["topCards", "actionResult:0"]}
//! ```
//!
//! `As many times as you choose, you may ACTION` (CR 608.2d): before each
//! performance the player chooses whether to perform it again; declining
//! ends the loop. Each pass binds its own results, and every object-set
//! binding named by `accumulate` is republished after the loop as the union
//! of what every pass bound (`the cards exiled this way` names the cards of
//! every pass). A binding no pass made is the empty set. A player who keeps
//! choosing past the engine's resource limit is refused explicitly.
use super::*;

/// The most extra performances a repeated process may ask for before the
/// engine refuses it (a resource limit, not a rule of the game).
pub(super) const REPEATED_PROCESS_LIMIT: usize = 512;

fn repetition_signal(process: &str) -> String {
    format!("repeatProcess:{process}")
}

fn contains_repetition_of(value: &Value, process: &str) -> bool {
    match value {
        Value::Object(map) => {
            (value_kind(value) == Some("repeatProcess")
                && value["process"].as_str() == Some(process))
                || map
                    .values()
                    .any(|child| contains_repetition_of(child, process))
        }
        Value::Array(items) => items
            .iter()
            .any(|child| contains_repetition_of(child, process)),
        _ => false,
    }
}

pub(super) fn program_iteration_supported(effect: &Value) -> Option<bool> {
    match value_kind(effect) {
        Some("repeatableProcess") => Some(effect["process"].as_str().is_some_and(|process| {
            !process.is_empty()
                && effect
                    .get("maxRepeats")
                    .is_none_or(numeric_expression_supported)
                && repeat_until_supported(effect)
                && effect["effects"].as_array().is_some_and(|effects| {
                    !effects.is_empty()
                        && effects
                            .iter()
                            .any(|child| contains_repetition_of(child, process))
                        && effects
                            .iter()
                            .map(|child| without_repetition_of(child, process))
                            .all(|child| effect_supported(&child))
                })
        })),
        Some("repeatWhileChosen") => Some(
            player_reference_supported(&effect["player"])
                && effect["effects"].as_array().is_some_and(|effects| {
                    !effects.is_empty() && effects.iter().all(effect_supported)
                })
                && effect.get("accumulate").is_none_or(|names| {
                    names.as_array().is_some_and(|names| {
                        names
                            .iter()
                            .all(|name| name.as_str().is_some_and(|name| !name.is_empty()))
                    })
                }),
        ),
        // A repetition is a step of its own process only: validated by the
        // enclosing `repeatableProcess`, never on its own.
        Some("repeatProcess" | "unresolvedRepeatedProcess") => Some(false),
        _ => None,
    }
}

/// `until` of a repeated process: a condition read after each performance
/// over the object sets named by `accumulate` (the union of every
/// performance), with a `progress` set among them whose emptiness after a
/// performance ends the repetition. All three or none.
fn repeat_until_supported(effect: &Value) -> bool {
    match (
        effect.get("until"),
        effect.get("accumulate"),
        effect.get("progress"),
    ) {
        (None, None, None) => true,
        (Some(until), Some(names), Some(progress)) => {
            effect.get("maxRepeats").is_none()
                && condition_supported(until)
                && names.as_array().is_some_and(|names| {
                    !names.is_empty()
                        && names
                            .iter()
                            .all(|name| name.as_str().is_some_and(|name| !name.is_empty()))
                        && names.contains(progress)
                })
        }
        _ => false,
    }
}

/// A step that does nothing, supported wherever a step is: it stands for a
/// repetition of the process being validated.
fn empty_step() -> Value {
    json!({
        "kind": "conditional",
        "condition": {
            "kind": "compare",
            "operator": "==",
            "left": {"kind": "integer", "value": 0},
            "right": {"kind": "integer", "value": 0},
        },
        "then": [],
        "else": [],
    })
}

/// `value` with every repetition of `process` replaced by an empty step,
/// so the rest of the process is validated as ordinary steps.
fn without_repetition_of(value: &Value, process: &str) -> Value {
    if value_kind(value) == Some("repeatProcess") && value["process"].as_str() == Some(process) {
        return empty_step();
    }
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, child)| (key.clone(), without_repetition_of(child, process)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|child| without_repetition_of(child, process))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The `collect` slot of an object iteration: a binding distinct from the
/// member's, republished with the objects every pass bound.
pub(super) fn object_iteration_collect_supported(effect: &Value) -> bool {
    effect.get("collect").is_none_or(|collect| {
        collect["bind"]
            .as_str()
            .is_some_and(|id| !id.is_empty() && Some(id) != effect["bind"].as_str())
            && object_expression_supported(&collect["objects"])
    })
}

impl GameEngine {
    pub(super) fn execute_program_iteration(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<bool, EngineError> {
        match value_kind(effect) {
            Some("repeatProcess") => {
                let process = effect["process"]
                    .as_str()
                    .ok_or_else(|| EngineError::new("a repetition names its process"))?;
                bindings.insert(repetition_signal(process), RuntimeBinding::Integer(1));
                Ok(true)
            }
            Some("repeatableProcess") => {
                self.execute_repeatable_process(
                    effect,
                    stack_object,
                    bindings,
                    decisions,
                    provider,
                    REPEATED_PROCESS_LIMIT,
                )?;
                Ok(true)
            }
            Some("repeatWhileChosen") => {
                self.execute_chosen_repetition(
                    effect,
                    stack_object,
                    bindings,
                    decisions,
                    provider,
                    REPEATED_PROCESS_LIMIT,
                )?;
                Ok(true)
            }
            Some("unresolvedRepeatedProcess") => Err(EngineError::new(
                "a repetition whose process is not resolved reached execution",
            )),
            _ => Ok(false),
        }
    }

    /// Performs the process, then performs it again each time a pass
    /// reached its repetition step, up to `maxRepeats` more times when
    /// bounded. More than `limit` extra passes is an explicit refusal.
    pub(super) fn execute_repeatable_process(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
        limit: usize,
    ) -> Result<(), EngineError> {
        let process = effect["process"]
            .as_str()
            .ok_or_else(|| EngineError::new("a repeated process requires an id"))?;
        let signal = repetition_signal(process);
        // `once`, `X more times`: read once, before the first performance.
        let bound = match effect.get("maxRepeats") {
            None => None,
            Some(expression) => Some(
                self.runtime_numeric_expression(expression, stack_object, bindings, decisions)
                    .ok_or_else(|| EngineError::new("a repeated process has an unresolved bound"))?
                    .max(0),
            ),
        };
        let entry_bindings = bindings.clone();
        let entry_decisions = decisions.clone();
        let mut repeated = 0_usize;
        // `until ... this way`: the sets every performance bound, unioned.
        let accumulate = effect["accumulate"]
            .as_array()
            .map(|names| {
                names
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mut accumulated: Vec<Vec<String>> = vec![Vec::new(); accumulate.len()];
        loop {
            bindings.remove(&signal);
            self.execute_effects(
                &effect["effects"],
                stack_object,
                bindings,
                decisions,
                provider,
            )?;
            let requested = bindings.remove(&signal).is_some();
            if let Some(until) = effect.get("until") {
                let progressed = matches!(
                    effect["progress"].as_str().and_then(|name| bindings.get(name)),
                    Some(RuntimeBinding::Objects(objects)) if !objects.is_empty()
                );
                for (name, members) in accumulate.iter().zip(accumulated.iter_mut()) {
                    match bindings.get(name) {
                        None => {}
                        Some(RuntimeBinding::Objects(objects)) => {
                            for object in objects {
                                if !members.contains(object) {
                                    members.push(object.clone());
                                }
                            }
                        }
                        Some(_) => {
                            return Err(EngineError::new(format!(
                                "the accumulated result {name} of a repeated process is an object set"
                            )));
                        }
                    }
                    bindings.insert(name.clone(), RuntimeBinding::Objects(members.clone()));
                }
                // CR 608.2c: the process stops at its first satisfied stop,
                // or once a performance could not be performed at all.
                if !progressed
                    || self.state.outcome.is_some()
                    || self.checked_runtime_numeric_condition(
                        until,
                        stack_object,
                        bindings,
                        decisions,
                    )?
                {
                    return Ok(());
                }
            } else if !requested || self.state.outcome.is_some() {
                return Ok(());
            }
            if bound.is_some_and(|bound| repeated >= usize::try_from(bound).unwrap_or(0)) {
                return Ok(());
            }
            repeated += 1;
            if repeated > limit {
                return Err(EngineError::new(format!(
                    "a repeated process asked for more than {limit} performances; the engine refuses it"
                )));
            }
            // A new performance: no binding or choice of the last pass.
            *bindings = entry_bindings.clone();
            *decisions = entry_decisions.clone();
            for (name, members) in accumulate.iter().zip(&accumulated) {
                // The stop reads every performance's results so far.
                bindings.insert(name.clone(), RuntimeBinding::Objects(members.clone()));
            }
        }
    }

    /// `As many times as you choose, you may ACTION` (CR 608.2d): the player
    /// chooses before every pass; a declined choice, or a game that ended,
    /// stops the loop. The object sets the passes bound under the
    /// `accumulate` names are republished as their union afterwards.
    pub(super) fn execute_chosen_repetition(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
        limit: usize,
    ) -> Result<(), EngineError> {
        let names = effect["accumulate"]
            .as_array()
            .map(|names| {
                names
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mut accumulated: BTreeMap<String, (Vec<String>, BTreeSet<String>)> = names
            .iter()
            .map(|name| (name.clone(), (Vec::new(), BTreeSet::new())))
            .collect();
        let Some(player_id) = self.resolve_player(&effect["player"], stack_object, bindings) else {
            for name in &names {
                bindings.insert(name.clone(), RuntimeBinding::Objects(Vec::new()));
            }
            return Ok(());
        };
        let mut performed = 0_usize;
        loop {
            if self.state.outcome.is_some() {
                break;
            }
            let again = self.confirm_resolution_action(
                stack_object,
                provider,
                &player_id,
                "Perform the instruction again",
            )?;
            if !again {
                break;
            }
            performed += 1;
            if performed > limit {
                return Err(EngineError::new(format!(
                    "a chosen repetition was performed more than {limit} times; the engine refuses it"
                )));
            }
            // A pass binds its own results: no binding of the last pass is
            // read as this pass's.
            for name in &names {
                bindings.remove(name);
            }
            self.execute_effects(
                &effect["effects"],
                stack_object,
                bindings,
                decisions,
                provider,
            )?;
            for name in &names {
                let (members, seen) = accumulated
                    .get_mut(name)
                    .expect("every accumulated name has a collection");
                match bindings.get(name) {
                    None => {}
                    Some(RuntimeBinding::Objects(objects)) => {
                        for object in objects {
                            if seen.insert(object.clone()) {
                                members.push(object.clone());
                            }
                        }
                    }
                    Some(_) => {
                        return Err(EngineError::new(format!(
                            "the accumulated result {name} of a chosen repetition is an object set"
                        )));
                    }
                }
            }
        }
        for (name, (members, _)) in accumulated {
            bindings.insert(name, RuntimeBinding::Objects(members));
        }
        Ok(())
    }

    /// One pass per object of the iterated set, the member bound under
    /// `bind` and the enclosing binding restored afterwards; `collect`
    /// publishes the union of a result of every pass.
    pub(super) fn execute_object_iteration(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        // A declared set is iterated over its members that are still legal
        // targets (CR 608.2b): a departed member gets no pass.
        let objects = if value_kind(&effect["objects"]) == Some("chosenTargets") {
            let decision_id = effect["objects"]["id"].as_str().unwrap_or_default();
            let ordinal_prefix = format!("{decision_id}:");
            stack_object
                .targets
                .iter()
                .filter(|(target_id, target)| {
                    (target_id.as_str() == decision_id || target_id.starts_with(&ordinal_prefix))
                        && self.target_is_legal_for_stack_object(target_id, target, stack_object)
                })
                .filter_map(|(_, target)| match target {
                    TargetRef::Permanent { instance_id } => Some(instance_id.clone()),
                    _ => None,
                })
                .collect()
        } else {
            self.resolve_runtime_object_ids(&effect["objects"], stack_object, bindings, decisions)
                .unwrap_or_default()
        };
        let Some(binding_id) = effect["bind"].as_str() else {
            return Ok(());
        };
        let nested = Value::Array(effect["effects"].as_array().cloned().unwrap_or_default());
        let prior_binding = bindings.get(binding_id).cloned();
        let mut collected = Vec::new();
        let mut seen = BTreeSet::new();
        // CR 101.4, 603.2c: the same instruction performed for each member
        // is one simultaneous event (`Each creature deals 1 damage to its
        // controller`), so each child instruction shares one event batch
        // across the passes, as a player iteration does.
        let children = effect["effects"].as_array().map_or(0, Vec::len);
        let enclosing = self.begin_shared_child_batches(children);
        // Whether a cost was paid is the result of one pass: the next member
        // is offered the payment again under the same identifier.
        let outer_results = decisions.keys().cloned().collect::<BTreeSet<_>>();
        let result = (|| {
            for instance_id in objects {
                self.restart_shared_child_batches();
                decisions.retain(|id, result| !result.is_boolean() || outer_results.contains(id));
                bindings.insert(
                    binding_id.to_string(),
                    RuntimeBinding::Target(TargetRef::Permanent { instance_id }),
                );
                self.execute_effects(&nested, stack_object, bindings, decisions, provider)?;
                if let Some(collect) = effect.get("collect") {
                    let pass = self
                        .resolve_runtime_object_ids(
                            &collect["objects"],
                            stack_object,
                            bindings,
                            decisions,
                        )
                        .unwrap_or_default();
                    for object in pass {
                        if seen.insert(object.clone()) {
                            collected.push(object);
                        }
                    }
                }
            }
            Ok::<(), EngineError>(())
        })();
        self.end_shared_child_batches(enclosing);
        result?;
        if let Some(prior) = prior_binding {
            bindings.insert(binding_id.to_string(), prior);
        } else {
            bindings.remove(binding_id);
        }
        if let Some(id) = effect
            .get("collect")
            .and_then(|collect| collect["bind"].as_str())
        {
            bindings.insert(id.to_string(), RuntimeBinding::Objects(collected));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "program_iteration_collection_tests.rs"]
mod collection_member_tests;
