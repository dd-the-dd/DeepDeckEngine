//! Player choice procedures: voting (CR 701.38), pile choices (CR 700.3) and
//! villainous choices.
//!
//! Piles (`piles.rs`) and villainous choices (`villainous.rs`) are their own
//! primitives over the engine's ordinary decisions; see their modules.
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

mod piles;
mod villainous;

const VOTE_KEYS: &[&str] = &[
    "kind",
    "voters",
    "options",
    "domain",
    "bind",
    "secret",
    "turnOrder",
];
const DOMAIN_KEYS: &[&str] = &["kind", "candidates", "excludeVoter"];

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
pub(super) fn turn_order_supported(order: &Value) -> bool {
    order
        .as_object()
        .is_some_and(|map| map.len() == 1 && map.contains_key("startingWith"))
        && player_reference_supported(&order["startingWith"])
}

/// What a vote chooses among: exactly one of written `options` (CR 701.38a)
/// or a `domain` of objects or players that exist while the vote resolves
/// (`votes for a nonland permanent you don't control`, `votes for another
/// player`).
fn vote_domain_supported(effect: &Value) -> bool {
    match (effect.get("options"), effect.get("domain")) {
        (Some(_), None) => vote_options(effect).is_some(),
        (None, Some(domain)) => {
            domain
                .as_object()
                .is_some_and(|map| map.keys().all(|key| DOMAIN_KEYS.contains(&key.as_str())))
                && match value_kind(domain) {
                    Some("objects") => {
                        object_expression_supported(&domain["candidates"])
                            && domain.get("excludeVoter").is_none()
                    }
                    Some("players") => {
                        (player_set_reference_supported(&domain["candidates"])
                            || player_complement_reference_supported(&domain["candidates"]))
                            && domain
                                .get("excludeVoter")
                                .is_none_or(|exclude| exclude.as_bool() == Some(true))
                    }
                    _ => false,
                }
        }
        _ => false,
    }
}

