//! Running seeded random games and auditing their final state and events.

use super::super::*;

pub fn simulate_random_games(
    request: RandomSimulationRequest,
) -> Result<RandomSimulationSummary, EngineError> {
    if request.games == 0 {
        return Err(EngineError::new("simulation game count must be positive"));
    }
    if request.max_turns == 0 {
        return Err(EngineError::new("simulation turn limit must be positive"));
    }
    let mut games = Vec::with_capacity(request.games);
    for game_index in 0..request.games {
        let game_seed = request
            .seed
            .wrapping_add((game_index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut engine = GameEngine::new(request.setup.clone(), game_seed)?;
        let mut clients = RandomClientPool::seeded(game_seed ^ 0xD1B5_4A32_D192_ED03);
        let status = engine.run(&mut clients, request.max_turns)?;
        let engine_findings = audit_game_state_and_events(&engine.state);
        let event_counts = engine
            .state
            .events
            .iter()
            .fold(BTreeMap::new(), |mut counts, event| {
                *counts.entry(event.kind.clone()).or_default() += 1;
                counts
            });
        games.push(GameRunSummary {
            seed: game_seed,
            turns: engine.state.turn_number,
            status,
            outcome: engine.state.outcome.clone(),
            event_count: engine.state.events.len(),
            event_counts,
            unsupported_rule_count: engine.state.unsupported_rules.len(),
            audit_finding_count: clients.findings.len() + engine_findings.len(),
        });
    }

    let completed_games = games
        .iter()
        .filter(|game| game.status == GameStatus::Completed)
        .count();
    let stalled_games = games
        .iter()
        .filter(|game| game.status == GameStatus::TurnLimitReached)
        .count();
    let life_total_games = games
        .iter()
        .filter(|game| {
            game.outcome
                .as_ref()
                .is_some_and(|outcome| outcome.reason == GameEndReason::LifeTotal)
        })
        .count();
    let empty_library_games = games
        .iter()
        .filter(|game| {
            game.outcome
                .as_ref()
                .is_some_and(|outcome| outcome.reason == GameEndReason::DrawFromEmptyLibrary)
        })
        .count();
    let simultaneous_games = games
        .iter()
        .filter(|game| {
            game.outcome
                .as_ref()
                .is_some_and(|outcome| outcome.reason == GameEndReason::Simultaneous)
        })
        .count();
    let audit_finding_count = games.iter().map(|game| game.audit_finding_count).sum();

    Ok(RandomSimulationSummary {
        requested_games: request.games,
        completed_games,
        stalled_games,
        life_total_games,
        empty_library_games,
        simultaneous_games,
        audit_finding_count,
        games,
    })
}

fn simulation_finding(
    code: &str,
    severity: &str,
    message: impl Into<String>,
) -> SimulationAuditFinding {
    SimulationAuditFinding {
        code: code.to_string(),
        severity: severity.to_string(),
        message: message.into(),
        decision_sequence: None,
    }
}

fn audit_game_state_and_events(state: &GameState) -> Vec<SimulationAuditFinding> {
    let mut findings = Vec::new();
    let mut pending_stack = Vec::<String>::new();
    let mut resolving_stack = BTreeSet::<String>::new();

    for (index, event) in state.events.iter().enumerate() {
        if event.sequence != index + 1 {
            findings.push(simulation_finding(
                "non_contiguous_event_sequence",
                "error",
                format!(
                    "event at index {index} has sequence {}, expected {}",
                    event.sequence,
                    index + 1
                ),
            ));
        }

        let stack_id = event.detail["stackId"].as_str().map(ToOwned::to_owned);
        match event.kind.as_str() {
            "spellCast"
            | "activatedAbilityPutOnStack"
            | "cardCycled"
            | "cardTypecycled"
            | "equipAbilityPutOnStack"
            | "reflexiveTriggeredAbilityPutOnStack"
            | "stackObjectCopied"
            | "triggeredAbilityCopied"
            | "triggeredAbilityPutOnStack" => {
                let Some(stack_id) = stack_id else {
                    findings.push(simulation_finding(
                        "stack_event_missing_id",
                        "error",
                        format!("{} event {} has no stackId", event.kind, event.sequence),
                    ));
                    continue;
                };
                if pending_stack.contains(&stack_id) || resolving_stack.contains(&stack_id) {
                    findings.push(simulation_finding(
                        "duplicate_stack_object_id",
                        "error",
                        format!("stack object {stack_id} was added more than once"),
                    ));
                }
                pending_stack.push(stack_id);
            }
            "stackObjectStartedResolving" => {
                let Some(stack_id) = stack_id else {
                    findings.push(simulation_finding(
                        "stack_event_missing_id",
                        "error",
                        format!("resolution event {} has no stackId", event.sequence),
                    ));
                    continue;
                };
                if pending_stack.last() != Some(&stack_id) {
                    findings.push(simulation_finding(
                        "non_lifo_stack_resolution",
                        "error",
                        format!(
                            "stack object {stack_id} started resolving while top was {:?}",
                            pending_stack.last()
                        ),
                    ));
                }
                if let Some(position) = pending_stack.iter().position(|id| id == &stack_id) {
                    pending_stack.remove(position);
                    resolving_stack.insert(stack_id);
                } else {
                    findings.push(simulation_finding(
                        "unknown_stack_resolution",
                        "error",
                        format!("stack object {stack_id} started resolving without a put event"),
                    ));
                }
            }
            "spellCountered" | "spellReturned" | "stackObjectCeasedOnPlayerExit" => {
                let Some(stack_id) = stack_id else {
                    findings.push(simulation_finding(
                        "stack_event_missing_id",
                        "error",
                        format!("{} event {} has no stackId", event.kind, event.sequence),
                    ));
                    continue;
                };
                if let Some(position) = pending_stack.iter().position(|id| id == &stack_id) {
                    pending_stack.remove(position);
                } else {
                    findings.push(simulation_finding(
                        "unknown_stack_removal",
                        "error",
                        format!("stack object {stack_id} left the stack without a put event"),
                    ));
                }
            }
            "spellResolved"
            | "permanentResolved"
            | "spellFizzled"
            | "abilityFizzled"
            | "activatedAbilityResolved"
            | "triggeredAbilityResolved" => {
                let Some(stack_id) = stack_id else {
                    findings.push(simulation_finding(
                        "stack_event_missing_id",
                        "error",
                        format!("{} event {} has no stackId", event.kind, event.sequence),
                    ));
                    continue;
                };
                if !resolving_stack.remove(&stack_id) {
                    findings.push(simulation_finding(
                        "stack_terminal_without_resolution",
                        "error",
                        format!("stack object {stack_id} terminated without starting resolution"),
                    ));
                }
            }
            _ => {}
        }
    }

    if !resolving_stack.is_empty() {
        findings.push(simulation_finding(
            "unfinished_stack_resolution",
            "error",
            format!(
                "stack objects still resolving after the run: {}",
                resolving_stack.into_iter().collect::<Vec<_>>().join(", ")
            ),
        ));
    }
    let final_stack = state
        .stack
        .iter()
        .map(|object| object.id.clone())
        .collect::<Vec<_>>();
    if pending_stack != final_stack {
        findings.push(simulation_finding(
            "stack_event_state_mismatch",
            "error",
            format!(
                "event-derived stack {:?} differs from final stack {:?}",
                pending_stack, final_stack
            ),
        ));
    }
    for instance_id in duplicate_zone_object_ids(state) {
        findings.push(simulation_finding(
            "duplicate_zone_object",
            "error",
            format!("card instance {instance_id} appears in more than one zone"),
        ));
    }
    for player in &state.players {
        for (zone_name, zone) in [
            ("library", &player.library),
            ("hand", &player.hand),
            ("graveyard", &player.graveyard),
            ("exile", &player.exile),
            ("sideboard", &player.sideboard),
            ("commandZone", &player.command_zone),
        ] {
            for token in zone.iter().filter(|card| card.definition.is_token) {
                findings.push(simulation_finding(
                    "token_outside_battlefield",
                    "error",
                    format!(
                        "token {} remains in {} for {}",
                        token.instance_id, zone_name, player.id
                    ),
                ));
            }
            for copy in zone.iter().filter(|card| is_spell_copy(card)) {
                findings.push(simulation_finding(
                    "spell_copy_outside_stack",
                    "error",
                    format!(
                        "spell copy {} remains in {} for {}",
                        copy.instance_id, zone_name, player.id
                    ),
                ));
            }
        }
    }

    match &state.outcome {
        None if state.status == GameStatus::Completed => findings.push(simulation_finding(
            "completed_game_without_outcome",
            "error",
            "completed game has no terminal outcome",
        )),
        Some(outcome) => {
            let marked_losers = state
                .players
                .iter()
                .filter(|player| player.has_lost)
                .map(|player| player.id.clone())
                .collect::<BTreeSet<_>>();
            let outcome_losers = outcome.losers.iter().cloned().collect::<BTreeSet<_>>();
            if marked_losers != outcome_losers {
                findings.push(simulation_finding(
                    "outcome_loser_mismatch",
                    "error",
                    format!(
                        "outcome losers {:?} differ from eliminated players {:?}",
                        outcome_losers, marked_losers
                    ),
                ));
            }
            if let Some(winner) = &outcome.winner
                && state
                    .players
                    .iter()
                    .find(|player| player.id == *winner)
                    .is_none_or(|player| player.has_lost)
            {
                findings.push(simulation_finding(
                    "invalid_outcome_winner",
                    "error",
                    format!("outcome winner {winner} is absent or eliminated"),
                ));
            }
        }
        None => {}
    }
    if state.outcome.is_some() && !state.stack.is_empty() {
        findings.push(simulation_finding(
            "terminal_game_with_stack",
            "warning",
            "terminal game retains unresolved stack objects",
        ));
    }

    findings
}

pub fn simulate_traced_random_game(
    setup: GameSetup,
    seed: u64,
    max_turns: u32,
) -> Result<TracedGameRun, EngineError> {
    if max_turns == 0 {
        return Err(EngineError::new("simulation turn limit must be positive"));
    }
    let mut engine = GameEngine::new(setup, seed)?;
    let mut clients = RandomClientPool::seeded(seed ^ 0xD1B5_4A32_D192_ED03);
    let status = engine.run(&mut clients, max_turns)?;
    let mut findings = clients.findings;
    findings.extend(audit_game_state_and_events(&engine.state));

    Ok(TracedGameRun {
        seed,
        status,
        outcome: engine.state.outcome.clone(),
        decisions: clients.decisions,
        events: engine.state.events.clone(),
        final_state: engine.state,
        findings,
    })
}
