use crate::engine::{
    ActionSelection, CardDefinition, DecisionChoice, DecisionProvider, EngineDecisionRequest,
    EngineError, GameState, PriorityProposal, PriorityProposalRequest, decision_number_bounds,
    stated_card_name, validate_decision_card_instance_ids,
};
use crate::history_queue::HistoryStream;
use crate::observation_delta::merge_patch;
use deepdeck_card_catalog::{CatalogCardIdentity, ordinary_card_identity};
use deepdeck_card_compiler::compile_named_card_definition;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::env;
use std::net::TcpStream;
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tungstenite::http::StatusCode;
use tungstenite::{Message, WebSocket, accept_hdr};

/// Socket read timeout while an agent is idle between games.
const AGENT_SOCKET_IDLE_POLL: Duration = Duration::from_millis(100);
/// Socket read timeout while requests and replies are flowing.
const AGENT_SOCKET_ACTIVE_POLL: Duration = Duration::from_millis(1);
/// How long after the last message the connection keeps polling quickly.
const AGENT_SOCKET_ACTIVE_WINDOW: Duration = Duration::from_secs(2);

pub const AGENT_PROTOCOL_VERSION: &str = "mtg-agent/v1";
pub const AGENT_MANIFEST_VERSION: &str = "agent-manifest/v1";
pub const OBSERVATION_SCHEMA_VERSION: &str = "player-observation/v1";

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ObservationStream {
    FullObservationStream,
    DeltaEventStream,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TimeoutCategory {
    Realtime,
    Standard,
    Extended,
    Offline,
    /// Research runs: an agent may search up to twenty minutes per decision.
    Research,
}

impl TimeoutCategory {
    pub fn decision_timeout(self) -> Duration {
        Duration::from_millis(match self {
            Self::Realtime => 500,
            Self::Standard => 5_000,
            Self::Extended => 30_000,
            Self::Offline => 300_000,
            Self::Research => 1_200_000,
        })
    }

    pub fn starting_analysis_timeout(self) -> Duration {
        self.decision_timeout().saturating_mul(5)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum GameSharing {
    Private,
    ResultsOnly,
    PublicReplay,
    ResearchDataset,
    TrainingDataset,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentType {
    DeepLearning,
    ReinforcementLearning,
    AlphaStar,
    RulesEngine,
    Search,
    Hybrid,
    HumanUi,
    #[default]
    Other,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentAuthor {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orcid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRepository {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScientificPublication {
    pub title: String,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub venue: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doi: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arxiv: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub citation: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "selection", rename_all = "kebab-case")]
pub enum DeckSelection {
    All,
    AllowList {
        #[serde(rename = "deckIds")]
        deck_ids: Vec<String>,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCompatibility {
    pub game_modes: Vec<String>,
    pub decks: DeckSelection,
    pub time_controls: Vec<TimeoutCategory>,
    pub observation_streams: Vec<ObservationStream>,
    pub game_sharing: Vec<GameSharing>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCapabilities {
    #[serde(default)]
    pub starting_situation_analysis: bool,
    #[serde(default)]
    pub decision_exploration: bool,
    #[serde(default)]
    pub stateful_memory: bool,
    /// The agent answers priority decisions by proposing (`propose`) instead
    /// of receiving every legal action.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub priority_proposals: bool,
    /// The agent also states whole actions (`submit`): the engine checks them
    /// and never falls back to a list of its actions.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub priority_submissions: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentManifest {
    pub schema_version: String,
    pub agent_id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub agent_type: AgentType,
    pub authors: Vec<AgentAuthor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<AgentRepository>,
    #[serde(default)]
    pub publications: Vec<ScientificPublication>,
    pub compatibility: AgentCompatibility,
    #[serde(default)]
    pub capabilities: AgentCapabilities,
}

impl AgentManifest {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != AGENT_MANIFEST_VERSION {
            return Err("unsupported agent manifest schema".to_string());
        }
        if self.agent_id.trim().is_empty()
            || self.name.trim().is_empty()
            || self.version.trim().is_empty()
        {
            return Err("agentId, name and version are required".to_string());
        }
        if self.authors.is_empty()
            || self
                .authors
                .iter()
                .any(|author| author.name.trim().is_empty())
        {
            return Err("at least one named author is required".to_string());
        }
        if self.compatibility.game_modes.is_empty()
            || self.compatibility.time_controls.is_empty()
            || self.compatibility.observation_streams.is_empty()
            || self.compatibility.game_sharing.is_empty()
        {
            return Err(
                "game modes, time controls, observation streams and sharing modes cannot be empty"
                    .to_string(),
            );
        }
        if matches!(&self.compatibility.decks, DeckSelection::AllowList { deck_ids } if deck_ids.is_empty())
        {
            return Err("an allow-list requires at least one deckId".to_string());
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegisterAgentRequest {
    #[serde(rename = "type")]
    message_type: String,
    protocol_version: String,
    manifest: AgentManifest,
    observation_stream: ObservationStream,
    timeout_category: TimeoutCategory,
    game_sharing: GameSharing,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AgentReply {
    #[serde(rename = "type")]
    message_type: String,
    request_id: String,
    #[serde(default)]
    action_id: Option<String>,
    #[serde(default)]
    number_value: Option<i32>,
    #[serde(default)]
    card_instance_ids: Option<Vec<String>>,
    /// `pass`, `open` or `submit` (both with `cardInstanceId`) or `all`,
    /// answering a decision whose options are deferred.
    #[serde(default)]
    proposal: Option<String>,
    #[serde(default)]
    card_instance_id: Option<String>,
    /// What the agent states about the action it opens or submits: an
    /// `ActionSelection`.
    #[serde(default)]
    choices: Option<Value>,
}

impl AgentReply {
    fn into_priority_proposal(self) -> PriorityProposal {
        let choices = match self.choices.map(serde_json::from_value).transpose() {
            Ok(choices) => choices.map(Box::<ActionSelection>::new),
            Err(_) => return PriorityProposal::Malformed,
        };
        match (
            self.proposal.as_deref(),
            self.card_instance_id,
            self.action_id,
        ) {
            _ if self.message_type != "decisionSubmitted" => PriorityProposal::Malformed,
            (Some("pass"), _, _) => PriorityProposal::Pass,
            (Some("all"), _, _) => PriorityProposal::All,
            (Some("open"), Some(source), _) => match choices {
                Some(choices) => PriorityProposal::Narrow(source, choices),
                None => PriorityProposal::Open(source),
            },
            (Some("submit"), Some(source), _) => {
                PriorityProposal::Submit(source, choices.unwrap_or_default())
            }
            (None, _, Some(action_id)) => PriorityProposal::Choose(action_id),
            _ => PriorityProposal::Malformed,
        }
    }
}

struct AgentConnection {
    manifest: AgentManifest,
    observation_stream: ObservationStream,
    timeout_category: TimeoutCategory,
    game_sharing: GameSharing,
    outgoing: mpsc::Sender<Value>,
    pending: Mutex<HashMap<String, mpsc::Sender<AgentReply>>>,
}

impl AgentConnection {
    /// Whether the agent states its priority actions instead of reading a list.
    fn submits(&self) -> bool {
        let capabilities = &self.manifest.capabilities;
        capabilities.priority_proposals && capabilities.priority_submissions
    }

    fn request(
        &self,
        message: Value,
        request_id: &str,
        timeout: Duration,
    ) -> Result<AgentReply, EngineError> {
        let (sender, receiver) = mpsc::channel();
        self.pending
            .lock()
            .map_err(|_| EngineError::new("agent response registry is poisoned"))?
            .insert(request_id.to_string(), sender);
        if self.outgoing.send(message).is_err() {
            let _ = self
                .pending
                .lock()
                .map(|mut pending| pending.remove(request_id));
            return Err(EngineError::new("agent websocket is disconnected"));
        }
        match receiver.recv_timeout(timeout) {
            Ok(reply) => Ok(reply),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let _ = self
                    .pending
                    .lock()
                    .map(|mut pending| pending.remove(request_id));
                Err(EngineError::new(format!(
                    "agent timed out after {} ms",
                    timeout.as_millis()
                )))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err(EngineError::new("agent websocket response channel closed"))
            }
        }
    }

    fn deliver(&self, reply: AgentReply) {
        if let Ok(mut pending) = self.pending.lock()
            && let Some(sender) = pending.remove(&reply.request_id)
        {
            let _ = sender.send(reply);
        }
    }
}

fn registry() -> &'static Mutex<BTreeMap<String, Arc<AgentConnection>>> {
    static REGISTRY: OnceLock<Mutex<BTreeMap<String, Arc<AgentConnection>>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(BTreeMap::new()))
}

fn unregister_connection(agent_id: &str, connection: &Arc<AgentConnection>) {
    let Ok(mut agents) = registry().lock() else {
        return;
    };
    if agents
        .get(agent_id)
        .is_some_and(|registered| Arc::ptr_eq(registered, connection))
    {
        agents.remove(agent_id);
    }
}

pub fn is_registered_agent_controller(controller_id: &str) -> bool {
    let Some(agent_id) = controller_id.strip_prefix("agent:") else {
        return false;
    };
    registry()
        .lock()
        .is_ok_and(|agents| agents.contains_key(agent_id))
}

pub fn validate_registered_agent_assignment(
    controller_id: &str,
    game_mode: &str,
    deck_id: Option<&str>,
) -> Result<(), String> {
    let connection = registered_connection(controller_id).map_err(|error| error.to_string())?;
    if !connection
        .manifest
        .compatibility
        .game_modes
        .iter()
        .any(|supported| supported.eq_ignore_ascii_case(game_mode))
    {
        return Err(format!("agent does not support game mode {game_mode}"));
    }
    if let (DeckSelection::AllowList { deck_ids }, Some(deck_id)) =
        (&connection.manifest.compatibility.decks, deck_id)
        && !deck_ids.iter().any(|allowed| allowed == deck_id)
    {
        return Err(format!("agent does not support deck {deck_id}"));
    }
    Ok(())
}

pub fn registered_agent_manifests() -> Vec<AgentManifest> {
    registry()
        .lock()
        .map(|agents| {
            agents
                .values()
                .map(|agent| agent.manifest.clone())
                .collect()
        })
        .unwrap_or_default()
}

fn registered_connection(controller_id: &str) -> Result<Arc<AgentConnection>, EngineError> {
    let agent_id = controller_id
        .strip_prefix("agent:")
        .ok_or_else(|| EngineError::new("external agent controller must start with agent:"))?;
    registry()
        .lock()
        .map_err(|_| EngineError::new("agent registry is poisoned"))?
        .get(agent_id)
        .cloned()
        .ok_or_else(|| EngineError::new(format!("agent {agent_id} is not connected")))
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

pub struct WebSocketAgent {
    controller_id: String,
    context_id: String,
    player_id: String,
    known_deck: Vec<CardDefinition>,
    history: Option<HistoryStream>,
    previous_observation: Option<Value>,
    starting_analysis_sent: bool,
    sequence: u64,
    decision_clock: Option<DecisionClock>,
    /// The time the agent used on the rounds of one priority decision, by its
    /// id: they share that decision's deadline.
    proposal_time: Option<(String, Duration)>,
    /// Whether the agent submitted its actions when it was seated: one that
    /// is disconnected still has no list, and passes.
    submitted: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionClockConfig {
    pub initial_time_ms: u64,
    #[serde(default)]
    pub increment_ms: u64,
    #[serde(default)]
    pub delay_ms: u64,
    #[serde(default)]
    pub max_decision_ms: Option<u64>,
    #[serde(default)]
    pub reserve_ms: u64,
}

impl DecisionClockConfig {
    pub fn validate(self) -> Result<(), EngineError> {
        if self.initial_time_ms == 0 {
            return Err(EngineError::new(
                "decision clock initialTimeMs must be positive",
            ));
        }
        if self.max_decision_ms == Some(0) {
            return Err(EngineError::new(
                "decision clock maxDecisionMs must be positive when provided",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct DecisionClockBudget {
    allowed_ms: u64,
    remaining_ms: u64,
    increment_ms: u64,
    delay_ms: u64,
    reserve_ms: u64,
    soft_budget_ms: u64,
}

impl DecisionClockBudget {
    fn payload(self, now_ms: u128) -> Value {
        json!({
            "remainingMs": self.remaining_ms,
            "incrementMs": self.increment_ms,
            "incrementPolicy": "per-turn",
            "delayMs": self.delay_ms,
            "reserveMs": self.reserve_ms,
            "softDeadlineUnixMs": now_ms + u128::from(self.soft_budget_ms),
            "hardDeadlineUnixMs": now_ms + u128::from(self.allowed_ms),
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct DecisionClock {
    config: DecisionClockConfig,
    remaining_time_ms: u64,
    last_increment_turn: Option<u32>,
}

impl DecisionClock {
    fn new(config: DecisionClockConfig) -> Result<Self, EngineError> {
        config.validate()?;
        Ok(Self {
            config,
            remaining_time_ms: config.initial_time_ms,
            last_increment_turn: None,
        })
    }

    fn budget(
        &mut self,
        player_id: &str,
        turn_number: u32,
        category_timeout: Duration,
        already_used: Duration,
    ) -> Result<DecisionClockBudget, EngineError> {
        if self.last_increment_turn != Some(turn_number) {
            if self.last_increment_turn.is_some() {
                self.remaining_time_ms = self
                    .remaining_time_ms
                    .saturating_add(self.config.increment_ms);
            }
            self.last_increment_turn = Some(turn_number);
        }
        if self.remaining_time_ms == 0 {
            return Err(agent_clock_expired(player_id));
        }

        let category_ms = category_timeout.as_millis().min(u128::from(u64::MAX)) as u64;
        let used_ms = already_used.as_millis().min(u128::from(u64::MAX)) as u64;
        let delay_ms = self.config.delay_ms.saturating_sub(used_ms);
        let hard_cap_ms = self
            .config
            .max_decision_ms
            .unwrap_or(category_ms)
            .min(category_ms)
            .saturating_sub(used_ms);
        let allowed_ms = hard_cap_ms
            .min(self.remaining_time_ms.saturating_add(delay_ms))
            .max(1);
        Ok(DecisionClockBudget {
            allowed_ms,
            remaining_ms: self.remaining_time_ms,
            increment_ms: self.config.increment_ms,
            delay_ms,
            reserve_ms: self.config.reserve_ms,
            soft_budget_ms: self
                .remaining_time_ms
                .saturating_sub(self.config.reserve_ms)
                .min(allowed_ms),
        })
    }

    /// Charges `elapsed`, which follows `already_used` on the same decision:
    /// the delay is granted once per decision.
    fn charge(
        &mut self,
        player_id: &str,
        elapsed: Duration,
        already_used: Duration,
    ) -> Result<(), EngineError> {
        let elapsed_ms = elapsed.as_millis().min(u128::from(u64::MAX)) as u64;
        let used_ms = already_used.as_millis().min(u128::from(u64::MAX)) as u64;
        let charged_ms = elapsed_ms.saturating_sub(self.config.delay_ms.saturating_sub(used_ms));
        self.remaining_time_ms = self.remaining_time_ms.saturating_sub(charged_ms);
        if self.remaining_time_ms == 0 {
            return Err(agent_clock_expired(player_id));
        }
        Ok(())
    }
}

fn agent_clock_expired(player_id: &str) -> EngineError {
    EngineError::new(format!("agent clock expired for player {player_id}"))
}

impl WebSocketAgent {
    pub fn new(
        controller_id: impl Into<String>,
        context_id: impl Into<String>,
        player_id: impl Into<String>,
        known_deck: Vec<CardDefinition>,
        history: Option<HistoryStream>,
        decision_clock: Option<DecisionClockConfig>,
    ) -> Result<Self, EngineError> {
        let controller_id = controller_id.into();
        let submitted = registered_connection(&controller_id)?.submits();
        let decision_clock = decision_clock.map(DecisionClock::new).transpose()?;
        Ok(Self {
            controller_id,
            context_id: context_id.into(),
            player_id: player_id.into(),
            known_deck,
            history,
            previous_observation: None,
            starting_analysis_sent: false,
            sequence: 0,
            decision_clock,
            proposal_time: None,
            submitted,
        })
    }

    pub fn proposes_priority_actions(&self) -> bool {
        self.connection()
            .is_ok_and(|connection| connection.manifest.capabilities.priority_proposals)
    }

    pub fn submits_priority_actions(&self) -> bool {
        self.connection()
            .map_or(self.submitted, |connection| connection.submits())
    }

    fn connection(&self) -> Result<Arc<AgentConnection>, EngineError> {
        registered_connection(&self.controller_id)
    }

    /// Tells the agent how its decision was resolved (`decisionResolved`):
    /// the option applied, and why its own answer was replaced when the
    /// Engine fell back to another choice. Best effort: a disconnected agent
    /// is not told.
    pub fn report_resolution(
        &self,
        request_id: &str,
        action_id: Option<&str>,
        fallback_reason: Option<&str>,
    ) {
        if let Ok(connection) = self.connection() {
            let _ = connection.outgoing.send(decision_resolved_message(
                request_id,
                action_id,
                fallback_reason,
            ));
        }
    }

    fn observation_update(&mut self, connection: &AgentConnection, observation: &Value) -> Value {
        self.sequence += 1;
        let update = match (
            connection.observation_stream,
            self.previous_observation.as_ref(),
        ) {
            (ObservationStream::DeltaEventStream, Some(previous)) => json!({
                "kind": "observationDelta",
                "sequence": self.sequence,
                "previousSequence": self.sequence - 1,
                "patch": merge_patch(previous, observation),
            }),
            _ => json!({
                "kind": "fullObservation",
                "sequence": self.sequence,
                "observation": observation,
            }),
        };
        self.previous_observation = Some(observation.clone());
        update
    }

    fn prepare(&mut self, state: &GameState) -> Result<(Arc<AgentConnection>, Value), EngineError> {
        let connection = self.connection()?;
        let observation = serde_json::to_value(state).map_err(|error| {
            EngineError::new(format!("could not serialize player observation: {error}"))
        })?;
        if !self.starting_analysis_sent {
            self.starting_analysis_sent = true;
            let timeout = connection.timeout_category.starting_analysis_timeout();
            let request_id = format!("{}:starting", self.context_id);
            let started = Instant::now();
            let result = connection.request(
                json!({
                    "type": "startingSituationRequested",
                    "schemaVersion": AGENT_PROTOCOL_VERSION,
                    "requestId": request_id,
                    "contextId": self.context_id,
                    "deadlineUnixMs": now_millis() + timeout.as_millis(),
                    "targetDurationMs": connection.timeout_category.decision_timeout().as_millis(),
                    "analysisDurationMs": timeout.as_millis(),
                    "observation": observation,
                    "knownDeck": self.known_deck,
                }),
                &request_id,
                timeout,
            );
            if let Some(history) = &self.history {
                history.publish_player_event(
                    "agent.setup.completed",
                    &self.player_id,
                    json!({
                        "responseTimeMs": started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64,
                        "succeeded": result.is_ok(),
                    }),
                );
            }
        }
        Ok((connection, observation))
    }

    fn decide(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<AgentReply, EngineError> {
        let agent_request = request.agent_facing();
        if agent_request.options.is_empty() {
            return Err(EngineError::new(format!(
                "decision {} contains only UI actions",
                request.id
            )));
        }
        let (connection, observation) = self.prepare(state)?;
        let update = self.observation_update(&connection, &observation);
        let mut decision = serde_json::to_value(&agent_request)
            .map_err(|error| EngineError::new(format!("could not serialize decision: {error}")))?;
        if matches!(
            request.choice,
            Some(DecisionChoice::CardNameSelection { .. })
        ) {
            decision["statedCardNames"] = Value::Bool(true);
        }
        let already_used = self.proposal_time_of(&request.id);
        self.exchange(
            &connection,
            state.turn_number,
            &request.id,
            decision,
            update,
            already_used,
        )
        .0
    }

    fn proposal_time_of(&self, decision_id: &str) -> Duration {
        self.proposal_time
            .as_ref()
            .filter(|(id, _)| id == decision_id)
            .map_or(Duration::ZERO, |(_, used)| *used)
    }

    /// Asks one round of a priority decision whose options are deferred. The
    /// first round carries `observation`; the game does not change between
    /// rounds, so the next ones refer to it.
    pub fn propose(
        &mut self,
        observation: Option<&GameState>,
        turn_number: u32,
        request: &PriorityProposalRequest<'_>,
    ) -> Result<PriorityProposal, EngineError> {
        let (connection, update) = match observation {
            Some(state) => {
                self.proposal_time = None;
                let (connection, observation) = self.prepare(state)?;
                let update = self.observation_update(&connection, &observation);
                (connection, update)
            }
            None => (
                self.connection()?,
                json!({"kind": "observationUnchanged", "sequence": self.sequence}),
            ),
        };
        let decision = &request.decision.id;
        let already_used = self.proposal_time_of(decision);
        let (reply, elapsed) = self.exchange(
            &connection,
            turn_number,
            &proposal_request_id(decision, request.round),
            deferred_decision(request)?,
            update,
            already_used,
        );
        self.proposal_time = Some((decision.clone(), already_used + elapsed));
        reply.map(AgentReply::into_priority_proposal)
    }

    /// Sends one `decisionRequested` and waits for its reply, within what
    /// `already_used` leaves of the decision's time.
    fn exchange(
        &mut self,
        connection: &AgentConnection,
        turn_number: u32,
        request_id: &str,
        decision: Value,
        update: Value,
        already_used: Duration,
    ) -> (Result<AgentReply, EngineError>, Duration) {
        let category_timeout = connection.timeout_category.decision_timeout();
        let clock_budget = match self
            .decision_clock
            .as_mut()
            .map(|clock| clock.budget(&self.player_id, turn_number, category_timeout, already_used))
            .transpose()
        {
            Ok(budget) => budget,
            Err(error) => return (Err(error), Duration::ZERO),
        };
        let timeout = clock_budget
            .map(|budget| Duration::from_millis(budget.allowed_ms))
            .unwrap_or(category_timeout.saturating_sub(already_used));
        let request_time_ms = now_millis();
        let clock_payload = clock_budget.map(|budget| budget.payload(request_time_ms));
        let started = Instant::now();
        let result = connection.request(
            json!({
                "type": "decisionRequested",
                "schemaVersion": AGENT_PROTOCOL_VERSION,
                "observationSchemaVersion": OBSERVATION_SCHEMA_VERSION,
                "requestId": request_id,
                "contextId": self.context_id,
                "playerId": self.player_id,
                "deadlineUnixMs": request_time_ms + timeout.as_millis(),
                "clock": clock_payload,
                "observationUpdate": update,
                "decision": decision,
            }),
            request_id,
            timeout,
        );
        let elapsed = started.elapsed();
        if let Some(clock) = self.decision_clock.as_mut()
            && let Err(error) = clock.charge(&self.player_id, elapsed, already_used)
        {
            return (Err(error), elapsed);
        }
        (result, elapsed)
    }
}

/// Each round is its own request, so that a late reply to one round never
/// answers the next.
fn proposal_request_id(decision_id: &str, round: usize) -> String {
    if round == 0 {
        decision_id.to_string()
    } else {
        format!("{decision_id}#{round}")
    }
}

/// The `decision` of a priority request whose options are deferred.
fn deferred_decision(request: &PriorityProposalRequest<'_>) -> Result<Value, EngineError> {
    let mut decision = serde_json::to_value(request.decision.agent_facing())
        .map_err(|error| EngineError::new(format!("could not serialize decision: {error}")))?;
    decision["optionsDeferred"] = Value::Bool(true);
    if let Some(source) = request.opened_card_instance_id {
        decision["openedCardInstanceId"] = json!(source);
    }
    if let Some(refusal) = request.refusal {
        decision["refusal"] = json!(refusal.name());
    }
    Ok(decision)
}

impl DecisionProvider for WebSocketAgent {
    fn choose(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<usize, EngineError> {
        let reply = self.decide(state, request)?;
        if reply.message_type != "decisionSubmitted" {
            return Err(EngineError::new(
                "agent returned an unexpected response type",
            ));
        }
        let action_id = reply
            .action_id
            .ok_or_else(|| EngineError::new("agent omitted actionId"))?;
        request
            .options
            .iter()
            .position(|action| action.id == action_id)
            .ok_or_else(|| EngineError::new(format!("agent returned illegal action {action_id}")))
    }

    fn choose_number(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<i32, EngineError> {
        let reply = self.decide(state, request)?;
        let selected = reply
            .number_value
            .ok_or_else(|| EngineError::new("agent omitted numberValue"))?;
        let (minimum, maximum) = decision_number_bounds(request)
            .ok_or_else(|| EngineError::new("decision is not numeric"))?;
        if !(minimum..=maximum).contains(&selected) {
            return Err(EngineError::new(format!(
                "agent number {selected} is outside {minimum}..={maximum}"
            )));
        }
        Ok(selected)
    }

    fn choose_card_instance_ids(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<Vec<String>, EngineError> {
        let reply = self.decide(state, request)?;
        if reply.message_type != "decisionSubmitted" {
            return Err(EngineError::new(
                "agent returned an unexpected response type",
            ));
        }
        agent_card_selection(request, reply)
    }

    fn choose_card_name(
        &mut self,
        state: &GameState,
        request: &EngineDecisionRequest,
    ) -> Result<String, EngineError> {
        let reply = self.decide(state, request)?;
        if reply.message_type != "decisionSubmitted" {
            return Err(EngineError::new(
                "agent returned an unexpected response type",
            ));
        }
        agent_card_name(request, reply)
    }
}

/// The `decisionResolved` message: the decision, the option applied (none
/// for a number or a card selection), and the reason the agent's answer was
/// replaced, if it was.
fn decision_resolved_message(
    request_id: &str,
    action_id: Option<&str>,
    fallback_reason: Option<&str>,
) -> Value {
    json!({
        "type": "decisionResolved",
        "requestId": request_id,
        "actionId": action_id,
        "fallbackReason": fallback_reason,
    })
}

/// What an agent's `actionId` starts with when it states a card name that
/// may not be among the options (`cardName:Lightning Bolt`), answering a
/// decision sent with `statedCardNames`.
const STATED_CARD_NAME: &str = "cardName:";

/// The card name an agent's reply answers a card-name decision with: the one
/// it states, checked like a human player's, or the one of the option its
/// `actionId` names.
fn agent_card_name(
    request: &EngineDecisionRequest,
    reply: AgentReply,
) -> Result<String, EngineError> {
    let action_id = reply
        .action_id
        .ok_or_else(|| EngineError::new("agent omitted actionId"))?;
    if let Some(stated) = action_id.strip_prefix(STATED_CARD_NAME) {
        return stated_card_name(request, stated, catalog_card);
    }
    let Some(DecisionChoice::CardNameSelection { decision_id, .. }) = request.choice.as_ref()
    else {
        return Err(EngineError::new("decision is not a card-name selection"));
    };
    request
        .options
        .iter()
        .find(|action| action.id == action_id)
        .and_then(|action| action.decisions.get(decision_id))
        .and_then(|names| names.get(0))
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .ok_or_else(|| EngineError::new(format!("agent returned illegal action {action_id}")))
}

/// The card the catalog has under this name; an error without a catalog of
/// ordinary cards.
pub(crate) fn catalog_card(name: &str) -> Result<Option<CardDefinition>, String> {
    match ordinary_card_identity(name) {
        CatalogCardIdentity::Known => compile_named_card_definition(name),
        CatalogCardIdentity::Unknown => Ok(None),
        CatalogCardIdentity::Unavailable => Err("no catalog of ordinary cards".to_string()),
    }
}

/// The cards an agent's reply selects for a card selection or ordering:
/// its `cardInstanceIds`, or else the cards of the offered option its
/// `actionId` names, as for any other decision. An option the decision does
/// not offer, or a reply naming neither, is rejected instead of being read
/// as some default selection.
fn agent_card_selection(
    request: &EngineDecisionRequest,
    reply: AgentReply,
) -> Result<Vec<String>, EngineError> {
    let selected = match (reply.card_instance_ids, reply.action_id) {
        (Some(selected), _) => selected,
        (None, Some(action_id)) => {
            let decision_id = match request.choice.as_ref() {
                Some(DecisionChoice::CardSelection { decision_id, .. })
                | Some(DecisionChoice::CardOrder { decision_id, .. }) => decision_id,
                _ => {
                    return Err(EngineError::new(format!(
                        "decision {} is not a card selection",
                        request.id
                    )));
                }
            };
            let action = request
                .options
                .iter()
                .find(|action| action.id == action_id)
                .ok_or_else(|| {
                    EngineError::new(format!(
                        "agent answered card selection {} with {action_id}, which is neither \
                         one of its options nor a cardInstanceIds list",
                        request.id
                    ))
                })?;
            action
                .decisions
                .get(decision_id)
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    EngineError::new(format!(
                        "option {action_id} of {} carries no card selection",
                        request.id
                    ))
                })?
                .iter()
                .map(|card| {
                    card.as_str().map(ToOwned::to_owned).ok_or_else(|| {
                        EngineError::new(format!(
                            "option {action_id} of {} has a non-string card",
                            request.id
                        ))
                    })
                })
                .collect::<Result<Vec<_>, _>>()?
        }
        (None, None) => {
            return Err(EngineError::new(format!(
                "agent answered card selection {} with neither cardInstanceIds nor actionId",
                request.id
            )));
        }
    };
    validate_decision_card_instance_ids(request, &selected)?;
    Ok(selected)
}

fn write_json(socket: &mut WebSocket<TcpStream>, value: &Value) -> Result<(), String> {
    socket
        .send(Message::Text(value.to_string().into()))
        .map_err(|error| error.to_string())
}

fn secrets_match(expected: &[u8], actual: &[u8]) -> bool {
    if expected.len() != actual.len() {
        return false;
    }
    expected
        .iter()
        .zip(actual)
        .fold(0_u8, |difference, (left, right)| {
            difference | (left ^ right)
        })
        == 0
}

fn handle_agent_websocket_with_key(
    stream: TcpStream,
    expected_api_key: Option<&str>,
) -> Result<(), String> {
    let expected_api_key = expected_api_key.map(str::as_bytes).map(Vec::from);
    let mut socket = accept_hdr(
        stream,
        move |request: &Request, response: Response| -> Result<Response, ErrorResponse> {
            let authenticated = expected_api_key.as_deref().is_none_or(|expected| {
                request
                    .headers()
                    .get("x-mtg-api-key")
                    .is_some_and(|actual| secrets_match(expected, actual.as_bytes()))
            });
            if authenticated {
                Ok(response)
            } else {
                let mut error = ErrorResponse::new(Some("unauthorized agent connection".into()));
                *error.status_mut() = StatusCode::UNAUTHORIZED;
                Err(error)
            }
        },
    )
    .map_err(|error| error.to_string())?;
    let message = socket.read().map_err(|error| error.to_string())?;
    let text = message.into_text().map_err(|error| error.to_string())?;
    let register: RegisterAgentRequest = serde_json::from_str(&text)
        .map_err(|error| format!("invalid agent registration: {error}"))?;
    if register.message_type != "registerAgent"
        || register.protocol_version != AGENT_PROTOCOL_VERSION
    {
        return Err("first websocket message must register mtg-agent/v1".to_string());
    }
    register.manifest.validate()?;
    if !register
        .manifest
        .compatibility
        .observation_streams
        .contains(&register.observation_stream)
        || !register
            .manifest
            .compatibility
            .time_controls
            .contains(&register.timeout_category)
        || !register
            .manifest
            .compatibility
            .game_sharing
            .contains(&register.game_sharing)
    {
        return Err("registration choices are not declared by the manifest".to_string());
    }
    let agent_id = register.manifest.agent_id.clone();
    let (outgoing, incoming) = mpsc::channel();
    let connection = Arc::new(AgentConnection {
        manifest: register.manifest,
        observation_stream: register.observation_stream,
        timeout_category: register.timeout_category,
        game_sharing: register.game_sharing,
        outgoing,
        pending: Mutex::new(HashMap::new()),
    });
    let mut read_timeout = AGENT_SOCKET_IDLE_POLL;
    socket
        .get_mut()
        .set_read_timeout(Some(read_timeout))
        .map_err(|error| error.to_string())?;
    registry()
        .lock()
        .map_err(|_| "agent registry is poisoned".to_string())?
        .insert(agent_id.clone(), Arc::clone(&connection));
    write_json(
        &mut socket,
        &json!({
            "type": "registrationAccepted",
            "protocolVersion": AGENT_PROTOCOL_VERSION,
            "agentId": agent_id,
            "controllerId": format!("agent:{agent_id}"),
            "observationStream": connection.observation_stream,
            "timeoutCategory": connection.timeout_category,
            "decisionTimeoutMs": connection.timeout_category.decision_timeout().as_millis(),
            "startingAnalysisTimeoutMs": connection.timeout_category.starting_analysis_timeout().as_millis(),
            "gameSharing": connection.game_sharing,
        }),
    )?;

    // The engine queues decision requests on `incoming` while this thread is
    // blocked reading the socket, so a request is only written once `read`
    // returns. Poll quickly while the agent is exchanging messages so the next
    // decision is not delayed by a full idle timeout, and back off once idle.
    let mut last_activity = Instant::now();
    loop {
        while let Ok(outgoing) = incoming.try_recv() {
            if let Err(error) = write_json(&mut socket, &outgoing) {
                unregister_connection(&agent_id, &connection);
                return Err(error);
            }
            last_activity = Instant::now();
        }
        let desired_timeout = if last_activity.elapsed() < AGENT_SOCKET_ACTIVE_WINDOW {
            AGENT_SOCKET_ACTIVE_POLL
        } else {
            AGENT_SOCKET_IDLE_POLL
        };
        if desired_timeout != read_timeout {
            if let Err(error) = socket.get_mut().set_read_timeout(Some(desired_timeout)) {
                unregister_connection(&agent_id, &connection);
                return Err(error.to_string());
            }
            read_timeout = desired_timeout;
        }
        match socket.read() {
            Ok(Message::Text(text)) => {
                last_activity = Instant::now();
                if let Ok(reply) = serde_json::from_str::<AgentReply>(&text) {
                    connection.deliver(reply);
                }
            }
            Ok(Message::Ping(payload)) => {
                let _ = socket.send(Message::Pong(payload));
            }
            Ok(Message::Close(_)) => break,
            Ok(_) => {}
            Err(tungstenite::Error::Io(error))
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(error) => {
                unregister_connection(&agent_id, &connection);
                return Err(error.to_string());
            }
        }
    }
    unregister_connection(&agent_id, &connection);
    Ok(())
}

pub fn handle_agent_websocket(stream: TcpStream) -> Result<(), String> {
    let expected_api_key = env::var("MTG_ENGINE_API_KEY")
        .ok()
        .filter(|key| !key.is_empty());
    handle_agent_websocket_with_key(stream, expected_api_key.as_deref())
}

#[cfg(test)]
#[path = "agent_protocol_tests.rs"]
mod card_selection_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use tungstenite::client::IntoClientRequest;
    use tungstenite::http::HeaderValue;

    fn manifest() -> AgentManifest {
        AgentManifest {
            schema_version: AGENT_MANIFEST_VERSION.to_string(),
            agent_id: "org.example.agent".to_string(),
            name: "Example".to_string(),
            version: "1.0.0".to_string(),
            description: String::new(),
            agent_type: AgentType::Other,
            authors: vec![AgentAuthor {
                name: "Author".to_string(),
                orcid: None,
                url: None,
            }],
            repository: None,
            publications: Vec::new(),
            compatibility: AgentCompatibility {
                game_modes: vec!["legacy".to_string()],
                decks: DeckSelection::All,
                time_controls: vec![TimeoutCategory::Standard],
                observation_streams: vec![ObservationStream::DeltaEventStream],
                game_sharing: vec![GameSharing::Private],
            },
            capabilities: AgentCapabilities::default(),
        }
    }

    #[test]
    fn stale_connection_cannot_unregister_its_replacement() {
        fn connection(agent_id: &str) -> Arc<AgentConnection> {
            let mut agent_manifest = manifest();
            agent_manifest.agent_id = agent_id.to_string();
            let (outgoing, _incoming) = mpsc::channel();
            Arc::new(AgentConnection {
                manifest: agent_manifest,
                observation_stream: ObservationStream::FullObservationStream,
                timeout_category: TimeoutCategory::Standard,
                game_sharing: GameSharing::PublicReplay,
                outgoing,
                pending: Mutex::new(HashMap::new()),
            })
        }

        let agent_id = "org.example.replacement";
        let old = connection(agent_id);
        let replacement = connection(agent_id);
        registry()
            .lock()
            .expect("registry lock")
            .insert(agent_id.to_string(), Arc::clone(&old));
        registry()
            .lock()
            .expect("registry lock")
            .insert(agent_id.to_string(), Arc::clone(&replacement));

        unregister_connection(agent_id, &old);

        let registered = registry()
            .lock()
            .expect("registry lock")
            .get(agent_id)
            .cloned()
            .expect("replacement remains registered");
        assert!(Arc::ptr_eq(&registered, &replacement));

        unregister_connection(agent_id, &replacement);
        assert!(!is_registered_agent_controller(&format!(
            "agent:{agent_id}"
        )));
    }

    #[test]
    fn the_agent_is_told_how_each_decision_was_resolved() {
        let agent_id = "org.example.resolution";
        let (outgoing, incoming) = mpsc::channel();
        let mut agent_manifest = manifest();
        agent_manifest.agent_id = agent_id.to_string();
        let connection = Arc::new(AgentConnection {
            manifest: agent_manifest,
            observation_stream: ObservationStream::FullObservationStream,
            timeout_category: TimeoutCategory::Standard,
            game_sharing: GameSharing::PublicReplay,
            outgoing,
            pending: Mutex::new(HashMap::new()),
        });
        registry()
            .lock()
            .expect("registry lock")
            .insert(agent_id.to_string(), Arc::clone(&connection));
        let agent = WebSocketAgent::new(
            format!("agent:{agent_id}"),
            "context",
            "player-a",
            Vec::new(),
            None,
            None,
        )
        .expect("registered agent");

        agent.report_resolution("priority:1", Some("pass:player-a:3"), None);
        agent.report_resolution("number:2", None, Some("agent timed out after 5000 ms"));

        // Exactly the fields the agent SDK's DecisionResolvedRequest accepts.
        assert_eq!(
            incoming.try_recv().expect("applied answer"),
            json!({
                "type": "decisionResolved",
                "requestId": "priority:1",
                "actionId": "pass:player-a:3",
                "fallbackReason": null,
            })
        );
        assert_eq!(
            incoming.try_recv().expect("fallback"),
            json!({
                "type": "decisionResolved",
                "requestId": "number:2",
                "actionId": null,
                "fallbackReason": "agent timed out after 5000 ms",
            })
        );
        unregister_connection(agent_id, &connection);
    }

    #[test]
    fn a_session_plays_an_agent_that_proposes_its_priority_actions() {
        let agent_id = "org.example.proposals";
        let (outgoing, incoming) = mpsc::channel::<Value>();
        let mut agent_manifest = manifest();
        agent_manifest.agent_id = agent_id.to_string();
        agent_manifest.capabilities.priority_proposals = true;
        agent_manifest.compatibility.game_modes = vec!["free".to_string()];
        let connection = Arc::new(AgentConnection {
            manifest: agent_manifest,
            observation_stream: ObservationStream::FullObservationStream,
            timeout_category: TimeoutCategory::Standard,
            game_sharing: GameSharing::Private,
            outgoing,
            pending: Mutex::new(HashMap::new()),
        });
        registry()
            .lock()
            .expect("registry lock")
            .insert(agent_id.to_string(), Arc::clone(&connection));
        let agent_connection = Arc::clone(&connection);
        // Opens the first card of its hand, plays what it offers, and passes
        // when the Engine refuses it.
        let agent = std::thread::spawn(move || {
            let mut messages = Vec::new();
            while let Ok(message) = incoming.recv_timeout(Duration::from_secs(5)) {
                let decision = &message["decision"];
                let mut reply = json!({
                    "type": "decisionSubmitted",
                    "requestId": message["requestId"],
                });
                let hand_card = message["observationUpdate"]["observation"]["players"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|player| player["id"] == message["playerId"])
                    .and_then(|player| player["hand"][0]["instanceId"].as_str());
                match (message["type"].as_str(), hand_card) {
                    (Some("decisionRequested"), card) if decision["optionsDeferred"] == true => {
                        if decision.get("openedCardInstanceId").is_some() {
                            reply["actionId"] = decision["options"]
                                .as_array()
                                .and_then(|options| {
                                    options
                                        .iter()
                                        .find(|action| action["kind"] != "passPriority")
                                })
                                .expect("an opened source has an action")["id"]
                                .clone();
                        } else if let Some(card) = card {
                            reply["proposal"] = json!("open");
                            reply["cardInstanceId"] = json!(card);
                        } else {
                            reply["proposal"] = json!("pass");
                        }
                    }
                    (Some("decisionRequested"), _) => {
                        reply["actionId"] = decision["options"][0]["id"].clone();
                    }
                    (Some("startingSituationRequested"), _) => {}
                    _ => {
                        messages.push(message);
                        continue;
                    }
                }
                messages.push(message);
                agent_connection.deliver(serde_json::from_value(reply).expect("agent reply"));
            }
            messages
        });

        let cards = |owner: &str| {
            (0..14)
                .map(|index| {
                    json!({
                        "id": format!("{owner}-land-{index}"),
                        "name": "Wastes",
                        "typeLine": "Basic Land",
                        "manaCost": "",
                        "rules": [],
                    })
                })
                .collect::<Vec<_>>()
        };
        let player =
            |id: &str| json!({"id": id, "name": id, "startingLife": 20, "cards": cards(id)});
        let manager = crate::session::GameSessionManager::new();
        let view = manager
            .create(
                serde_json::from_value(json!({
                    "setup": {
                        "players": [player("a"), player("b")],
                        "openingHandSize": 3,
                        "startingPlayer": 0,
                    },
                    "seed": 1,
                    "recordAnalytics": false,
                    "maxTurns": 2,
                    "aiControllerByPlayerId": {"a": format!("agent:{agent_id}")},
                }))
                .expect("session request"),
            )
            .expect("the session starts");
        let deadline = Instant::now() + Duration::from_secs(60);
        let end = loop {
            let view = manager.view(&view.session_id).expect("session view");
            if view.error.is_some() || view.state.status != crate::engine::GameStatus::InProgress {
                break view;
            }
            assert!(Instant::now() < deadline, "the session ends");
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(end.error, None);
        assert_eq!(end.state.players[0].battlefield.len(), 1, "one land played");
        let messages = agent.join().expect("agent thread");
        unregister_connection(agent_id, &connection);

        let priority = messages
            .iter()
            .filter(|message| message["decision"]["kind"] == "priority")
            .collect::<Vec<_>>();
        assert!(
            priority
                .iter()
                .all(|m| m["decision"]["optionsDeferred"] == true)
        );
        let refused = priority
            .iter()
            .find(|message| message["decision"].get("refusal").is_some())
            .expect("a land is refused outside the main phase");
        assert_eq!(refused["decision"]["refusal"], "noLegalAction");
        assert_eq!(refused["observationUpdate"]["kind"], "observationUnchanged");
        let opened = priority
            .iter()
            .find(|message| message["decision"].get("openedCardInstanceId").is_some())
            .expect("a land is opened in the main phase");
        let decision_id = opened["decision"]["id"].as_str().expect("decision id");
        assert_eq!(opened["requestId"], format!("{decision_id}#1"));
        assert!(messages.iter().any(|message| {
            message["type"] == "decisionResolved"
                && message["requestId"] == decision_id
                && message["fallbackReason"].is_null()
        }));
        assert!(messages.iter().all(|message| {
            message["type"] != "decisionResolved" || message["fallbackReason"].is_null()
        }));
    }

    #[test]
    fn manifest_requires_non_empty_compatibility_and_authors() {
        assert!(manifest().validate().is_ok());
        let mut invalid = manifest();
        invalid.authors.clear();
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn agent_reply_deserializes_card_selection() {
        let reply: AgentReply = serde_json::from_value(json!({
            "type": "decisionSubmitted",
            "requestId": "choose-cards",
            "cardInstanceIds": ["card-a", "card-b"]
        }))
        .expect("card selection reply");

        assert_eq!(
            reply.card_instance_ids,
            Some(vec!["card-a".to_string(), "card-b".to_string()])
        );
    }

    #[test]
    fn starting_analysis_is_five_times_the_decision_target() {
        for category in [
            TimeoutCategory::Realtime,
            TimeoutCategory::Standard,
            TimeoutCategory::Extended,
            TimeoutCategory::Offline,
            TimeoutCategory::Research,
        ] {
            assert_eq!(
                category.starting_analysis_timeout(),
                category.decision_timeout() * 5
            );
        }
    }

    #[test]
    fn a_research_decision_may_last_past_the_offline_cap() {
        let category: TimeoutCategory =
            serde_json::from_value(json!("research")).expect("research is a time control");
        assert_eq!(category, TimeoutCategory::Research);
        assert!(category.decision_timeout() > TimeoutCategory::Offline.decision_timeout());
        let mut clock = DecisionClock::new(DecisionClockConfig {
            initial_time_ms: 3_600_000,
            increment_ms: 0,
            delay_ms: 0,
            max_decision_ms: Some(1_200_000),
            reserve_ms: 0,
        })
        .expect("valid decision clock");
        let offline = clock
            .budget(
                "player-a",
                1,
                TimeoutCategory::Offline.decision_timeout(),
                Duration::ZERO,
            )
            .expect("offline budget");
        assert_eq!(offline.allowed_ms, 300_000);
        let research = clock
            .budget("player-a", 1, category.decision_timeout(), Duration::ZERO)
            .expect("research budget");
        assert_eq!(research.allowed_ms, 1_200_000);
    }

    #[test]
    fn decision_clock_config_uses_backward_compatible_defaults() {
        let config: DecisionClockConfig = serde_json::from_value(json!({
            "initialTimeMs": 12_000
        }))
        .expect("minimal decision clock config parses");

        assert_eq!(
            config,
            DecisionClockConfig {
                initial_time_ms: 12_000,
                increment_ms: 0,
                delay_ms: 0,
                max_decision_ms: None,
                reserve_ms: 0,
            }
        );
        assert!(config.validate().is_ok());
        assert!(
            DecisionClockConfig {
                initial_time_ms: 0,
                ..config
            }
            .validate()
            .is_err()
        );
        assert!(
            DecisionClockConfig {
                max_decision_ms: Some(0),
                ..config
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn decision_clock_applies_delay_increment_reserve_and_decision_cap() {
        let mut clock = DecisionClock::new(DecisionClockConfig {
            initial_time_ms: 1_000,
            increment_ms: 100,
            delay_ms: 50,
            max_decision_ms: Some(500),
            reserve_ms: 200,
        })
        .expect("valid decision clock");

        let first = clock
            .budget("player-a", 1, Duration::from_millis(700), Duration::ZERO)
            .expect("first decision receives a budget");
        assert_eq!(first.allowed_ms, 500);
        assert_eq!(first.remaining_ms, 1_000);
        assert_eq!(first.soft_budget_ms, 500);
        assert_eq!(
            first.payload(10_000),
            json!({
                "remainingMs": 1_000,
                "incrementMs": 100,
                "incrementPolicy": "per-turn",
                "delayMs": 50,
                "reserveMs": 200,
                "softDeadlineUnixMs": 10_500,
                "hardDeadlineUnixMs": 10_500,
            })
        );

        clock
            .charge("player-a", Duration::from_millis(450), Duration::ZERO)
            .expect("delay leaves 400 charged milliseconds");
        assert_eq!(clock.remaining_time_ms, 600);
        assert_eq!(
            clock
                .budget("player-a", 1, Duration::from_millis(700), Duration::ZERO)
                .expect("same turn does not increment")
                .remaining_ms,
            600
        );
        assert_eq!(
            clock
                .budget("player-a", 2, Duration::from_millis(700), Duration::ZERO)
                .expect("new turn increments once")
                .remaining_ms,
            700
        );
        assert_eq!(
            clock
                .budget("player-a", 2, Duration::from_millis(700), Duration::ZERO)
                .expect("repeated decisions on the turn do not increment")
                .remaining_ms,
            700
        );
    }

    #[test]
    fn decision_clock_expiry_is_terminal() {
        let mut clock = DecisionClock::new(DecisionClockConfig {
            initial_time_ms: 100,
            increment_ms: 0,
            delay_ms: 10,
            max_decision_ms: None,
            reserve_ms: 0,
        })
        .expect("valid decision clock");

        let error = clock
            .charge("player-a", Duration::from_millis(110), Duration::ZERO)
            .expect_err("all available time is charged after the delay");
        assert_eq!(error.to_string(), "agent clock expired for player player-a");
        assert_eq!(clock.remaining_time_ms, 0);
        assert_eq!(
            clock
                .budget("player-a", 1, Duration::from_secs(5), Duration::ZERO)
                .expect_err("expired clocks cannot request another decision")
                .to_string(),
            "agent clock expired for player player-a"
        );
    }

    #[test]
    fn merge_patch_replaces_arrays_and_tracks_object_fields() {
        let before = json!({"life": 20, "hand": [1], "nested": {"a": 1, "gone": true}});
        let after = json!({"life": 18, "hand": [1, 2], "nested": {"a": 1, "new": "x"}});
        assert_eq!(
            merge_patch(&before, &after),
            json!({
                "life": 18,
                "hand": [1, 2],
                "nested": {"gone": null, "new": "x"}
            })
        );
    }

    #[test]
    fn websocket_registration_negotiates_manifest_stream_and_timeouts() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("test websocket listener");
        let address = listener.local_addr().expect("listener address");
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("agent connection");
            handle_agent_websocket(stream).expect("agent websocket protocol");
        });
        let (mut socket, _) =
            tungstenite::connect(format!("ws://{address}/ai/agents/ws")).expect("websocket client");
        socket
            .send(Message::Text(
                json!({
                    "type": "registerAgent",
                    "protocolVersion": AGENT_PROTOCOL_VERSION,
                    "manifest": manifest(),
                    "observationStream": "delta-event-stream",
                    "timeoutCategory": "standard",
                    "gameSharing": "private"
                })
                .to_string()
                .into(),
            ))
            .expect("registration request");
        let accepted: Value = serde_json::from_str(
            &socket
                .read()
                .expect("registration response")
                .into_text()
                .expect("text response"),
        )
        .expect("registration json");
        assert_eq!(accepted["type"], "registrationAccepted");
        assert_eq!(accepted["controllerId"], "agent:org.example.agent");
        assert_eq!(accepted["decisionTimeoutMs"], 5_000);
        assert_eq!(accepted["startingAnalysisTimeoutMs"], 25_000);
        assert!(is_registered_agent_controller("agent:org.example.agent"));
        socket.close(None).expect("close websocket");
        server.join().expect("server thread");
    }

    #[test]
    fn websocket_round_trips_do_not_wait_for_the_idle_read_timeout() {
        const ROUND_TRIPS: u32 = 20;
        let listener = TcpListener::bind("127.0.0.1:0").expect("test websocket listener");
        let address = listener.local_addr().expect("listener address");
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("agent connection");
            handle_agent_websocket(stream).expect("agent websocket protocol");
        });
        let mut agent_manifest = manifest();
        agent_manifest.agent_id = "org.example.latency".to_string();
        let (mut socket, _) =
            tungstenite::connect(format!("ws://{address}/ai/agents/ws")).expect("websocket client");
        socket
            .send(Message::Text(
                json!({
                    "type": "registerAgent",
                    "protocolVersion": AGENT_PROTOCOL_VERSION,
                    "manifest": agent_manifest,
                    "observationStream": "delta-event-stream",
                    "timeoutCategory": "standard",
                    "gameSharing": "private"
                })
                .to_string()
                .into(),
            ))
            .expect("registration request");
        socket.read().expect("registration response");
        let client = std::thread::spawn(move || {
            for _ in 0..ROUND_TRIPS {
                let request: Value = serde_json::from_str(
                    &socket
                        .read()
                        .expect("decision request")
                        .into_text()
                        .expect("text request"),
                )
                .expect("request json");
                socket
                    .send(Message::Text(
                        json!({"type": "decision", "requestId": request["requestId"]})
                            .to_string()
                            .into(),
                    ))
                    .expect("decision reply");
            }
            socket.close(None).expect("close websocket");
            while socket.read().is_ok() {}
        });
        let connection =
            registered_connection("agent:org.example.latency").expect("registered connection");
        // The first exchange can land while the connection is still idle.
        connection
            .request(
                json!({"requestId": "warmup"}),
                "warmup",
                Duration::from_secs(5),
            )
            .expect("warmup reply");
        let started = Instant::now();
        for index in 1..ROUND_TRIPS {
            let request_id = format!("decision-{index}");
            let reply = connection
                .request(
                    json!({"requestId": request_id}),
                    &request_id,
                    Duration::from_secs(5),
                )
                .expect("agent reply");
            assert_eq!(reply.request_id, request_id);
        }
        let elapsed = started.elapsed();
        assert!(
            elapsed < AGENT_SOCKET_IDLE_POLL * (ROUND_TRIPS - 1) / 2,
            "{} round trips took {elapsed:?}",
            ROUND_TRIPS - 1
        );
        client.join().expect("client thread");
        server.join().expect("server thread");
    }

    #[test]
    fn websocket_registration_requires_configured_api_key() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("test websocket listener");
        let address = listener.local_addr().expect("listener address");
        let server = std::thread::spawn(move || {
            let (missing_key, _) = listener.accept().expect("missing-key connection");
            assert!(handle_agent_websocket_with_key(missing_key, Some("secret")).is_err());
            let (valid_key, _) = listener.accept().expect("valid-key connection");
            assert!(handle_agent_websocket_with_key(valid_key, Some("secret")).is_err());
        });

        let missing = tungstenite::connect(format!("ws://{address}/ai/agents/ws"));
        assert!(missing.is_err());

        let mut request = format!("ws://{address}/ai/agents/ws")
            .into_client_request()
            .expect("websocket request");
        request
            .headers_mut()
            .insert("x-mtg-api-key", HeaderValue::from_static("secret"));
        let (mut socket, response) = tungstenite::connect(request).expect("authorized websocket");
        assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
        socket.close(None).expect("close websocket");
        server.join().expect("server thread");
    }
}