/// `Some(...)` for a choice procedure primitive.
pub(super) fn choice_procedure_effect_supported(effect: &Value) -> Option<bool> {
    if let Some(supported) = piles::pile_choice_effect_supported(effect) {
        return Some(supported);
    }
    if let Some(supported) = villainous::villainous_choice_effect_supported(effect) {
        return Some(supported);
    }
    if value_kind(effect) != Some("vote") {
        return None;
    }
    Some(
        effect
            .as_object()
            .is_some_and(|map| map.keys().all(|key| VOTE_KEYS.contains(&key.as_str())))
            && binding_name_supported(&effect["bind"])
            && vote_domain_supported(effect)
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

/// Every vote cast, in cast order (one entry per vote).
fn ballots_key(bind: &str) -> String {
    format!("{bind}:ballots")
}

/// The distinct choices that received at least one vote, in written order.
fn voted_key(bind: &str) -> String {
    format!("{bind}:voted")
}

/// The choices with the most votes or tied for most votes (never empty
/// choices when nobody voted).
fn leaders_key(bind: &str) -> String {
    format!("{bind}:leaders")
}

/// The choice one voter voted for.
fn voter_choice_key(bind: &str, voter: &str) -> String {
    format!("{bind}:voted-by:{voter}")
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
    /// Reorders `players` to proceed in turn order from the player the
    /// `turnOrder` of a procedure names (CR 101.4, 701.38a).
    pub(super) fn order_players_from(
        &self,
        order: &Value,
        players: &mut [String],
        stack_object: &StackObject,
        bindings: &BTreeMap<String, RuntimeBinding>,
    ) -> Result<(), EngineError> {
        let first = self
            .resolve_player(&order["startingWith"], stack_object, bindings)
            .ok_or_else(|| EngineError::new("the first player of a procedure is unresolved"))?;
        let seats = self
            .state
            .players
            .iter()
            .map(|player| player.id.clone())
            .collect::<Vec<_>>();
        order_from_seat(players, &seats, &first);
        Ok(())
    }

    /// Runs a choice procedure primitive. `Ok(false)` for any other effect.
    pub(super) fn execute_choice_procedure_effect(
        &mut self,
        effect: &Value,
        stack_object: &StackObject,
        bindings: &mut BTreeMap<String, RuntimeBinding>,
        decisions: &mut BTreeMap<String, Value>,
        provider: &mut dyn DecisionProvider,
    ) -> Result<bool, EngineError> {
        match value_kind(effect) {
            Some("vote") => {
                self.execute_vote(effect, stack_object, bindings, decisions, provider)?;
            }
            Some("choosePile") => {
                self.execute_choose_pile(effect, stack_object, bindings, decisions, provider)?;
            }
            Some("villainousChoice") => {
                self.execute_villainous_choice(
                    effect,
                    stack_object,
                    bindings,
                    decisions,
                    provider,
                )?;
            }
            _ => return Ok(false),
        }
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
        // The written options, or the objects or players that exist now.
        // The candidates are fixed when the vote begins (CR 608.2c).
        let domain = effect.get("domain");
        let options = match domain {
            None => vote_options(effect)
                .ok_or_else(|| EngineError::new("a vote requires two distinct named options"))?,
            Some(domain) if value_kind(domain) == Some("objects") => self
                .resolve_runtime_object_ids_checked(
                    &domain["candidates"],
                    stack_object,
                    bindings,
                    decisions,
                )?,
            Some(domain) => {
                self.player_iteration_ids(&domain["candidates"], stack_object, bindings)?
            }
        };
        let exclude_voter =
            domain.is_some_and(|domain| domain["excludeVoter"].as_bool() == Some(true));
        let secret = effect["secret"].as_bool() == Some(true);
        let mut voters = self.player_iteration_ids(&effect["voters"], stack_object, bindings)?;
        if let Some(order) = effect.get("turnOrder") {
            self.order_players_from(order, &mut voters, stack_object, bindings)?;
        }
        let mut cast = Vec::with_capacity(voters.len());
        for voter in &voters {
            // `votes for another player`: never the voter itself.
            let voter_options = options
                .iter()
                .filter(|option| !(exclude_voter && option.as_str() == voter.as_str()))
                .cloned()
                .collect::<Vec<_>>();
            if voter_options.is_empty() {
                continue;
            }
            let decision_id = format!("{bind}:voter:{voter}");
            let prompt = if domain.is_some() {
                "Vote for one of the candidates.".to_string()
            } else {
                format!("Vote for {}.", options.join(" or "))
            };
            self.make_resolution_decision(
                &decision_id,
                voter,
                stack_object,
                DecisionChoice::OptionSelection {
                    decision_id: decision_id.clone(),
                    options: voter_options.clone(),
                    prompt,
                },
                voter_options
                    .iter()
                    .map(|option| vec![option.clone()])
                    .collect(),
                decisions,
                provider,
            )?;
            let chosen = decisions
                .get(&decision_id)
                .and_then(Value::as_array)
                .and_then(|selected| selected.first())
                .and_then(Value::as_str)
                .filter(|chosen| voter_options.iter().any(|option| option == chosen))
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
        let tally = options
            .iter()
            .map(|option| {
                let votes = cast.iter().filter(|(_, chosen)| chosen == option).count() as i32;
                bindings.insert(option_key(&bind, option), RuntimeBinding::Integer(votes));
                (option.clone(), votes)
            })
            .collect::<Vec<_>>();
        // The ballots in cast order, the distinct choices that received a
        // vote, and the choices with the most votes or tied for most votes
        // (`exile each permanent with the most votes or tied for most
        // votes`): ordinary object collections for any consumer.
        let ballots = cast
            .iter()
            .map(|(_, chosen)| chosen.clone())
            .collect::<Vec<_>>();
        let voted = tally
            .iter()
            .filter(|(_, votes)| *votes > 0)
            .map(|(option, _)| option.clone())
            .collect::<Vec<_>>();
        let most = tally.iter().map(|(_, votes)| *votes).max().unwrap_or(0);
        let leaders = tally
            .iter()
            .filter(|(_, votes)| *votes == most && most > 0)
            .map(|(option, _)| option.clone())
            .collect::<Vec<_>>();
        bindings.insert(ballots_key(&bind), RuntimeBinding::Objects(ballots));
        bindings.insert(voted_key(&bind), RuntimeBinding::Objects(voted));
        bindings.insert(leaders_key(&bind), RuntimeBinding::Objects(leaders));
        for (voter, chosen) in &cast {
            bindings.insert(
                voter_choice_key(&bind, voter),
                RuntimeBinding::Objects(vec![chosen.clone()]),
            );
        }
        self.record_event(
            "playersFinishedVoting",
            None,
            Some(stack_object.card.instance_id.clone()),
            json!({
                "stackId": stack_object.id,
                "votes": cast
                    .iter()
                    .map(|(voter, chosen)| json!({ "voter": voter, "choice": chosen }))
                    .collect::<Vec<_>>(),
            }),
        );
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
