//! Lowering of the player choice procedures (`automata/choice_procedure.rs`)
//! into the engine's `choice_procedures` contract:
//!
//! ```text
//! vote      {"kind":"vote", "voters":PLAYERS, "options":[OPTION...],
//!            "bind":BIND, "secret"?:true, "turnOrder"?:{"startingWith":PLAYER}}
//! readers   {"kind":"voteTally", "binding":BIND, "option":OPTION}
//!           {"kind":"greatestOtherVoteTally", "binding":BIND, "option":OPTION}
//!           {"kind":"leadingVoteOptionCount", "binding":BIND}
//! ```
//!
//! Each reader names the vote's definite binding; card composition refuses a
//! reader without an earlier vote of the same program, or naming an option
//! that vote does not offer (`validate_vote_tally_readers`).
use super::super::*;
use crate::oracle::model::{ParsedOracleAbility, ParserDiagnostic};

/// `each player [secretly] votes for OPTION or OPTION` (CR 701.38a): the
/// population votes in turn order from the active player unless a
/// turn-order frame names the first voter (`apply_turn_order`).
pub(in crate::oracle::canonical) fn lower_vote(vote: &VoteNode, voters: Value) -> Value {
    let mut effect = json!({
        "kind": "vote",
        "voters": voters,
        "options": vote.options,
        "bind": VOTE_BINDING,
    });
    if vote.secret {
        effect["secret"] = json!(true);
    }
    effect
}

/// One quantity of the program's vote tally.
pub(in crate::oracle::canonical) fn lower_vote_quantity(quantity: &VoteQuantity) -> Value {
    match quantity {
        VoteQuantity::OptionVotes(option) => json!({
            "kind": "voteTally", "binding": VOTE_BINDING, "option": option,
        }),
        VoteQuantity::GreatestOtherOptionVotes(option) => json!({
            "kind": "greatestOtherVoteTally", "binding": VOTE_BINDING, "option": option,
        }),
        VoteQuantity::OptionsWithMostVotes => json!({
            "kind": "leadingVoteOptionCount", "binding": VOTE_BINDING,
        }),
    }
}

/// `Starting with you, SENTENCE.` (CR 101.4, 701.38a): the program opens
/// with exactly one population procedure, a vote or a player loop, which
/// proceeds in turn order from that player. Any other program is refused
/// rather than reordered.
pub(in crate::oracle::canonical) fn apply_turn_order(
    effects: &mut [Value],
    start: TurnOrderStart,
) -> Result<(), &'static str> {
    let is_procedure =
        |effect: &Value| effect["kind"] == "vote" || effect["kind"] == "forEachPlayer";
    if effects.iter().filter(|effect| is_procedure(effect)).count() != 1 {
        return Err("exactly one player procedure in a turn-order sentence");
    }
    let Some(procedure) = effects
        .iter_mut()
        .find(|effect| !super::resolution_object_choice::fixes_choice_pool(effect))
        .filter(|effect| is_procedure(effect))
    else {
        return Err("a vote or a player loop opening the turn-order sentence");
    };
    let player = match start {
        TurnOrderStart::Controller => controller(),
    };
    procedure["turnOrder"] = json!({ "startingWith": player });
    Ok(())
}

const VOTE_READER_KINDS: &[&str] = &[
    "voteTally",
    "greatestOtherVoteTally",
    "leadingVoteOptionCount",
];

/// The first reader of `value`, in program order, without an earlier vote
/// of the same binding offering its option. A vote declares its binding
/// and options before any later effect is read.
fn unproduced_vote_reader(value: &Value, votes: &mut Vec<(String, Vec<String>)>) -> Option<String> {
    match value {
        Value::Object(map) => {
            let kind = map.get("kind").and_then(Value::as_str);
            if kind == Some("vote")
                && let Some(bind) = map.get("bind").and_then(Value::as_str)
            {
                let options = map
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|options| {
                        options
                            .iter()
                            .filter_map(Value::as_str)
                            .map(ToOwned::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                votes.push((bind.to_string(), options));
            }
            if kind.is_some_and(|kind| VOTE_READER_KINDS.contains(&kind)) {
                let binding = map.get("binding").and_then(Value::as_str).unwrap_or("");
                let option = map.get("option").and_then(Value::as_str);
                let produced = votes.iter().rev().find(|(bind, _)| bind == binding);
                let offered = produced.is_some_and(|(_, options)| {
                    option.is_none_or(|option| options.iter().any(|offered| offered == option))
                });
                if !offered {
                    return Some(match option {
                        Some(option) => format!("{binding} ({option})"),
                        None => binding.to_string(),
                    });
                }
            }
            map.values()
                .find_map(|child| unproduced_vote_reader(child, votes))
        }
        Value::Array(items) => items
            .iter()
            .find_map(|item| unproduced_vote_reader(item, votes)),
        _ => None,
    }
}

/// `for each death vote`, `If grace gets more votes` (CR 701.38a) read the
/// tally of a vote of the same program. Without that vote, or for an option
/// it does not offer, the reader would count zero votes of a vote that never
/// happened, so the ability fails explicitly instead.
pub(crate) fn validate_vote_tally_readers(abilities: &mut [ParsedOracleAbility]) {
    for ability in abilities.iter_mut() {
        let Some(reader) = ability
            .rule
            .as_ref()
            .and_then(|rule| unproduced_vote_reader(rule, &mut Vec::new()))
        else {
            continue;
        };
        let length = ability.source.text.len();
        ability.status = "unsupported".to_string();
        ability.rule = None;
        ability.diagnostics.push(ParserDiagnostic {
            code: "oracle_card_composition_failure".to_string(),
            message: format!(
                "A reader of the vote `{reader}` has no earlier vote of the same program offering that option (CR 701.38a)."
            ),
            severity: "unsupported".to_string(),
            automaton: Some("vote-tally-composition".to_string()),
            state: Some("composition.vote.producer".to_string()),
            token_index: None,
            span_start: Some(0),
            span_end: Some(length),
            expected: Some(
                "an earlier vote of the same program that offers the option".to_string(),
            ),
            found: None,
            trace: Vec::new(),
            owner: None,
        });
    }
}
