//! Player choice procedures: voting (CR 701.38).
//!
//! A vote is one procedure of a player population. Each voter, in turn
//! order from the active player or from the player a turn-order frame names
//! (`Starting with you`), chooses one of the written options as an ordinary
//! resolution decision; the tally of every option is then bound for the rest
//! of the resolving program. A secret vote (CR 701.38d) records no cast vote
//! before every voter has chosen; the votes are then revealed together.
//!
//! Recorded bindings (the IR contract of the parser's
//! `effects/choice_procedure.rs`):
//!
//! ```text
//! vote  BIND:options          the options, in written order
//!       BIND:option:OPTION    the votes OPTION received
//! ```
//!
//! Readers: `voteTally` (one option's votes), `greatestOtherVoteTally` (the
//! most votes any other option received) and `leadingVoteOptionCount` (the
//! options tied for the most votes). A reader evaluated without its vote is
//! unresolved, never zero.
use super::*;

const VOTE_KEYS: &[&str] = &["kind", "voters", "options", "bind", "secret", "turnOrder"];

fn binding_name_supported(value: &Value) -> bool {
    value.as_str().is_some_and(|id| !id.is_empty())
}

/// The written options of a vote: at least two pairwise distinct non-empty
/// strings (CR 701.38a).
fn vote_options(effect: &Value) -> Option<Vec<String>> {
    let options = effect["options"]
        .as_array()?
        .iter()
        .map(|option| {
            option
                .as_str()
                .filter(|option| !option.is_empty())
                .map(ToOwned::to_owned)
        })
        .collect::<Option<Vec<_>>>()?;
    let distinct = options.iter().collect::<BTreeSet<_>>().len() == options.len();
    (options.len() >= 2 && distinct).then_some(options)
}

/// `turnOrder`: `{"startingWith": PLAYER}` only.
fn turn_order_supported(order: &Value) -> bool {
    order
        .as_object()
        .is_some_and(|map| map.len() == 1 && map.contains_key("startingWith"))
        && player_reference_supported(&order["startingWith"])
}

/// `Some(...)` for a choice procedure primitive.
pub(super) fn choice_procedure_effect_supported(effect: &Value) -> Option<bool> {
    if value_kind(effect) != Some("vote") {
        return None;
    }
    Some(
        effect
            .as_object()
            .is_some_and(|map| map.keys().all(|key| VOTE_KEYS.contains(&key.as_str())))
            && binding_name_supported(&effect["bind"])
            && vote_options(effect).is_some()
            && (player_set_reference_supported(&effect["voters"])
                || player_complement_reference_supported(&effect["voters"]))
            && effect
                .get("secret")
                .is_none_or(|secret| secret.as_bool() == Some(true))
            && effect.get("turnOrder").is_none_or(turn_order_supported),
    )
}

/// `Some(...)` for a reader of a vote tally.
pub(super) fn vote_reader_supported(expression: &Value) -> Option<bool> {
    let option = || binding_name_supported(&expression["option"]);
    let binding = || binding_name_supported(&expression["binding"]);
    match value_kind(expression) {
        Some("voteTally" | "greatestOtherVoteTally") => {
            Some(binding() && option() && expression.as_object().is_some_and(|map| map.len() == 3))
        }
        Some("leadingVoteOptionCount") => {
            Some(binding() && expression.as_object().is_some_and(|map| map.len() == 2))
        }
        _ => None,
    }
}

fn options_key(bind: &str) -> String {
    format!("{bind}:options")
}

fn option_key(bind: &str, option: &str) -> String {
    format!("{bind}:option:{option}")
}

/// The tally a vote recorded under `bind`, in written option order; `None`
/// when no vote of that binding resolved in this program.
fn recorded_tally(
    bindings: &BTreeMap<String, RuntimeBinding>,
    bind: &str,
) -> Option<Vec<(String, i32)>> {
    let Some(RuntimeBinding::Objects(options)) = bindings.get(&options_key(bind)) else {
        return None;
    };
    options
        .iter()
        .map(|option| match bindings.get(&option_key(bind, option)) {
            Some(RuntimeBinding::Integer(votes)) => Some((option.clone(), *votes)),
            _ => None,
        })
        .collect()
}

