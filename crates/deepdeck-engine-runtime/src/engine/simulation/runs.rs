use super::super::*;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TracedGameRun {
    pub seed: u64,
    pub status: GameStatus,
    pub outcome: Option<GameOutcome>,
    pub decisions: Vec<ClientDecisionTrace>,
    pub events: Vec<SharedGameEvent>,
    pub final_state: GameState,
    pub findings: Vec<SimulationAuditFinding>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RandomSimulationRequest {
    pub setup: GameSetup,
    pub games: usize,
    pub seed: u64,
    pub max_turns: u32,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameRunSummary {
    pub seed: u64,
    pub turns: u32,
    pub status: GameStatus,
    pub outcome: Option<GameOutcome>,
    pub event_count: usize,
    pub event_counts: BTreeMap<String, usize>,
    pub unsupported_rule_count: usize,
    pub audit_finding_count: usize,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RandomSimulationSummary {
    pub requested_games: usize,
    pub completed_games: usize,
    pub stalled_games: usize,
    pub life_total_games: usize,
    pub empty_library_games: usize,
    pub simultaneous_games: usize,
    pub audit_finding_count: usize,
    pub games: Vec<GameRunSummary>,
}