/// The value of a vote reader: `Some(None)` when its vote never resolved or
/// does not offer its option, so a reader never counts zero for a vote that
/// did not happen. `None` for any other expression.
pub(super) fn vote_reader_value(
    expression: &Value,
    bindings: &BTreeMap<String, RuntimeBinding>,
) -> Option<Option<i32>> {
    let kind = value_kind(expression)?;
    if !matches!(
        kind,
        "voteTally" | "greatestOtherVoteTally" | "leadingVoteOptionCount"
    ) {
        return None;
    }
    let Some(tally) = expression["binding"]
        .as_str()
        .and_then(|bind| recorded_tally(bindings, bind))
    else {
        return Some(None);
    };
    let option = expression["option"].as_str();
    Some(match kind {
        "voteTally" => option.and_then(|option| {
            tally
                .iter()
                .find(|(offered, _)| offered == option)
                .map(|(_, votes)| *votes)
        }),
        "greatestOtherVoteTally" => option
            .filter(|option| tally.iter().any(|(offered, _)| offered == option))
            .map(|option| {
                tally
                    .iter()
                    .filter(|(offered, _)| offered != option)
                    .map(|(_, votes)| *votes)
                    .max()
                    .unwrap_or(0)
            }),
        _ => {
            let most = tally.iter().map(|(_, votes)| *votes).max().unwrap_or(0);
            Some(tally.iter().filter(|(_, votes)| *votes == most).count() as i32)
        }
    })
}

/// `voters` reordered to proceed in turn order from `first` (CR 701.38a):
/// each voter's seat distance from the first player's seat.
pub(super) fn order_from_seat(voters: &mut [String], seats: &[String], first: &str) {
    let count = seats.len().max(1);
    let start = seats.iter().position(|seat| seat == first).unwrap_or(0);
    voters.sort_by_key(|voter| {
        seats
            .iter()
            .position(|seat| seat == voter)
            .map_or(count, |index| (index + count - start) % count)
    });
}

impl GameEngine {
    /// Runs a choice procedure primitive. `Ok(false)` for any other effect.
    pub(super) fn execute_choice_procedure_effect(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<bool, EngineError> {
        if value_kind(effect) != Some("vote") {
            return Ok(false);
        }
        self.execute_vote(effect, stack_object, bindings, decisions, provider)?;
        Ok(true)
    }

    /// CR 701.38a-d: each voter chooses one option in turn order; the tally
    /// is bound once every vote is cast.
    fn execute_vote(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<(), EngineError> {
        let bind = effect["bind"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or_else(|| EngineError::new("a vote without its result binding"))?
            .to_string();
        let options = vote_options(effect)
            .ok_or_else(|| EngineError::new("a vote requires two distinct named options"))?;
        let secret = effect["secret"].as_bool() == Some(true);
        let mut voters = self.player_iteration_ids(&effect["voters"], stack_object, bindings)?;
        if let Some(order) = effect.get("turnOrder") {
            let first = self
                .resolve_player(&order["startingWith"], stack_object, bindings)
                .ok_or_else(|| EngineError::new("a vote's first voter is unresolved"))?;
            let seats = self
                .state
                .players
                .iter()
                .map(|player| player.id.clone())
                .collect::<Vec<_>>();
            order_from_seat(&mut voters, &seats, &first);
        }
        let mut cast = Vec::with_capacity(voters.len());
        for voter in &voters {
            let decision_id = format!("{bind}:voter:{voter}");
            self.make_resolution_decision(
                &decision_id,
                voter,
                stack_object,
                DecisionChoice::OptionSelection {
                    decision_id: decision_id.clone(),
                    options: options.clone(),
                    prompt: format!("Vote for {}.", options.join(" or ")),
                },
                options.iter().map(|option| vec![option.clone()]).collect(),
                decisions,
                provider,
            )?;
            let chosen = decisions
                .get(&decision_id)
                .and_then(Value::as_array)
                .and_then(|selected| selected.first())
                .and_then(Value::as_str)
                .filter(|chosen| options.iter().any(|option| option == chosen))
                .ok_or_else(|| EngineError::new("a vote must choose one of its options"))?
                .to_string();
            // An open vote is public as it is cast; a secret one only once
            // every vote is cast (CR 701.38d).
            if !secret {
                self.record_vote(stack_object, voter, &chosen);
            }
            cast.push((voter.clone(), chosen));
        }
        if secret {
            for (voter, chosen) in &cast {
                self.record_vote(stack_object, voter, chosen);
            }
        }
        bindings.insert(options_key(&bind), RuntimeBinding::Objects(options.clone()));
        for option in &options {
            let votes = cast.iter().filter(|(_, chosen)| chosen == option).count() as i32;
            bindings.insert(option_key(&bind, option), RuntimeBinding::Integer(votes));
        }
        Ok(())
    }

    fn record_vote(&mut self, stack_object: &StackObject, voter: &str, option: &str) {
        self.record_event(
            "voteCast",
            Some(voter.to_string()),
            None,
            json!({ "stackId": stack_object.id, "option": option }),
        );
    }
}
